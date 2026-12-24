//! Shape rasterization primitives for pixel-perfect rendering.
//!
//! This module provides functions to convert geometric shapes into sets of
//! integer pixel coordinates using standard rasterization algorithms.

use std::collections::HashSet;

/// Rasterize a set of points.
///
/// Takes a collection of (x, y) coordinates and returns them as a HashSet.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_points;
///
/// let points = vec![(0, 0), (1, 1), (2, 2)];
/// let pixels = rasterize_points(&points);
/// assert_eq!(pixels.len(), 3);
/// assert!(pixels.contains(&(1, 1)));
/// ```
pub fn rasterize_points(points: &[(i32, i32)]) -> HashSet<(i32, i32)> {
    points.iter().copied().collect()
}

/// Rasterize a line using Bresenham's line algorithm.
///
/// Returns all pixels that form a line between two points.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_line;
///
/// let pixels = rasterize_line((0, 0), (3, 3));
/// assert_eq!(pixels.len(), 4);
/// assert!(pixels.contains(&(0, 0)));
/// assert!(pixels.contains(&(3, 3)));
/// ```
pub fn rasterize_line(p0: (i32, i32), p1: (i32, i32)) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    let (mut x0, mut y0) = p0;
    let (x1, y1) = p1;

    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;

    loop {
        pixels.insert((x0, y0));

        if x0 == x1 && y0 == y1 {
            break;
        }

        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }

    pixels
}

/// Rasterize a filled rectangle.
///
/// Returns all pixels within a rectangle defined by top-left corner (x, y)
/// and dimensions (w, h).
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_rect;
///
/// let pixels = rasterize_rect(0, 0, 3, 2);
/// assert_eq!(pixels.len(), 6);
/// assert!(pixels.contains(&(0, 0)));
/// assert!(pixels.contains(&(2, 1)));
/// ```
pub fn rasterize_rect(x: i32, y: i32, w: i32, h: i32) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    if w <= 0 || h <= 0 {
        return pixels;
    }

    for dy in 0..h {
        for dx in 0..w {
            pixels.insert((x + dx, y + dy));
        }
    }

    pixels
}

/// Rasterize a stroked rectangle (outline only).
///
/// Returns pixels forming the outline of a rectangle with specified thickness.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_stroke;
///
/// let pixels = rasterize_stroke(0, 0, 4, 4, 1);
/// assert!(pixels.contains(&(0, 0)));
/// assert!(pixels.contains(&(3, 0)));
/// assert!(!pixels.contains(&(1, 1))); // Interior should be empty
/// ```
pub fn rasterize_stroke(x: i32, y: i32, w: i32, h: i32, thickness: i32) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    if w <= 0 || h <= 0 || thickness <= 0 {
        return pixels;
    }

    // Top and bottom edges
    for dx in 0..w {
        for t in 0..thickness.min(h) {
            pixels.insert((x + dx, y + t)); // Top
            pixels.insert((x + dx, y + h - 1 - t)); // Bottom
        }
    }

    // Left and right edges
    for dy in 0..h {
        for t in 0..thickness.min(w) {
            pixels.insert((x + t, y + dy)); // Left
            pixels.insert((x + w - 1 - t, y + dy)); // Right
        }
    }

    pixels
}

/// Effective corner radius for a `w`x`h` box: `min(r, w/2, h/2)`.
fn effective_radius(w: i32, h: i32, r: u32) -> i32 {
    i32::try_from(r).unwrap_or(i32::MAX).min(w / 2).min(h / 2).max(0)
}

/// Whether the pixel `(dx, dy)` steps in from a corner lies outside that
/// corner's quarter circle of radius `r`, centred `r - 1/2` in from the corner
/// pixel. Compared in doubled integer units, so it is exact.
fn outside_corner(dx: i32, dy: i32, r: i32) -> bool {
    let (ax, ay) = (i64::from(2 * r - 1 - 2 * dx), i64::from(2 * r - 1 - 2 * dy));
    ax * ax + ay * ay > 4 * i64::from(r) * i64::from(r)
}

/// Rasterize a filled rectangle with rounded corners of radius `r`.
///
/// The radius is clamped to `min(r, w/2, h/2)`. A pixel in an `r`x`r` corner
/// box is dropped when its centre lies outside a quarter circle of radius `r`
/// centred `r - 1/2` pixels in from the corner pixel. `r` of 0 or 1 is a plain
/// rectangle.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_rounded_rect;
///
/// let pixels = rasterize_rounded_rect(0, 0, 4, 4, 2);
/// assert_eq!(pixels.len(), 12); // the four corner pixels are cut
/// assert!(!pixels.contains(&(0, 0)));
/// ```
pub fn rasterize_rounded_rect(x: i32, y: i32, w: i32, h: i32, r: u32) -> HashSet<(i32, i32)> {
    let mut pixels = rasterize_rect(x, y, w, h);
    let r = effective_radius(w, h, r);
    if r <= 1 {
        return pixels;
    }
    for dy in 0..r {
        for dx in 0..r {
            if outside_corner(dx, dy, r) {
                pixels.remove(&(x + dx, y + dy));
                pixels.remove(&(x + w - 1 - dx, y + dy));
                pixels.remove(&(x + dx, y + h - 1 - dy));
                pixels.remove(&(x + w - 1 - dx, y + h - 1 - dy));
            }
        }
    }
    pixels
}

/// Rasterize a stroked rectangle with rounded corners.
///
/// The outline follows [`rasterize_rounded_rect`] with the same radius rule; a
/// pixel is on the outline when it is within `thickness` 4-connected steps of
/// the outside, so straight edges are exactly `thickness` wide. Without
/// effective rounding this is identical to [`rasterize_stroke`].
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_rounded_stroke;
///
/// let pixels = rasterize_rounded_stroke(0, 0, 4, 4, 1, 2);
/// assert_eq!(pixels.len(), 8);
/// assert!(!pixels.contains(&(0, 0)) && !pixels.contains(&(1, 1)));
/// ```
pub fn rasterize_rounded_stroke(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    thickness: i32,
    r: u32,
) -> HashSet<(i32, i32)> {
    if effective_radius(w, h, r) <= 1 || thickness <= 0 {
        return rasterize_stroke(x, y, w, h, thickness);
    }
    let filled = rasterize_rounded_rect(x, y, w, h, r);
    let mut interior = filled.clone();
    for _ in 0..thickness {
        interior = interior
            .iter()
            .copied()
            .filter(|&(px, py)| {
                [(px - 1, py), (px + 1, py), (px, py - 1), (px, py + 1)]
                    .iter()
                    .all(|p| interior.contains(p))
            })
            .collect();
        if interior.is_empty() {
            break;
        }
    }
    filled.difference(&interior).copied().collect()
}

