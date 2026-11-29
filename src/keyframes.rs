//! Sampling CSS keyframes into fixed-canvas, nearest-neighbor animation images.
use crate::models::{Animation, CssKeyframe};
use crate::motion::{ease, parse_timing_function, Interpolation};
use crate::transforms::{parse_css_transform, CssTransform};
use image::RgbaImage;

/// Parsed timeline shared by validation and rendering.
pub(crate) struct Timeline<'a> {
    entries: Vec<(f64, &'a CssKeyframe)>,
    easing: Interpolation,
    duration: u32,
}

impl<'a> Timeline<'a> {
    pub(crate) fn new(animation: &'a Animation) -> Result<Self, String> {
        let frames = animation.keyframes.as_ref().ok_or("missing keyframes")?;
        if frames.is_empty() {
            return Err("keyframes must not be empty".into());
        }
        if !animation.frames.is_empty()
            || animation.source.is_some()
            || animation.has_palette_cycle()
        {
            return Err("keyframes cannot be combined with frames, source or palette_cycle".into());
        }
        let duration = match &animation.duration {
            Some(value) => value
                .as_milliseconds()
                .filter(|v| *v > 0)
                .ok_or("keyframe duration must be positive")?,
            None => Animation::DEFAULT_DURATION_MS,
        };
        let easing =
            parse_timing_function(animation.timing_function.as_deref().unwrap_or("linear"))
                .map_err(|e| format!("invalid timing_function: {e}"))?;
        if let Interpolation::Bezier { p1, p2 } = &easing {
            if ![p1.0, p1.1, p2.0, p2.1].iter().all(|v| v.is_finite()) {
                return Err("timing_function control points must be finite".into());
            }
        }
        let mut entries = Vec::new();
        for (key, frame) in frames {
            let percent = match key.trim().to_lowercase().as_str() {
                "from" => 0.,
                "to" => 1.,
                value => value
                    .strip_suffix('%')
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .map(|v| v / 100.)
                    .ok_or_else(|| format!("invalid keyframe position '{key}'"))?,
            };
            if !percent.is_finite() || !(0.0..=1.0).contains(&percent) {
                return Err(format!("keyframe position '{key}' must be between 0% and 100%"));
            }
            if let Some(opacity) = frame.opacity {
                if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                    return Err(format!("keyframe '{key}' opacity must be between 0 and 1"));
                }
            }
            if let Some(transform) = &frame.transform {
                checked_transform(transform)?;
            }
            entries.push((percent, frame));
        }
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        if entries.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(
                "duplicate keyframe position (including from/0% and to/100% aliases)".into()
            );
        }
        if entries[0].0 != 0. || entries[0].1.sprite.is_none() {
            return Err("keyframes require a sprite at 0% (or from)".into());
        }
        Ok(Self { entries, easing, duration })
    }

    pub(crate) fn sprites(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|(_, frame)| frame.sprite.as_deref())
    }

    // Sparse property tracks interpolate across only the keyframes defining that
    // property. A missing initial value uses its identity; the last value holds.
    fn value<T: Clone>(
        &self,
        t: f64,
        default: T,
        property: impl Fn(&CssKeyframe) -> Option<T>,
        mix: impl Fn(T, T, f64) -> T,
    ) -> T {
        let mut left = (0., default);
        for (percent, frame) in &self.entries {
            let Some(value) = property(frame) else { continue };
            if *percent <= t {
                left = (*percent, value);
                continue;
            }
            let progress = ease((t - left.0) / (percent - left.0), &self.easing);
            return mix(left.1, value, progress);
        }
        left.1
    }

    /// Render on the largest referenced sprite canvas; content outside it clips.
    pub(crate) fn render(
        &self,
        fps: u32,
        mut sprite: impl FnMut(&str) -> Result<RgbaImage, String>,
    ) -> Result<(Vec<RgbaImage>, Vec<u32>), String> {
        if !(1..=100).contains(&fps) {
            return Err("keyframe --fps must be between 1 and 100".into());
        }
        let count = (u64::from(self.duration) * u64::from(fps)).div_ceil(1000).max(1);
        if count > 10_000 {
            return Err("keyframe animation exceeds 10000 sampled frames".into());
        }
        let mut images = std::collections::HashMap::new();
        for name in self.sprites() {
            if !images.contains_key(name) {
                images.insert(name.to_string(), sprite(name)?);
            }
        }
        let width = images.values().map(RgbaImage::width).max().unwrap_or(1);
        let height = images.values().map(RgbaImage::height).max().unwrap_or(1);
        if u128::from(width) * u128::from(height) * 4 * u128::from(count) > 512 * 1024 * 1024 {
            return Err("keyframe samples exceed 512 MiB image budget".into());
        }
        let mut result = Vec::new();
        let mut delays = Vec::new();
        // Parsing was already checked in new(); retain the error if a future
        // parser changes rather than dropping a transform.
        let transforms: Vec<_> = self
            .entries
            .iter()
            .map(|(p, f)| Ok((*p, f.transform.as_deref().map(checked_transform).transpose()?)))
            .collect::<Result<_, String>>()?;
        for index in 0..count {
            let millis = index * u64::from(self.duration) / count;
            let t = millis as f64 / f64::from(self.duration);
            let name = self
                .entries
                .iter()
                .rev()
                .find_map(|(p, f)| if *p <= t { f.sprite.as_deref() } else { None })
                .ok_or("no sprite at sample time")?;
            let input = &images[name];
            let offset = self.value(
                t,
                [0., 0.],
                |f| f.offset.map(|o| [f64::from(o[0]), f64::from(o[1])]),
                |a, b, t| [lerp(a[0], b[0], t), lerp(a[1], b[1], t)],
            );
            let opacity = self.value(t, 1., |f| f.opacity, lerp).clamp(0., 1.);
            let mut left = (0., CssTransform::default());
            let mut transform = left.1.clone();
            for (p, value) in &transforms {
                let Some(value) = value else { continue };
                if *p <= t {
                    left = (*p, value.clone());
                    transform = value.clone();
                    continue;
                }
                transform =
                    mix_transform(&left.1, value, ease((t - left.0) / (p - left.0), &self.easing));
                break;
            }
            result.push(raster(input, width, height, offset, opacity, &transform));
            let next = (index + 1) * u64::from(self.duration) / count;
            delays.push((next - millis) as u32);
        }
        Ok((result, delays))
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn checked_transform(text: &str) -> Result<CssTransform, String> {
    let value = if text.trim() == "none" {
        CssTransform::default()
    } else {
        parse_css_transform(text).map_err(|e| e.to_string())?
    };
    let (sx, sy) = value.scale.unwrap_or((1., 1.));
    if !sx.is_finite() || !sy.is_finite() || sx <= 0. || sy <= 0. || sx > 64. || sy > 64. {
        return Err("keyframe scale factors must be finite, positive, and at most 64".into());
    }
    for v in [value.rotate, value.skew_x, value.skew_y].into_iter().flatten() {
        if !v.is_finite() {
            return Err("keyframe angles must be finite".into());
        }
    }
    Ok(value)
}
fn mix_transform(a: &CssTransform, b: &CssTransform, t: f64) -> CssTransform {
    let at = a.translate.unwrap_or((0, 0));
    let bt = b.translate.unwrap_or((0, 0));
    let ascale = a.scale.unwrap_or((1., 1.));
    let bs = b.scale.unwrap_or((1., 1.));
    CssTransform {
        translate: Some((
            lerp(at.0 as f64, bt.0 as f64, t).round() as i32,
            lerp(at.1 as f64, bt.1 as f64, t).round() as i32,
        )),
        rotate: Some(lerp(a.rotate.unwrap_or(0.), b.rotate.unwrap_or(0.), t)),
        scale: Some((lerp(ascale.0, bs.0, t), lerp(ascale.1, bs.1, t))),
        skew_x: Some(lerp(a.skew_x.unwrap_or(0.), b.skew_x.unwrap_or(0.), t)),
        skew_y: Some(lerp(a.skew_y.unwrap_or(0.), b.skew_y.unwrap_or(0.), t)),
        flip_x: a.flip_x,
        flip_y: a.flip_y,
    }
}
// Inverse affine mapping samples nearest pixel centers without holes. The
// transform origin is the sprite center; offset/translate move on the canvas.
fn raster(
    input: &RgbaImage,
    w: u32,
    h: u32,
    offset: [f64; 2],
    opacity: f64,
    tr: &CssTransform,
) -> RgbaImage {
    let mut output = RgbaImage::new(w, h);
    let (mut sx, mut sy) = tr.scale.unwrap_or((1., 1.));
    if tr.flip_x {
        sx = -sx;
    }
    if tr.flip_y {
        sy = -sy;
    }
    let kx = tr.skew_x.unwrap_or(0.).to_radians().tan();
    let ky = tr.skew_y.unwrap_or(0.).to_radians().tan();
    let (sin, cos) = tr.rotate.unwrap_or(0.).to_radians().sin_cos();
    let (a, b, c, d) = (
        sx * (cos - sin * ky),
        sy * (cos * kx - sin),
        sx * (sin + cos * ky),
        sy * (sin * kx + cos),
    );
    let det = a * d - b * c;
    if !det.is_finite() || det.abs() < 1e-12 {
        return output;
    }
    let (tx, ty) = tr.translate.unwrap_or((0, 0));
    let cx = input.width() as f64 / 2.;
    let cy = input.height() as f64 / 2.;
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let dx = x as f64 + 0.5 - cx - offset[0] - tx as f64;
        let dy = y as f64 + 0.5 - cy - offset[1] - ty as f64;
        let ix = ((d * dx - b * dy) / det + cx).floor();
        let iy = ((-c * dx + a * dy) / det + cy).floor();
        if ix >= 0. && iy >= 0. && ix < input.width() as f64 && iy < input.height() as f64 {
            *pixel = *input.get_pixel(ix as u32, iy as u32);
            pixel.0[3] = (pixel.0[3] as f64 * opacity).round() as u8;
        }
    }
    output
}
