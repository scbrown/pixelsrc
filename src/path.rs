//! SVG path parsing and deterministic flattening onto the pixel grid.
//!
//! All SVG path commands are supported. Curves and arcs are flattened with a
//! tolerance of 0.25 pixel before integer rasterization.

use kurbo::{flatten, Arc, BezPath, PathEl, Point, SvgArc, Vec2};
use thiserror::Error;

/// Error type for path parsing failures.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum PathError {
    /// Path string is empty.
    #[error("empty path string")]
    Empty,
    /// Unknown command character.
    #[error("unknown command '{0}'")]
    UnknownCommand(char),
    /// Not enough coordinates for command.
    #[error("not enough coordinates for command '{0}'")]
    NotEnoughCoordinates(char),
    /// Invalid number format.
    #[error("invalid number '{0}': {1}")]
    InvalidNumber(String, String),
    /// Missing initial moveto command.
    #[error("path must start with M or m command")]
    MissingMoveto,
    /// Malformed SVG syntax, including its parser cause.
    #[error("invalid SVG path: {0}")]
    InvalidSvg(String),
}

/// A flattened SVG subpath, kept separate from subsequent moveto commands.
#[derive(Debug, Clone, PartialEq)]
pub struct Subpath {
    /// Vertices in path order, without an extra closing vertex.
    pub vertices: Vec<[f32; 2]>,
    /// Whether this subpath ends with an explicit close command.
    pub closed: bool,
}

/// Parse all SVG commands and flatten curves with a 0.25-pixel tolerance.
///
/// # Errors
/// Returns a parser cause for malformed paths and non-finite coordinates.
pub fn parse_subpaths(path: &str) -> Result<Vec<Subpath>, PathError> {
    let path = path.trim();
    if path.is_empty() {
        return Err(PathError::Empty);
    }
    if !path.starts_with(['M', 'm']) {
        return Err(PathError::MissingMoveto);
    }
    for c in path.chars().filter(|c| c.is_ascii_alphabetic()) {
        if !"MmLlHhVvCcSsQqTtAaZzeE".contains(c) {
            return Err(PathError::UnknownCommand(c));
        }
    }
    let bez = parse_svg(path)?;
    if !bez.is_finite() {
        return Err(PathError::InvalidSvg("coordinates must be finite".into()));
    }
    let mut result = Vec::<Subpath>::new();
    flatten(bez.iter(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            result.push(Subpath { vertices: vec![[p.x as f32, p.y as f32]], closed: false })
        }
        PathEl::LineTo(p) => {
            if let Some(last) = result.last_mut() {
                last.vertices.push([p.x as f32, p.y as f32]);
            }
        }
        PathEl::ClosePath => {
            if let Some(last) = result.last_mut() {
                last.closed = true;
            }
        }
        _ => unreachable!("flatten produces only straight segments"),
    });
    if result.iter().flat_map(|s| &s.vertices).flatten().any(|v| !v.is_finite()) {
        return Err(PathError::InvalidSvg("coordinates exceed the pixel range".into()));
    }
    Ok(result)
}