/// Rasterize a filled ellipse with conventional pixel-art rounding.
///
/// Returns all pixels within an ellipse centered at (cx, cy) with radii
/// (rx, ry): a pixel is inside when `(dx/(rx+0.5))² + (dy/(ry+0.5))² <= 1`.
/// The +0.5 treats each radius as extending to the edge of the boundary
/// pixel, which produces the round shapes pixel artists expect (the
/// previous midpoint-walk implementation produced angular discs and could
/// overshoot the radius by one pixel on the widest rows).
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_ellipse;
///
/// let pixels = rasterize_ellipse(5, 5, 3, 2);
/// assert!(pixels.contains(&(5, 5))); // Center
/// assert!(pixels.len() > 0);
/// // Never wider than the diameter:
/// assert!(pixels.iter().all(|&(x, y)| (x - 5).abs() <= 3 && (y - 5).abs() <= 2));
/// ```
pub fn rasterize_ellipse(cx: i32, cy: i32, rx: i32, ry: i32) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    if rx <= 0 || ry <= 0 {
        return pixels;
    }

    let a = rx as f64 + 0.5;
    let b = ry as f64 + 0.5;
    for dy in -ry..=ry {
        let t = 1.0 - (dy as f64 / b).powi(2);
        let half_width = (a * t.sqrt()).floor() as i32;
        let half_width = half_width.min(rx); // rounding may not exceed the radius
        for dx in -half_width..=half_width {
            pixels.insert((cx + dx, cy + dy));
        }
    }

    pixels
}

/// Rasterize an annulus with exactly the same rounded edges as circles.
/// Inner radius zero leaves a filled disk; otherwise subtract the inner disk.
pub fn rasterize_ring(cx: i32, cy: i32, outer: i32, inner: i32) -> HashSet<(i32, i32)> {
    if outer <= 0 || inner < 0 || inner > outer {
        return HashSet::new();
    }
    let mut pixels = rasterize_ellipse(cx, cy, outer, outer);
    if inner > 0 {
        let hole = rasterize_ellipse(cx, cy, inner, inner);
        pixels.retain(|pixel| !hole.contains(pixel));
    }
    pixels
}

/// Rasterize a clockwise sector in screen coordinates, with zero along +x.
/// The start ray is included and the end ray excluded; sweeps >=360 are full rings.
pub fn rasterize_arc(
    cx: i32,
    cy: i32,
    outer: i32,
    inner: i32,
    start: f64,
    end: f64,
) -> HashSet<(i32, i32)> {
    if !start.is_finite() || !end.is_finite() {
        return HashSet::new();
    }
    let mut pixels = rasterize_ring(cx, cy, outer, inner);
    let sweep = end - start;
    if sweep.abs() >= 360.0 {
        return pixels;
    }
    let sweep = sweep.rem_euclid(360.0);
    let start = start.rem_euclid(360.0);
    pixels.retain(|&(x, y)| {
        if x == cx && y == cy {
            return sweep > 0.0;
        }
        let angle = f64::from(y - cy).atan2(f64::from(x - cx)).to_degrees().rem_euclid(360.0);
        (angle - start).rem_euclid(360.0) < sweep
    });
    pixels
}

// ============================================================================
// Compound Operations
// ============================================================================

/// Combine all pixels from multiple regions into a single set.
///
/// Returns the union of all input regions. Empty regions are skipped.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::union;
/// use std::collections::HashSet;
///
/// let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
/// let region2: HashSet<(i32, i32)> = [(1, 0), (2, 0)].into_iter().collect();
/// let result = union(&[region1, region2]);
/// assert_eq!(result.len(), 3);
/// assert!(result.contains(&(0, 0)));
/// assert!(result.contains(&(1, 0)));
/// assert!(result.contains(&(2, 0)));
/// ```
pub fn union(regions: &[HashSet<(i32, i32)>]) -> HashSet<(i32, i32)> {
    let mut result = HashSet::new();
    for region in regions {
        for pixel in region {
            result.insert(*pixel);
        }
    }
    result
}

/// Remove pixels from a base region that appear in any of the removal regions.
///
/// Returns pixels that are in `base` but not in any of `removals`.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::subtract;
/// use std::collections::HashSet;
///
/// let base: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0)].into_iter().collect();
/// let remove: HashSet<(i32, i32)> = [(1, 0)].into_iter().collect();
/// let result = subtract(&base, &[remove]);
/// assert_eq!(result.len(), 2);
/// assert!(result.contains(&(0, 0)));
/// assert!(result.contains(&(2, 0)));
/// assert!(!result.contains(&(1, 0)));
/// ```
pub fn subtract(
    base: &HashSet<(i32, i32)>,
    removals: &[HashSet<(i32, i32)>],
) -> HashSet<(i32, i32)> {
    let mut result = base.clone();
    for removal in removals {
        for pixel in removal {
            result.remove(pixel);
        }
    }
    result
}

/// Select source pixels by inward graph distance from the boundary.
/// Boundary pixels have depth zero; holes and disconnected components count.
pub fn inset_band(
    pixels: &HashSet<(i32, i32)>,
    from: u32,
    to: Option<u32>,
    diagonal: bool,
) -> HashSet<(i32, i32)> {
    use std::collections::{HashMap, VecDeque};
    let neighbors: &[(i32, i32)] = if diagonal {
        &[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]
    } else {
        &[(-1, 0), (1, 0), (0, -1), (0, 1)]
    };
    let adjacent =
        |(x, y): (i32, i32), (dx, dy): (i32, i32)| x.checked_add(dx).zip(y.checked_add(dy));
    let mut depths = HashMap::new();
    let mut queue = VecDeque::new();
    for &pixel in pixels {
        if neighbors.iter().any(|&offset| {
            adjacent(pixel, offset).is_none_or(|neighbor| !pixels.contains(&neighbor))
        }) {
            depths.insert(pixel, 0_u32);
            queue.push_back(pixel);
        }
    }
    while let Some(pixel) = queue.pop_front() {
        let next_depth = depths[&pixel] + 1;
        for &offset in neighbors {
            if let Some(neighbor) = adjacent(pixel, offset) {
                if pixels.contains(&neighbor) && !depths.contains_key(&neighbor) {
                    depths.insert(neighbor, next_depth);
                    queue.push_back(neighbor);
                }
            }
        }
    }
    depths
        .into_iter()
        .filter_map(|(pixel, depth)| {
            (depth >= from && to.is_none_or(|end| depth < end)).then_some(pixel)
        })
        .collect()
}

/// Grow a region outward by `thickness` pixels (morphological dilation).
///
/// Each iteration adds every empty neighbor of a set pixel. With
/// `diagonal = true` the 8-connected (Moore) neighborhood is used, so convex
/// corners are filled and the result fully surrounds the shape; with `false`
/// only the 4-connected (von Neumann) neighbors are added. `thickness` of 0
/// returns a copy unchanged.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::dilate;
/// use std::collections::HashSet;
///
/// let dot: HashSet<(i32, i32)> = [(2, 2)].into_iter().collect();
/// // 8-connected dilation of a single pixel yields a 3x3 block (9 pixels).
/// assert_eq!(dilate(&dot, 1, true).len(), 9);
/// // 4-connected yields a plus shape (5 pixels).
/// assert_eq!(dilate(&dot, 1, false).len(), 5);
/// ```
pub fn dilate(pixels: &HashSet<(i32, i32)>, thickness: i32, diagonal: bool) -> HashSet<(i32, i32)> {
    let neighbors: &[(i32, i32)] = if diagonal {
        &[(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)]
    } else {
        &[(0, -1), (-1, 0), (1, 0), (0, 1)]
    };
    let mut current = pixels.clone();
    for _ in 0..thickness.max(0) {
        let mut next = current.clone();
        for &(x, y) in &current {
            for (dx, dy) in neighbors {
                next.insert((x + dx, y + dy));
            }
        }
        current = next;
    }
    current
}

/// Find pixels that appear in all input regions.
///
/// Returns the intersection of all input regions. If no regions are provided,
/// returns an empty set. If only one region is provided, returns a copy of it.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::intersect;
/// use std::collections::HashSet;
///
/// let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0)].into_iter().collect();
/// let region2: HashSet<(i32, i32)> = [(1, 0), (2, 0), (3, 0)].into_iter().collect();
/// let result = intersect(&[region1, region2]);
/// assert_eq!(result.len(), 2);
/// assert!(result.contains(&(1, 0)));
/// assert!(result.contains(&(2, 0)));
/// ```
pub fn intersect(regions: &[HashSet<(i32, i32)>]) -> HashSet<(i32, i32)> {
    if regions.is_empty() {
        return HashSet::new();
    }

    let mut result = regions[0].clone();
    for region in &regions[1..] {
        result.retain(|pixel| region.contains(pixel));
    }
    result
}

// ============================================================================
// Fill Operations
// ============================================================================

/// Perform a flood fill operation bounded by a boundary region.
///
/// Fills all pixels reachable from the seed point that are not part of the
/// boundary, staying within the specified canvas bounds. Uses 4-connectivity
/// (cardinal directions only).
///
/// If `seed` is `None`, the function attempts to auto-detect an interior point
/// by finding the centroid of the boundary's bounding box and searching for
/// a valid starting point.
///
/// # Arguments
///
/// * `boundary` - Set of pixels that act as walls for the flood fill
/// * `seed` - Optional starting point; if None, auto-detects interior point
/// * `canvas_width` - Width of the canvas (x range: 0..canvas_width)
/// * `canvas_height` - Height of the canvas (y range: 0..canvas_height)
///
/// # Returns
///
/// A HashSet of all filled pixels (excluding the boundary itself).
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::{rasterize_stroke, flood_fill};
///
/// // Create a hollow rectangle as boundary
/// let boundary = rasterize_stroke(1, 1, 5, 5, 1);
/// // Fill from the center
/// let filled = flood_fill(&boundary, Some((3, 3)), 10, 10);
/// assert!(filled.contains(&(2, 2)));
/// assert!(filled.contains(&(3, 3)));
/// assert!(!filled.contains(&(1, 1))); // Boundary not included
/// ```
pub fn flood_fill(
    boundary: &HashSet<(i32, i32)>,
    seed: Option<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
) -> HashSet<(i32, i32)> {
    let mut filled = HashSet::new();

    if canvas_width <= 0 || canvas_height <= 0 {
        return filled;
    }

    // Determine seed point
    let seed_point = match seed {
        Some(s) => s,
        None => match find_interior_seed(boundary, canvas_width, canvas_height) {
            Some(s) => s,
            None => return filled, // No valid seed found
        },
    };

    // Validate seed is within bounds and not on boundary
    if !is_valid_fill_point(seed_point, boundary, canvas_width, canvas_height) {
        return filled;
    }

    // BFS flood fill
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(seed_point);
    filled.insert(seed_point);

    while let Some((x, y)) = queue.pop_front() {
        // 4-connectivity: check cardinal directions
        let neighbors = [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];

        for neighbor in neighbors {
            if is_valid_fill_point(neighbor, boundary, canvas_width, canvas_height)
                && !filled.contains(&neighbor)
            {
                filled.insert(neighbor);
                queue.push_back(neighbor);
            }
        }
    }

    filled
}