// Keep syntax strict here: a geometry library's best-effort SVG reader may
// ignore trailing junk or reflect controls across different curve families.
struct Reader<'a> {
    text: &'a str,
    pos: usize,
    allow_comma: bool,
}
impl Reader<'_> {
    fn whitespace(&mut self) {
        while self.text.as_bytes().get(self.pos).is_some_and(u8::is_ascii_whitespace) {
            self.pos += 1;
        }
    }
    fn number(&mut self, flag: bool) -> Result<f64, PathError> {
        self.whitespace();
        if self.text.as_bytes().get(self.pos) == Some(&b',') {
            if !self.allow_comma {
                return Err(PathError::InvalidSvg("unexpected comma".into()));
            }
            self.pos += 1;
            self.whitespace();
        }
        self.allow_comma = true;
        let start = self.pos;
        let bytes = self.text.as_bytes();
        if flag {
            match bytes.get(self.pos) {
                Some(b'0' | b'1') => {
                    self.pos += 1;
                }
                _ => return Err(PathError::InvalidSvg("arc flag must be 0 or 1".into())),
            }
        } else {
            if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let mut digits = 0;
            while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                self.pos += 1;
                digits += 1;
            }
            if bytes.get(self.pos) == Some(&b'.') {
                self.pos += 1;
                while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                    self.pos += 1;
                    digits += 1;
                }
            }
            if digits == 0 {
                return Err(PathError::InvalidSvg(format!("expected number at byte {}", start)));
            }
            if matches!(bytes.get(self.pos), Some(b'e' | b'E')) {
                self.pos += 1;
                if matches!(bytes.get(self.pos), Some(b'+' | b'-')) {
                    self.pos += 1;
                }
                let exponent = self.pos;
                while bytes.get(self.pos).is_some_and(u8::is_ascii_digit) {
                    self.pos += 1;
                }
                if self.pos == exponent {
                    return Err(PathError::InvalidSvg("missing exponent digits".into()));
                }
            }
        }
        let token = &self.text[start..self.pos];
        let value: f64 = token.parse().map_err(|e: std::num::ParseFloatError| {
            PathError::InvalidNumber(token.into(), e.to_string())
        })?;
        if !value.is_finite() {
            return Err(PathError::InvalidSvg("coordinates must be finite".into()));
        }
        Ok(value)
    }
    fn point(&mut self, relative: bool, current: Point) -> Result<Point, PathError> {
        let point = Point::new(self.number(false)?, self.number(false)?);
        Ok(if relative { point + current.to_vec2() } else { point })
    }
}

fn parse_svg(text: &str) -> Result<BezPath, PathError> {
    let mut reader = Reader { text, pos: 0, allow_comma: false };
    let mut path = BezPath::new();
    let mut current = Point::ORIGIN;
    let mut start = current;
    let mut command = 'M';
    let mut previous = 'M';
    let mut cubic = None;
    let mut quadratic = None;
    loop {
        reader.whitespace();
        let Some(&next) = text.as_bytes().get(reader.pos) else {
            break;
        };
        if next.is_ascii_alphabetic() {
            command = next as char;
            reader.pos += 1;
            reader.allow_comma = false;
        } else if command == 'Z' || command == 'z' {
            return Err(PathError::InvalidSvg(
                "coordinates after closepath require a command".into(),
            ));
        }
        let relative = command.is_ascii_lowercase();
        let upper = command.to_ascii_uppercase();
        let origin = current;
        if previous == 'Z' && !matches!(upper, 'M' | 'Z') {
            path.move_to(current);
        }
        match upper {
            'M' => {
                current = reader.point(relative, current)?;
                path.move_to(current);
                start = current;
            }
            'L' => {
                current = reader.point(relative, current)?;
                path.line_to(current);
            }
            'H' => {
                current.x = reader.number(false)? + if relative { current.x } else { 0.0 };
                path.line_to(current);
            }
            'V' => {
                current.y = reader.number(false)? + if relative { current.y } else { 0.0 };
                path.line_to(current);
            }
            'C' | 'S' => {
                let p1 = if upper == 'C' {
                    reader.point(relative, origin)?
                } else if matches!(previous, 'C' | 'S') {
                    origin + (origin - cubic.unwrap_or(origin))
                } else {
                    origin
                };
                let p2 = reader.point(relative, origin)?;
                current = reader.point(relative, origin)?;
                path.curve_to(p1, p2, current);
                cubic = Some(p2);
            }
            'Q' | 'T' => {
                let p1 = if upper == 'Q' {
                    reader.point(relative, origin)?
                } else if matches!(previous, 'Q' | 'T') {
                    origin + (origin - quadratic.unwrap_or(origin))
                } else {
                    origin
                };
                current = reader.point(relative, origin)?;
                path.quad_to(p1, current);
                quadratic = Some(p1);
            }
            'A' => {
                let radii = Vec2::new(reader.number(false)?.abs(), reader.number(false)?.abs());
                let rotation = reader.number(false)?.to_radians();
                let large_arc = reader.number(true)? != 0.0;
                let sweep = reader.number(true)? != 0.0;
                current = reader.point(relative, origin)?;
                if origin != current {
                    let svg = SvgArc {
                        from: origin,
                        to: current,
                        radii,
                        x_rotation: rotation,
                        large_arc,
                        sweep,
                    };
                    if let Some(arc) = Arc::from_svg_arc(&svg) {
                        // Reserve 0.05 pixel for arc-to-cubic approximation.
                        arc.to_cubic_beziers(0.05, |p1, p2, p3| path.curve_to(p1, p2, p3));
                    } else {
                        path.line_to(current);
                    }
                }
            }
            'Z' => {
                path.close_path();
                current = start;
            }
            _ => return Err(PathError::UnknownCommand(command)),
        }
        previous = upper;
        if upper == 'M' {
            command = if relative { 'l' } else { 'L' };
        }
    }
    Ok(path)
}