/// Perform a flood fill with exclusion regions (holes).
///
/// Similar to `flood_fill`, but also excludes pixels in the `except` regions
/// from being filled. This is useful for filling around holes or other
/// obstacles within a bounded region.
///
/// # Arguments
///
/// * `boundary` - Set of pixels that act as walls for the flood fill
/// * `except` - Additional regions to exclude from filling (treated as obstacles)
/// * `seed` - Optional starting point; if None, auto-detects interior point
/// * `canvas_width` - Width of the canvas
/// * `canvas_height` - Height of the canvas
///
/// # Returns
///
/// A HashSet of all filled pixels (excluding boundary and except regions).
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::{rasterize_stroke, rasterize_rect, flood_fill_except};
///
/// // Create a hollow rectangle as boundary
/// let boundary = rasterize_stroke(0, 0, 10, 10, 1);
/// // Create a hole in the middle
/// let hole = rasterize_rect(4, 4, 2, 2);
/// // Fill around the hole
/// let filled = flood_fill_except(&boundary, &[hole], Some((2, 2)), 10, 10);
/// assert!(filled.contains(&(2, 2)));
/// assert!(!filled.contains(&(4, 4))); // Hole not filled
/// ```
pub fn flood_fill_except(
    boundary: &HashSet<(i32, i32)>,
    except: &[HashSet<(i32, i32)>],
    seed: Option<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
) -> HashSet<(i32, i32)> {
    // Combine boundary with all except regions
    let mut combined_boundary = boundary.clone();
    for region in except {
        for pixel in region {
            combined_boundary.insert(*pixel);
        }
    }

    flood_fill(&combined_boundary, seed, canvas_width, canvas_height)
}

/// Check if a point is valid for flood fill.
fn is_valid_fill_point(
    point: (i32, i32),
    boundary: &HashSet<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
) -> bool {
    let (x, y) = point;
    x >= 0 && x < canvas_width && y >= 0 && y < canvas_height && !boundary.contains(&point)
}

/// Find an enclosed pixel, preferring the boundary's bounding-box centre.
/// Pixels reachable from a free canvas edge are exterior, even when they lie
/// inside the bounding box of a concave boundary.
fn find_interior_seed(
    boundary: &HashSet<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
) -> Option<(i32, i32)> {
    if canvas_width <= 0 || canvas_height <= 0 {
        return None;
    }
    if boundary.is_empty() {
        return Some((0, 0));
    }
    let mut exterior = HashSet::new();
    let mut queue = std::collections::VecDeque::new();
    for x in 0..canvas_width {
        for point in [(x, 0), (x, canvas_height - 1)] {
            if !boundary.contains(&point) && exterior.insert(point) {
                queue.push_back(point);
            }
        }
    }
    for y in 0..canvas_height {
        for point in [(0, y), (canvas_width - 1, y)] {
            if !boundary.contains(&point) && exterior.insert(point) {
                queue.push_back(point);
            }
        }
    }
    while let Some((x, y)) = queue.pop_front() {
        for point in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if is_valid_fill_point(point, boundary, canvas_width, canvas_height)
                && exterior.insert(point)
            {
                queue.push_back(point);
            }
        }
    }
    let min_x = boundary.iter().map(|(x, _)| i64::from(*x)).min()?;
    let max_x = boundary.iter().map(|(x, _)| i64::from(*x)).max()?;
    let min_y = boundary.iter().map(|(_, y)| i64::from(*y)).min()?;
    let max_y = boundary.iter().map(|(_, y)| i64::from(*y)).max()?;
    let centre = ((min_x + max_x) / 2, (min_y + max_y) / 2);
    (0..canvas_height)
        .flat_map(|y| (0..canvas_width).map(move |x| (x, y)))
        .filter(|p| !boundary.contains(p) && !exterior.contains(p))
        .min_by_key(|&(x, y)| {
            ((i64::from(x) - centre.0).abs() + (i64::from(y) - centre.1).abs(), y, x)
        })
}

/// Rasterize a filled polygon using scanline fill algorithm.
///
/// Returns all pixels within a polygon defined by a list of vertices.
/// Uses an even-odd fill rule. A vertex is the pixel `(x, y)` and is always
/// part of the result, so a single point at the top is a row of one pixel.
/// [`rasterize_polygon_centers`] fills without that tip.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::rasterize_polygon;
///
/// let triangle = vec![(0, 0), (4, 0), (2, 3)];
/// let pixels = rasterize_polygon(&triangle);
/// assert!(pixels.len() > 0);
/// assert!(pixels.contains(&(2, 1)));
/// ```
pub fn rasterize_polygon(vertices: &[(i32, i32)]) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    if vertices.len() < 3 {
        return pixels;
    }

    // Find bounding box
    let min_y = vertices.iter().map(|(_, y)| *y).min().expect("vertices has >= 3 elements");
    let max_y = vertices.iter().map(|(_, y)| *y).max().expect("vertices has >= 3 elements");

    // First, add all vertices to ensure they're included
    // (vertices on the boundary should always be part of the filled polygon)
    for &(x, y) in vertices {
        pixels.insert((x, y));
    }

    // Scanline fill
    for y in min_y..=max_y {
        let mut intersections = Vec::new();

        // Find intersections with edges
        for i in 0..vertices.len() {
            let j = (i + 1) % vertices.len();
            let (x1, y1) = vertices[i];
            let (x2, y2) = vertices[j];

            // Skip horizontal edges (handled separately below)
            if y1 == y2 {
                // For horizontal edges at this y, fill the entire segment
                if y1 == y {
                    let x_min = x1.min(x2);
                    let x_max = x1.max(x2);
                    for x in x_min..=x_max {
                        pixels.insert((x, y));
                    }
                }
                continue;
            }

            // Check if scanline intersects this edge
            // IMPORTANT: Use exclusive upper bound to avoid double-counting vertices.
            // When a scanline passes through a vertex where two edges meet, we want
            // to count that intersection exactly once, not twice.
            // By excluding the maximum y (upper endpoint), each vertex is counted
            // only by the edge for which it is the lower endpoint.
            let y_min = y1.min(y2);
            let y_max = y1.max(y2);
            if y >= y_min && y < y_max {
                let x = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
                intersections.push(x);
            }
        }

        // Sort intersections
        intersections.sort_unstable();

        // Fill between pairs of intersections
        for chunk in intersections.chunks(2) {
            if chunk.len() == 2 {
                let x_start = chunk[0];
                let x_end = chunk[1];
                for x in x_start..=x_end {
                    pixels.insert((x, y));
                }
            }
        }
    }

    pixels
}

/// Rasterize a filled polygon by sampling the centers of the pixels.
///
/// A vertex `(x, y)` is a point of the pixel grid, the top left corner of the
/// pixel `(x, y)`. A pixel is part of the result when its center
/// `(x + 1/2, y + 1/2)` is inside the polygon (even-odd) or on its edge. The
/// comparison is exact, so the winding does not matter and a symmetric polygon
/// gives a symmetric result.
///
/// # Examples
///
/// ```
/// use pixelsrc::shapes::{rasterize_polygon_centers, rasterize_rect};
///
/// // A square covers as many pixels as the rectangle of the same size.
/// let square = rasterize_polygon_centers(&[(0, 0), (4, 0), (4, 4), (0, 4)]);
/// assert_eq!(square, rasterize_rect(0, 0, 4, 4));
///
/// // The first row of a roof is two pixels wide, on both sides of the point.
/// let roof = rasterize_polygon_centers(&[(8, 0), (16, 4), (0, 4)]);
/// assert!(roof.contains(&(7, 0)) && roof.contains(&(8, 0)));
/// assert_eq!(roof.iter().filter(|(_, y)| *y == 0).count(), 2);
/// ```
pub fn rasterize_polygon_centers(vertices: &[(i32, i32)]) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();
    if vertices.len() < 3 {
        return pixels;
    }
    let min_y = vertices.iter().map(|(_, y)| *y).min().expect("vertices has >= 3 elements");
    let max_y = vertices.iter().map(|(_, y)| *y).max().expect("vertices has >= 3 elements");

    for y in min_y..max_y {
        // Where the edges cross this row of centers, half a pixel to the left,
        // as exact fractions (numerator, positive denominator).
        let mut crossings: Vec<(i128, i128)> = Vec::new();
        for (i, &from) in vertices.iter().enumerate() {
            let to = vertices[(i + 1) % vertices.len()];
            // The same edge gives the same fraction in both directions.
            let ((x1, y1), (x2, y2)) = if from.1 <= to.1 { (from, to) } else { (to, from) };
            // A center is never level with a vertex, so no crossing counts twice.
            if y1 <= y && y < y2 {
                let (x1, y1) = (i128::from(x1), i128::from(y1));
                let (width, height) = (i128::from(x2) - x1, i128::from(y2) - y1);
                let down = 2 * (i128::from(y) - y1) + 1;
                crossings.push(((2 * x1 - 1) * height + down * width, 2 * height));
            }
        }
        crossings.sort_unstable_by(|a, b| (a.0 * b.1).cmp(&(b.0 * a.1)));
        for pair in crossings.chunks(2) {
            let &[left, right] = pair else { continue };
            // First center at or after the left crossing, last one up to the right.
            let start = -(-left.0).div_euclid(left.1);
            let end = right.0.div_euclid(right.1);
            pixels.extend((start..=end).filter_map(|x| Some((i32::try_from(x).ok()?, y))));
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rasterize_points() {
        let points = vec![(0, 0), (1, 1), (2, 2)];
        let pixels = rasterize_points(&points);
        assert_eq!(pixels.len(), 3);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(1, 1)));
        assert!(pixels.contains(&(2, 2)));
    }

    #[test]
    fn test_rasterize_points_duplicates() {
        let points = vec![(0, 0), (0, 0), (1, 1)];
        let pixels = rasterize_points(&points);
        assert_eq!(pixels.len(), 2);
    }

    #[test]
    fn test_rasterize_line_horizontal() {
        let pixels = rasterize_line((0, 0), (3, 0));
        assert_eq!(pixels.len(), 4);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(1, 0)));
        assert!(pixels.contains(&(2, 0)));
        assert!(pixels.contains(&(3, 0)));
    }

    #[test]
    fn test_rasterize_line_vertical() {
        let pixels = rasterize_line((0, 0), (0, 3));
        assert_eq!(pixels.len(), 4);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(0, 1)));
        assert!(pixels.contains(&(0, 2)));
        assert!(pixels.contains(&(0, 3)));
    }

    #[test]
    fn test_rasterize_line_diagonal() {
        let pixels = rasterize_line((0, 0), (3, 3));
        assert_eq!(pixels.len(), 4);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(1, 1)));
        assert!(pixels.contains(&(2, 2)));
        assert!(pixels.contains(&(3, 3)));
    }

    #[test]
    fn test_rasterize_line_negative_coords() {
        let pixels = rasterize_line((-2, -2), (2, 2));
        assert!(pixels.contains(&(-2, -2)));
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(2, 2)));
    }

    #[test]
    fn test_rasterize_rect() {
        let pixels = rasterize_rect(0, 0, 3, 2);
        assert_eq!(pixels.len(), 6);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(1, 0)));
        assert!(pixels.contains(&(2, 0)));
        assert!(pixels.contains(&(0, 1)));
        assert!(pixels.contains(&(1, 1)));
        assert!(pixels.contains(&(2, 1)));
    }

    #[test]
    fn test_rasterize_rect_zero_size() {
        let pixels = rasterize_rect(0, 0, 0, 2);
        assert_eq!(pixels.len(), 0);

        let pixels = rasterize_rect(0, 0, 2, 0);
        assert_eq!(pixels.len(), 0);
    }

    #[test]
    fn test_rasterize_rect_negative_coords() {
        let pixels = rasterize_rect(-2, -2, 2, 2);
        assert_eq!(pixels.len(), 4);
        assert!(pixels.contains(&(-2, -2)));
        assert!(pixels.contains(&(-1, -1)));
    }

    #[test]
    fn test_rasterize_stroke_basic() {
        let pixels = rasterize_stroke(0, 0, 4, 4, 1);

        // Check corners
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(3, 0)));
        assert!(pixels.contains(&(0, 3)));
        assert!(pixels.contains(&(3, 3)));

        // Check interior is empty (except edges)
        assert!(!pixels.contains(&(1, 1)));
        assert!(!pixels.contains(&(2, 2)));
    }

    #[test]
    fn test_rasterize_stroke_thick() {
        let pixels = rasterize_stroke(0, 0, 5, 5, 2);

        // Should have thicker edges
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(1, 0)));
        assert!(pixels.contains(&(0, 1)));

        // Center should still be empty
        assert!(!pixels.contains(&(2, 2)));
    }

    #[test]
    fn test_rasterize_stroke_zero_thickness() {
        let pixels = rasterize_stroke(0, 0, 4, 4, 0);
        assert_eq!(pixels.len(), 0);
    }

    #[test]
    fn test_rasterize_ellipse_circle() {
        let pixels = rasterize_ellipse(5, 5, 3, 3);
        assert!(pixels.contains(&(5, 5))); // Center
        assert!(!pixels.is_empty());
    }

    /// Golden test: per-row widths of circles must match the conventional
    /// pixel-art circle (hw = floor((r+0.5)·sqrt(1-(dy/(r+0.5))²))), stay
    /// symmetric, and never exceed the diameter. The old midpoint walk
    /// produced 5,9,11,13,15,16,16,16,16,16,… for r=7 — angular AND one
    /// pixel too wide in the middle.
    #[test]
    fn test_rasterize_circle_golden_row_widths() {
        for r in 2..=16 {
            let c = 20; // comfortably inside positive space
            let pixels = rasterize_ellipse(c, c, r, r);
            let rf = r as f64 + 0.5;
            for dy in -r..=r {
                let expected_hw =
                    ((rf * (1.0 - (dy as f64 / rf).powi(2)).sqrt()).floor() as i32).min(r);
                let row: Vec<i32> =
                    pixels.iter().filter(|&&(_, y)| y == c + dy).map(|&(x, _)| x).collect();
                let min_x = *row.iter().min().expect("row present");
                let max_x = *row.iter().max().expect("row present");
                assert_eq!(
                    (min_x, max_x),
                    (c - expected_hw, c + expected_hw),
                    "r={} dy={}: row span wrong",
                    r,
                    dy
                );
                assert_eq!(
                    row.len() as i32,
                    2 * expected_hw + 1,
                    "r={} dy={}: row has holes",
                    r,
                    dy
                );
            }
            // No pixel outside the bounding box (the old overshoot bug).
            assert!(
                pixels.iter().all(|&(x, y)| (x - c).abs() <= r && (y - c).abs() <= r),
                "r={}: pixels exceed radius",
                r
            );
        }
    }

    /// The r=7 disc reads round: the top row is narrow, widths increase
    /// monotonically to the equator, and the equator is exactly 2r+1 wide.
    #[test]
    fn test_rasterize_circle_r7_shape() {
        let pixels = rasterize_ellipse(7, 7, 7, 7);
        let width_at = |dy: i32| pixels.iter().filter(|&&(_, y)| y == 7 + dy).count() as i32;
        assert_eq!(width_at(0), 15, "equator is the full diameter");
        assert_eq!(width_at(-7), 5, "polar row is narrow (round, not flat)");
        for dy in 0..7 {
            assert!(
                width_at(dy) >= width_at(dy + 1),
                "widths shrink monotonically toward the pole (dy={})",
                dy
            );
        }
    }

    #[test]
    fn test_rasterize_ellipse_horizontal() {
        let pixels = rasterize_ellipse(5, 5, 4, 2);
        assert!(pixels.contains(&(5, 5))); // Center
        assert!(!pixels.is_empty());
    }

    #[test]
    fn test_rasterize_ellipse_zero_radius() {
        let pixels = rasterize_ellipse(5, 5, 0, 3);
        assert_eq!(pixels.len(), 0);

        let pixels = rasterize_ellipse(5, 5, 3, 0);
        assert_eq!(pixels.len(), 0);
    }

    #[test]
    fn test_rasterize_polygon_triangle() {
        let triangle = vec![(0, 0), (4, 0), (2, 3)];
        let pixels = rasterize_polygon(&triangle);

        assert!(!pixels.is_empty());

        // Check base
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(4, 0)));

        // Check interior point
        assert!(pixels.contains(&(2, 1)));
    }

    #[test]
    fn test_rasterize_polygon_square() {
        let square = vec![(0, 0), (3, 0), (3, 3), (0, 3)];
        let pixels = rasterize_polygon(&square);

        assert_eq!(pixels.len(), 16);

        // Check corners
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(3, 0)));
        assert!(pixels.contains(&(3, 3)));
        assert!(pixels.contains(&(0, 3)));

        // Check interior
        assert!(pixels.contains(&(1, 1)));
        assert!(pixels.contains(&(2, 2)));
    }

    #[test]
    fn test_rasterize_polygon_too_few_vertices() {
        let pixels = rasterize_polygon(&[(0, 0), (1, 1)]);
        assert_eq!(pixels.len(), 0);
    }

    #[test]
    fn test_rasterize_polygon_negative_coords() {
        let triangle = vec![(-2, -2), (2, -2), (0, 2)];
        let pixels = rasterize_polygon(&triangle);
        assert!(!pixels.is_empty());
        assert!(pixels.contains(&(0, 0)));
    }

    #[test]
    fn test_rasterize_polygon_hexagon_no_gaps() {
        // Hexagon with 6 vertices - should have no horizontal gaps/stripes
        // This tests the scanline algorithm's vertex handling
        let hexagon = vec![
            (5, 0), // top
            (9, 2), // upper right
            (9, 6), // lower right
            (5, 8), // bottom
            (1, 6), // lower left
            (1, 2), // upper left
        ];
        let pixels = rasterize_polygon(&hexagon);

        // Check that every row from y=0 to y=8 has at least some pixels
        // A gap/stripe bug would result in missing rows
        for y in 0..=8 {
            let row_pixels: Vec<_> = pixels.iter().filter(|(_, py)| *py == y).collect();
            assert!(
                !row_pixels.is_empty(),
                "Row y={} has no pixels - stripe artifact detected!",
                y
            );
        }
    }

    #[test]
    fn test_rasterize_polygon_convex_no_stripes() {
        // Pentagon (5 vertices) - another test for vertex handling
        let pentagon = vec![
            (5, 0),  // top
            (10, 4), // right
            (8, 10), // bottom right
            (2, 10), // bottom left
            (0, 4),  // left
        ];
        let pixels = rasterize_polygon(&pentagon);

        // Every row from min_y to max_y should have pixels
        for y in 0..=10 {
            let row_pixels: Vec<_> = pixels.iter().filter(|(_, py)| *py == y).collect();
            assert!(
                !row_pixels.is_empty(),
                "Row y={} has no pixels - stripe artifact detected!",
                y
            );
        }
    }

    #[test]
    fn test_rasterize_polygon_vertex_double_count() {
        // This test checks for the classic scanline bug where vertices
        // are double-counted (once for each edge meeting at the vertex).
        // The bug manifests when a scanline passes through a vertex where
        // edges have different slopes.
        //
        // Diamond shape where scanline at y=2 passes through vertex:
        //     *     (2,0)
        //    / \
        //   *   *   (0,2) and (4,2) - these are the critical vertices
        //    \ /
        //     *     (2,4)
        let diamond = vec![
            (2, 0), // top
            (4, 2), // right
            (2, 4), // bottom
            (0, 2), // left
        ];
        let pixels = rasterize_polygon(&diamond);

        // Row y=2 passes through vertices at (0,2) and (4,2)
        // With correct handling, pixels should be filled from x=0 to x=4
        // With double-counting bug, might get no fill or wrong fill
        let row2_pixels: Vec<_> = pixels.iter().filter(|(_, y)| *y == 2).collect();
        assert!(
            row2_pixels.len() >= 5,
            "Row y=2 should have at least 5 pixels (0..=4), got {} pixels: {:?}",
            row2_pixels.len(),
            row2_pixels
        );

        // Verify specific pixels in row 2
        assert!(pixels.contains(&(0, 2)), "Missing left vertex pixel at (0,2)");
        assert!(pixels.contains(&(2, 2)), "Missing center pixel at (2,2)");
        assert!(pixels.contains(&(4, 2)), "Missing right vertex pixel at (4,2)");
    }

    #[test]
    fn test_rasterize_polygon_local_minmax_vertices() {
        // Test vertices that are local minima/maxima in y-direction
        // These require special handling in scanline algorithms
        //
        //       * (5, 0) - local max
        //      / \
        //     /   \
        //    * (0,5) * (10,5)
        //     \   /
        //      \ /
        //       * (5, 10) - local min
        let shape = vec![
            (5, 0),  // top (local max)
            (10, 5), // right
            (5, 10), // bottom (local min)
            (0, 5),  // left
        ];
        let pixels = rasterize_polygon(&shape);

        // Every row should have pixels
        for y in 0..=10 {
            let row_count = pixels.iter().filter(|(_, py)| *py == y).count();
            assert!(row_count > 0, "Row y={} is empty - scanline vertex handling bug!", y);
        }

        // The widest row should be y=5 (through both side vertices)
        let row5_count = pixels.iter().filter(|(_, y)| *y == 5).count();
        assert!(
            row5_count >= 11,
            "Row y=5 should span x=0 to x=10 (11 pixels), got {} pixels",
            row5_count
        );
    }

    // ========================================================================
    // Compound Operations Tests
    // ========================================================================

    #[test]
    fn test_union_basic() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(1, 0), (2, 0)].into_iter().collect();
        let result = union(&[region1, region2]);
        assert_eq!(result.len(), 3);
        assert!(result.contains(&(0, 0)));
        assert!(result.contains(&(1, 0)));
        assert!(result.contains(&(2, 0)));
    }

    #[test]
    fn test_union_no_overlap() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(5, 5), (6, 5)].into_iter().collect();
        let result = union(&[region1, region2]);
        assert_eq!(result.len(), 4);
    }

    #[test]
    fn test_union_full_overlap() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = union(&[region1, region2]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_union_empty_input() {
        let result: HashSet<(i32, i32)> = union(&[]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_union_single_region() {
        let region: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = union(&[region]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_union_with_empty_region() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = HashSet::new();
        let result = union(&[region1, region2]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_union_multiple_regions() {
        let region1: HashSet<(i32, i32)> = [(0, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(1, 0)].into_iter().collect();
        let region3: HashSet<(i32, i32)> = [(2, 0)].into_iter().collect();
        let result = union(&[region1, region2, region3]);
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn test_subtract_basic() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0)].into_iter().collect();
        let remove: HashSet<(i32, i32)> = [(1, 0)].into_iter().collect();
        let result = subtract(&base, &[remove]);
        assert_eq!(result.len(), 2);
        assert!(result.contains(&(0, 0)));
        assert!(result.contains(&(2, 0)));
        assert!(!result.contains(&(1, 0)));
    }

    #[test]
    fn test_subtract_no_overlap() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let remove: HashSet<(i32, i32)> = [(5, 5)].into_iter().collect();
        let result = subtract(&base, &[remove]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_subtract_full_removal() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let remove: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = subtract(&base, &[remove]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_subtract_empty_base() {
        let base: HashSet<(i32, i32)> = HashSet::new();
        let remove: HashSet<(i32, i32)> = [(1, 0)].into_iter().collect();
        let result = subtract(&base, &[remove]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_subtract_empty_removals() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = subtract(&base, &[]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_subtract_with_empty_removal() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let remove: HashSet<(i32, i32)> = HashSet::new();
        let result = subtract(&base, &[remove]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_subtract_multiple_removals() {
        let base: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0), (3, 0)].into_iter().collect();
        let remove1: HashSet<(i32, i32)> = [(0, 0)].into_iter().collect();
        let remove2: HashSet<(i32, i32)> = [(3, 0)].into_iter().collect();
        let result = subtract(&base, &[remove1, remove2]);
        assert_eq!(result.len(), 2);
        assert!(result.contains(&(1, 0)));
        assert!(result.contains(&(2, 0)));
    }

    #[test]
    fn test_intersect_basic() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(1, 0), (2, 0), (3, 0)].into_iter().collect();
        let result = intersect(&[region1, region2]);
        assert_eq!(result.len(), 2);
        assert!(result.contains(&(1, 0)));
        assert!(result.contains(&(2, 0)));
    }

    #[test]
    fn test_intersect_no_overlap() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(5, 5), (6, 5)].into_iter().collect();
        let result = intersect(&[region1, region2]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_intersect_full_overlap() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = intersect(&[region1, region2]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_intersect_empty_input() {
        let result: HashSet<(i32, i32)> = intersect(&[]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_intersect_single_region() {
        let region: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let result = intersect(&[region]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_intersect_with_empty_region() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = HashSet::new();
        let result = intersect(&[region1, region2]);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_intersect_multiple_regions() {
        let region1: HashSet<(i32, i32)> = [(0, 0), (1, 0), (2, 0)].into_iter().collect();
        let region2: HashSet<(i32, i32)> = [(1, 0), (2, 0), (3, 0)].into_iter().collect();
        let region3: HashSet<(i32, i32)> = [(2, 0), (3, 0), (4, 0)].into_iter().collect();
        let result = intersect(&[region1, region2, region3]);
        assert_eq!(result.len(), 1);
        assert!(result.contains(&(2, 0)));
    }

    // ========================================================================
    // Flood Fill Tests
    // ========================================================================

    #[test]
    fn test_flood_fill_basic() {
        // Create a hollow rectangle as boundary (5x5 with 1px border)
        let boundary = rasterize_stroke(0, 0, 5, 5, 1);
        // Fill from the center
        let filled = flood_fill(&boundary, Some((2, 2)), 10, 10);

        // Should fill the interior (3x3 = 9 pixels)
        assert_eq!(filled.len(), 9);
        assert!(filled.contains(&(1, 1)));
        assert!(filled.contains(&(2, 2)));
        assert!(filled.contains(&(3, 3)));

        // Should not include boundary
        assert!(!filled.contains(&(0, 0)));
        assert!(!filled.contains(&(4, 4)));
    }

    #[test]
    fn test_flood_fill_auto_seed() {
        // Create a hollow rectangle
        let boundary = rasterize_stroke(1, 1, 5, 5, 1);
        // Auto-detect seed
        let filled = flood_fill(&boundary, None, 10, 10);

        // Should find interior and fill it
        assert!(!filled.is_empty());
        assert!(filled.contains(&(3, 3))); // Center of rectangle
    }

    #[test]
    fn test_flood_fill_seed_on_boundary() {
        let boundary = rasterize_stroke(0, 0, 5, 5, 1);
        // Seed is on the boundary
        let filled = flood_fill(&boundary, Some((0, 0)), 10, 10);

        // Should return empty since seed is invalid
        assert_eq!(filled.len(), 0);
    }

    #[test]
    fn test_flood_fill_seed_outside_canvas() {
        let boundary = rasterize_stroke(0, 0, 5, 5, 1);
        // Seed is outside canvas
        let filled = flood_fill(&boundary, Some((15, 15)), 10, 10);

        assert_eq!(filled.len(), 0);
    }

    #[test]
    fn test_flood_fill_empty_boundary() {
        let boundary: HashSet<(i32, i32)> = HashSet::new();
        let filled = flood_fill(&boundary, Some((0, 0)), 5, 5);

        // Should fill entire canvas (5x5 = 25 pixels)
        assert_eq!(filled.len(), 25);
    }

    #[test]
    fn test_flood_fill_zero_canvas() {
        let boundary = rasterize_stroke(0, 0, 5, 5, 1);
        let filled = flood_fill(&boundary, Some((2, 2)), 0, 0);

        assert_eq!(filled.len(), 0);
    }

    #[test]
    fn test_flood_fill_bounded_by_canvas() {
        // No boundary, but canvas limits fill
        let boundary: HashSet<(i32, i32)> = HashSet::new();
        let filled = flood_fill(&boundary, Some((0, 0)), 3, 3);

        // Should fill exactly 3x3 = 9 pixels
        assert_eq!(filled.len(), 9);
        assert!(filled.contains(&(0, 0)));
        assert!(filled.contains(&(2, 2)));
        assert!(!filled.contains(&(3, 3)));
    }

    #[test]
    fn test_flood_fill_except_basic() {
        // Create a hollow rectangle as boundary
        let boundary = rasterize_stroke(0, 0, 7, 7, 1);
        // Create a hole in the middle
        let hole = rasterize_rect(3, 3, 1, 1);
        // Fill around the hole
        let filled = flood_fill_except(&boundary, &[hole], Some((1, 1)), 10, 10);

        // Should fill interior except the hole
        assert!(filled.contains(&(1, 1)));
        assert!(filled.contains(&(2, 2)));
        assert!(!filled.contains(&(3, 3))); // Hole

        // Hole should not be filled
        assert!(!filled.contains(&(3, 3)));
    }

    #[test]
    fn test_flood_fill_except_multiple_holes() {
        let boundary = rasterize_stroke(0, 0, 10, 10, 1);
        let hole1 = rasterize_rect(2, 2, 1, 1);
        let hole2 = rasterize_rect(5, 5, 1, 1);
        let filled = flood_fill_except(&boundary, &[hole1, hole2], Some((1, 1)), 10, 10);

        // Holes should not be filled
        assert!(!filled.contains(&(2, 2)));
        assert!(!filled.contains(&(5, 5)));

        // Other interior should be filled
        assert!(filled.contains(&(1, 1)));
        assert!(filled.contains(&(4, 4)));
    }

    #[test]
    fn test_flood_fill_except_empty_holes() {
        let boundary = rasterize_stroke(0, 0, 5, 5, 1);
        let filled = flood_fill_except(&boundary, &[], Some((2, 2)), 10, 10);

        // Should be same as regular flood fill
        let regular = flood_fill(&boundary, Some((2, 2)), 10, 10);
        assert_eq!(filled.len(), regular.len());
    }

    #[test]
    fn test_flood_fill_l_shaped_region() {
        // Create an L-shaped boundary
        let mut boundary: HashSet<(i32, i32)> = HashSet::new();
        // Vertical part of L
        for y in 0..=5 {
            boundary.insert((0, y));
            boundary.insert((2, y));
        }
        // Horizontal part of L
        for x in 0..=5 {
            boundary.insert((x, 5));
        }
        // Close the L
        boundary.insert((1, 0));
        for y in 0..=2 {
            boundary.insert((5, y));
        }
        for x in 2..=5 {
            boundary.insert((x, 2));
        }

        // Fill from inside
        let filled = flood_fill(&boundary, Some((1, 1)), 10, 10);

        // Should fill the narrow corridor
        assert!(filled.contains(&(1, 1)));
    }

    #[test]
    fn test_flood_fill_disconnected_region() {
        // Create two separate rectangles
        let mut boundary: HashSet<(i32, i32)> = HashSet::new();
        // First rectangle
        for x in 0..=3 {
            boundary.insert((x, 0));
            boundary.insert((x, 3));
        }
        for y in 0..=3 {
            boundary.insert((0, y));
            boundary.insert((3, y));
        }

        // Fill only reaches the region containing the seed
        let filled = flood_fill(&boundary, Some((1, 1)), 10, 10);

        // Should only fill the interior of the first rectangle
        assert!(filled.contains(&(1, 1)));
        assert!(filled.contains(&(2, 2)));

        // Should not reach outside
        assert!(!filled.contains(&(5, 5)));
    }
}