/// Parse an SVG path into flattened vertices.
///
/// This compatibility API concatenates subpaths. Rendering uses
/// [`parse_subpaths`] to avoid connecting independent shapes.
///
/// # Errors
/// Returns [`PathError`] with the cause for invalid SVG syntax.
pub fn parse_path(path: &str) -> Result<Vec<[f32; 2]>, PathError> {
    Ok(parse_subpaths(path)?.into_iter().flat_map(|s| s.vertices).collect())
}

/// Rasterize closed contours with a winding rule and open contours as strokes.
/// Output is clipped to the canvas. Integer vertex conversion matches polygons.
pub fn rasterize_subpaths(
    paths: &[Subpath],
    evenodd: bool,
    thickness: u32,
    width: i32,
    height: i32,
) -> std::collections::HashSet<(i32, i32)> {
    let mut pixels = std::collections::HashSet::new();
    let closed: Vec<Vec<(i32, i32)>> = paths
        .iter()
        .filter(|p| p.closed)
        .map(|p| p.vertices.iter().map(|v| (v[0] as i32, v[1] as i32)).collect())
        .collect();
    // Evaluate each contour independently; never create edges between movetos.
    // Inclusive boundaries preserve the existing pixel-art polygon convention.
    for y in 0..height {
        for x in 0..width {
            let mut winding = 0i64;
            let mut boundary = false;
            for contour in &closed {
                if contour.len() < 3 {
                    continue;
                }
                for i in 0..contour.len() {
                    let (ax, ay) = contour[i];
                    let (bx, by) = contour[(i + 1) % contour.len()];
                    let cross = (f64::from(bx) - f64::from(ax)) * (f64::from(y) - f64::from(ay))
                        - (f64::from(by) - f64::from(ay)) * (f64::from(x) - f64::from(ax));
                    boundary |= cross == 0.0
                        && x >= ax.min(bx)
                        && x <= ax.max(bx)
                        && y >= ay.min(by)
                        && y <= ay.max(by);
                    if ay <= y && by > y && cross > 0.0 {
                        winding += 1;
                    }
                    if ay > y && by <= y && cross < 0.0 {
                        winding -= 1;
                    }
                }
            }
            if boundary || if evenodd { winding % 2 != 0 } else { winding != 0 } {
                pixels.insert((x, y));
            }
        }
    }
    for path in paths.iter().filter(|p| !p.closed) {
        for pair in path.vertices.windows(2) {
            let start = (pair[0][0] as i32, pair[0][1] as i32);
            let end = (pair[1][0] as i32, pair[1][1] as i32);
            let low = -(i64::from(thickness) / 2);
            let high = low + i64::from(thickness);
            for (x, y) in crate::shapes::rasterize_line(start, end) {
                for dx in low..high {
                    for dy in low..high {
                        let (x, y) = (i64::from(x) + dx, i64::from(y) + dy);
                        if x >= 0 && y >= 0 && x < i64::from(width) && y < i64::from(height) {
                            pixels.insert((x as i32, y as i32));
                        }
                    }
                }
            }
        }
    }
    pixels
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
