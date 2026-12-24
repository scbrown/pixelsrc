//! Structured sprite rendering for region-based sprites.
//!
//! This module provides rendering for structured sprites that use the regions format
//! instead of the grid format. Regions are defined using shape primitives and compound
//! operations, then rasterized and rendered in z-order.

use crate::color::parse_color;
use crate::models::{Coverage, FillRule, RegionDef, RegionFrom, RegionSeed, Role};
use crate::path::parse_subpaths;
use crate::renderer::Warning;
use crate::shapes::{
    dilate, flood_fill, intersect, rasterize_ellipse, rasterize_line, rasterize_points,
    rasterize_polygon, rasterize_polygon_centers, rasterize_rounded_rect, rasterize_rounded_stroke,
    subtract, union,
};
use image::{Rgba, RgbaImage};
use std::collections::{HashMap, HashSet};

/// Magenta color used for unknown tokens and invalid colors
const MAGENTA: Rgba<u8> = Rgba([255, 0, 255, 255]);

/// Transparent color used for padding
const TRANSPARENT: Rgba<u8> = Rgba([0, 0, 0, 0]);

/// Default z-order values for semantic roles.
///
/// When a region has a role but no explicit z-value, these defaults are used.
/// Higher values render on top of lower values.
///
/// Priority (highest to lowest):
/// - anchor (100): Critical details like eyes that must be visible
/// - boundary (80): Outlines and edges
/// - shadow/highlight (60): Depth indicators
/// - fill (40): Interior mass
/// - no role (0): Default for untagged regions
fn default_z_for_role(role: Option<&Role>) -> i32 {
    match role {
        Some(Role::Anchor) => 100,
        Some(Role::Boundary) => 80,
        Some(Role::Shadow) | Some(Role::Highlight) => 60,
        Some(Role::Fill) => 40,
        None => 0,
    }
}

/// Rasterize a RegionDef into a set of pixel coordinates.
///
/// This function recursively evaluates all shape primitives and compound operations
/// to produce a final set of pixels.
///
/// # Arguments
///
/// * `region` - The region definition to rasterize
/// * `all_regions` - Map of all regions (for reference in fill operations)
/// * `canvas_width` - Width of the canvas
/// * `canvas_height` - Height of the canvas
/// * `warnings` - Vector to collect warnings during rasterization
///
/// # Returns
///
/// A HashSet of (x, y) coordinates representing the pixels in this region.
pub fn rasterize_region(
    region: &RegionDef,
    all_regions: &HashMap<String, HashSet<(i32, i32)>>,
    canvas_width: i32,
    canvas_height: i32,
    warnings: &mut Vec<Warning>,
) -> HashSet<(i32, i32)> {
    let mut pixels = HashSet::new();

    if let Some(error) = region.annular_error() {
        warnings.push(Warning::new(error));
        return pixels;
    }

    // Derived regions share the same sampling path as auto-shadow.
    if let Some(crate::models::RegionFrom::Region(name)) = &region.from {
        if let Some(source) = all_regions.get(name) {
            match crate::region_transform::parse_derived_transform(
                region.transform.as_deref().unwrap_or(""),
            ) {
                Ok(matrix) => {
                    pixels = crate::region_transform::resample_region(
                        source,
                        matrix,
                        region.origin.unwrap_or([0.0, 0.0]),
                        canvas_width,
                        canvas_height,
                    )
                }
                Err(e) => warnings.push(Warning::new(e)),
            }
        } else {
            warnings.push(Warning::new(format!("Unknown region '{}' in from reference", name)));
        }
    } else if let Some(points_data) = &region.points {
        let points: Vec<(i32, i32)> =
            points_data.iter().map(|[x, y]| (*x as i32, *y as i32)).collect();
        pixels = rasterize_points(&points);
    } else if let Some(line_data) = &region.line {
        if line_data.len() >= 2 {
            for i in 0..line_data.len() - 1 {
                let p0 = (line_data[i][0] as i32, line_data[i][1] as i32);
                let p1 = (line_data[i + 1][0] as i32, line_data[i + 1][1] as i32);
                let line_pixels = rasterize_line(p0, p1);
                for pixel in line_pixels {
                    pixels.insert(pixel);
                }
            }
        }
        // Stamp a square brush along the Bresenham centreline, including joins
        // and end caps. Even widths put their extra pixel on the negative side.
        // Keep width one byte-for-byte compatible with the original rasterizer.
        let thickness = region.thickness.unwrap_or(1);
        if thickness == 0 {
            pixels.clear();
        } else if thickness > 1 {
            let start = -(i64::from(thickness) / 2);
            let end = start + i64::from(thickness);
            let mut thickened = HashSet::new();
            for (x, y) in pixels {
                for dx in start..end {
                    for dy in start..end {
                        if let (Ok(x), Ok(y)) =
                            (i32::try_from(i64::from(x) + dx), i32::try_from(i64::from(y) + dy))
                        {
                            thickened.insert((x, y));
                        }
                    }
                }
            }
            pixels = thickened;
        }
    } else if let Some(points) = &region.polyline {
        let subpath = crate::path::Subpath {
            vertices: points.iter().map(|[x, y]| [*x as f32, *y as f32]).collect(),
            closed: false,
        };
        pixels = crate::path::rasterize_subpaths(
            &[subpath],
            false,
            region.thickness.unwrap_or(1),
            canvas_width,
            canvas_height,
        );
    } else if let Some([x, y, w, h]) = region.rect {
        let round = region.round.unwrap_or(0);
        pixels = rasterize_rounded_rect(x as i32, y as i32, w as i32, h as i32, round);
    } else if let Some([x, y, w, h]) = region.stroke {
        let thickness = region.thickness.unwrap_or(1) as i32;
        let round = region.round.unwrap_or(0);
        pixels = rasterize_rounded_stroke(x as i32, y as i32, w as i32, h as i32, thickness, round);
    } else if let Some([cx, cy, rx, ry]) = region.ellipse {
        pixels = rasterize_ellipse(cx as i32, cy as i32, rx as i32, ry as i32);
    } else if let Some([cx, cy, r]) = region.circle {
        pixels = rasterize_ellipse(cx as i32, cy as i32, r as i32, r as i32);
    } else if let Some([cx, cy, outer, inner]) = region.ring {
        pixels = crate::shapes::rasterize_ring(cx, cy, outer, inner);
    } else if let Some([cx, cy, outer, inner, start, end]) = region.arc {
        pixels = crate::shapes::rasterize_arc(
            cx as i32,
            cy as i32,
            outer as i32,
            inner as i32,
            start,
            end,
        );
    } else if let Some(polygon_data) = &region.polygon {
        let vertices: Vec<(i32, i32)> =
            polygon_data.iter().map(|[x, y]| (*x as i32, *y as i32)).collect();
        pixels = match region.coverage.unwrap_or_default() {
            Coverage::Corners => rasterize_polygon(&vertices),
            Coverage::Center => rasterize_polygon_centers(&vertices),
        };
    } else if let Some(path_str) = &region.path {
        match parse_subpaths(path_str) {
            Ok(subpaths) => {
                // Preserve the integer scanline edge coverage of legacy paths.
                // Multiple contours need winding rules; curves and arcs need
                // the flattened-path filler even when they reduce to lines.
                let straight =
                    !path_str.contains(['C', 'c', 'S', 's', 'Q', 'q', 'T', 't', 'A', 'a']);
                if straight && subpaths.len() == 1 && subpaths[0].closed {
                    let vertices = subpaths[0]
                        .vertices
                        .iter()
                        .map(|[x, y]| (*x as i32, *y as i32))
                        .collect::<Vec<_>>();
                    pixels = rasterize_polygon(&vertices);
                } else {
                    pixels = crate::path::rasterize_subpaths(
                        &subpaths,
                        region.fill_rule == crate::models::FillRule::Evenodd,
                        region.thickness.unwrap_or(1),
                        canvas_width,
                        canvas_height,
                    );
                }
            }
            Err(e) => warnings.push(Warning::new(format!("Invalid path: {}", e))),
        }
    } else if let Some(fill_ref) = &region.fill {
        // Parse fill reference: "inside(token_name)"
        if let Some(token_name) = parse_fill_reference(fill_ref) {
            if let Some(boundary) = all_regions.get(token_name) {
                let seed = match region.seed {
                    Some(RegionSeed::Fill([x, y])) => Some((x, y)),
                    _ => None,
                };
                pixels = flood_fill(boundary, seed, canvas_width, canvas_height);
                // An inside fill must never select the component connected to
                // the canvas edge. This also diagnoses invalid explicit seeds.
                if pixels.is_empty()
                    || pixels.iter().any(|&(x, y)| {
                        x == 0 || y == 0 || x == canvas_width - 1 || y == canvas_height - 1
                    })
                {
                    pixels.clear();
                    warnings.push(Warning::new(format!(
                        "No enclosed interior for fill '{}' (seed must be inside the boundary)",
                        token_name
                    )));
                }
            } else {
                warnings.push(Warning::new(format!(
                    "Unknown token '{}' in fill reference",
                    token_name
                )));
            }
        } else {
            warnings.push(Warning::new(format!("Invalid fill reference: {}", fill_ref)));
        }
    } else if let Some(source_name) = &region.inset {
        let from = region.from.as_ref().map_or(0, crate::models::RegionFrom::depth);
        let connectivity = region.connectivity.unwrap_or(8);
        if !matches!(connectivity, 4 | 8) || region.to.is_some_and(|to| to < from) {
            warnings
                .push(Warning::new("Invalid inset: require connectivity 4 or 8 and to >= from"));
        } else if let Some(source) = all_regions.get(source_name) {
            pixels = crate::shapes::inset_band(source, from, region.to, connectivity == 8);
        } else {
            warnings
                .push(Warning::new(format!("Unknown token '{}' in inset reference", source_name)));
        }
    } else if let Some(source_name) = &region.auto_shadow {
        // Generate shadow by offsetting source region's pixels
        if let Some(source_pixels) = all_regions.get(source_name) {
            let offset = region.offset.unwrap_or([1, 1]);
            pixels = crate::region_transform::translate_region(source_pixels, offset[0], offset[1]);
        } else {
            warnings.push(Warning::new(format!(
                "Unknown token '{}' in auto-shadow reference",
                source_name
            )));
        }
    } else if let Some(source_name) = &region.auto_outline {
        // Generate a silhouette outline: dilate the source region outward and
        // subtract the source, leaving a band `thickness` pixels wide that
        // surrounds it. 8-connected by default, so convex corners are filled;
        // `connectivity: 4` leaves them open.
        if let Some(source_pixels) = all_regions.get(source_name) {
            let thickness = region.thickness.unwrap_or(1) as i32;
            let grown = dilate(source_pixels, thickness, region.connectivity != Some(4));
            pixels = subtract(&grown, std::slice::from_ref(source_pixels));
        } else {
            warnings.push(Warning::new(format!(
                "Unknown token '{}' in auto-outline reference",
                source_name
            )));
        }
    }
    // Handle compound operations
    else if let Some(union_regions) = &region.union {
        let mut sub_regions = Vec::new();
        for sub_region in union_regions {
            let sub_pixels =
                rasterize_region(sub_region, all_regions, canvas_width, canvas_height, warnings);
            sub_regions.push(sub_pixels);
        }
        pixels = union(&sub_regions);
    } else if let Some(base_region) = &region.base {
        // Base operation, in order: base, then intersect, then subtract.
        let mut base_pixels =
            rasterize_region(base_region, all_regions, canvas_width, canvas_height, warnings);

        if let Some(intersect_regions) = &region.intersect {
            let mut intersect_sets = vec![base_pixels];
            for sub_region in intersect_regions {
                intersect_sets.push(rasterize_region(
                    sub_region,
                    all_regions,
                    canvas_width,
                    canvas_height,
                    warnings,
                ));
            }
            base_pixels = intersect(&intersect_sets);
        }

        if let Some(subtract_regions) = &region.subtract {
            let mut subtract_sets = Vec::new();
            for sub_region in subtract_regions {
                let sub_pixels = rasterize_region(
                    sub_region,
                    all_regions,
                    canvas_width,
                    canvas_height,
                    warnings,
                );
                subtract_sets.push(sub_pixels);
            }
            pixels = subtract(&base_pixels, &subtract_sets);
        } else {
            pixels = base_pixels;
        }
    } else if let Some(intersect_regions) = &region.intersect {
        let mut sub_regions = Vec::new();
        for sub_region in intersect_regions {
            let sub_pixels =
                rasterize_region(sub_region, all_regions, canvas_width, canvas_height, warnings);
            sub_regions.push(sub_pixels);
        }
        pixels = intersect(&sub_regions);
    }

    // Apply the `transform` string to the resolved shape, before tiling.
    if let Some(transform) = &region.transform {
        if !matches!(region.from, Some(crate::models::RegionFrom::Region(_))) {
            match crate::region_transform::parse_region_transform(transform) {
                Ok(ops) => pixels = crate::region_transform::apply_region_transform(pixels, &ops),
                Err(e) => warnings.push(Warning::new(format!(
                    "Invalid region transform '{}': {} (transform not applied)",
                    transform, e
                ))),
            }
        }
    }

    // Tile and jitter the resolved shape before the named-region modifiers.
    pixels = apply_repeat_and_jitter(region, pixels, canvas_width, canvas_height, warnings);
    pixels = apply_range_limits(region, pixels, canvas_width, canvas_height);
    for field in ignored_modifiers(region) {
        warnings.push(Warning::new(format!(
            "Region field '{}' is not supported and was ignored",
            field
        )));
    }
    for field in region.unknown_fields.keys() {
        warnings.push(Warning::new(format!("Unknown region field '{}' was ignored", field)));
    }

    // Handle 'except' modifier (subtract named regions)
    if let Some(except_tokens) = &region.except {
        let mut except_sets = Vec::new();
        for token_name in except_tokens {
            if let Some(except_pixels) = all_regions.get(token_name) {
                except_sets.push(except_pixels.clone());
            } else {
                warnings
                    .push(Warning::new(format!("Unknown token '{}' in except clause", token_name)));
            }
        }
        if !except_sets.is_empty() {
            pixels = subtract(&pixels, &except_sets);
        }
    }

    // Handle symmetric modifier
    if let Some(symmetric) = &region.symmetric {
        pixels = apply_symmetric(&pixels, symmetric, canvas_width, canvas_height, warnings);
    }

    // Apply translation last, so it shifts the fully-resolved shape.
    if let Some([dx, dy]) = region.translate {
        if dx != 0 || dy != 0 {
            pixels = pixels.into_iter().map(|(x, y)| (x + dx, y + dy)).collect();
        }
    }

    pixels
}

/// Region fields that parse but have no effect on the rasterized pixels.
///
/// Reported by the renderer and the validator, so a modifier is never dropped
/// silently. Names no region supports are in `RegionDef::unknown_fields`.
/// `within` and `adjacent-to` are constraints checked by the validator, not
/// shape modifiers, so on a named region they are not listed here.
pub fn ignored_modifiers(region: &RegionDef) -> Vec<String> {
    let shapes = shape_fields(region);
    let shape = shapes.first().copied().unwrap_or("");
    let mut fields: Vec<String> = Vec::new();
    let mut ignored = |is_ignored: bool, field: &str| {
        if is_ignored {
            fields.push(field.to_string());
        }
    };

    ignored(region.repeat.is_none() && region.spacing.is_some(), "spacing");
    ignored(region.repeat.is_none() && region.offset_alternate.is_some(), "offset-alternate");

    // Modifiers that only some shapes read.
    let strokes = match shape {
        "line" | "polyline" | "stroke" | "auto-outline" => true,
        // Only the open subpaths of a path are stroked.
        "path" => region
            .path
            .as_deref()
            .and_then(|path| parse_subpaths(path).ok())
            .is_none_or(|subpaths| subpaths.iter().any(|subpath| !subpath.closed)),
        _ => false,
    };
    ignored(region.thickness.is_some() && !strokes, "thickness");
    ignored(region.round.is_some() && !matches!(shape, "rect" | "stroke"), "round");
    ignored(region.fill_rule != FillRule::Nonzero && shape != "path", "fill-rule");
    ignored(region.coverage.is_some() && shape != "polygon", "coverage");
    ignored(region.offset.is_some() && shape != "auto-shadow", "offset");
    ignored(region.origin.is_some() && shape != "from", "origin");
    ignored(
        matches!(region.from, Some(RegionFrom::Depth(_))) && shape != "inset",
        "numeric from without inset",
    );
    ignored(region.to.is_some() && shape != "inset", "to");
    match region.connectivity {
        Some(_) if !matches!(shape, "inset" | "auto-outline") => ignored(true, "connectivity"),
        // An inset with a bad connectivity is an error of its own.
        Some(value) if shape == "auto-outline" && !matches!(value, 4 | 8) => {
            ignored(true, "connectivity other than 4 or 8");
        }
        _ => {}
    }
    match region.seed {
        Some(RegionSeed::Random(_)) => {
            ignored(region.jitter.is_none(), "numeric seed without jitter");
        }
        Some(RegionSeed::Fill(_)) => ignored(shape != "fill", "[x, y] seed without fill"),
        None => {}
    }
    if let Some(jitter) = &region.jitter {
        for field in jitter.unknown_fields.keys() {
            ignored(true, &format!("jitter.{field}"));
        }
        ignored(jitter.x.is_none() && jitter.y.is_none(), "jitter without x or y");
    }
    ignored(
        region.symmetric.as_deref().is_some_and(|axis| !matches!(axis, "x" | "y" | "xy" | "yx")),
        "symmetric other than x, y or xy",
    );

    // Antialiasing overrides are only read from the project configuration.
    ignored(region.antialias.is_some(), "antialias");

    // A nested region only contributes pixels to the named region around it.
    let nested: Vec<&RegionDef> = nested_regions(region).collect();
    for (is_set, field) in [
        (nested.iter().any(|sub| sub.token.is_some()), "token"),
        (nested.iter().any(|sub| sub.z.is_some()), "z"),
        (nested.iter().any(|sub| sub.role.is_some()), "role"),
        (nested.iter().any(|sub| sub.within.is_some()), "within"),
        (nested.iter().any(|sub| sub.adjacent_to.is_some()), "adjacent-to"),
    ] {
        ignored(is_set, &format!("{field} on a nested region"));
    }

    // `rasterize_region` draws the first shape and never reaches the others.
    for other in shapes.iter().skip(1) {
        ignored(true, &format!("{other} alongside {shape}"));
    }
    for field in ignored_operations(region, !shapes.is_empty()) {
        ignored(true, field);
    }
    fields
}

/// Shape fields set on `region`, in the order `rasterize_region` looks at them.
fn shape_fields(region: &RegionDef) -> Vec<&'static str> {
    [
        (matches!(region.from, Some(RegionFrom::Region(_))), "from"),
        (region.points.is_some(), "points"),
        (region.line.is_some(), "line"),
        (region.polyline.is_some(), "polyline"),
        (region.rect.is_some(), "rect"),
        (region.stroke.is_some(), "stroke"),
        (region.ellipse.is_some(), "ellipse"),
        (region.circle.is_some(), "circle"),
        (region.ring.is_some(), "ring"),
        (region.arc.is_some(), "arc"),
        (region.polygon.is_some(), "polygon"),
        (region.path.is_some(), "path"),
        (region.fill.is_some(), "fill"),
        (region.inset.is_some(), "inset"),
        (region.auto_shadow.is_some(), "auto-shadow"),
        (region.auto_outline.is_some(), "auto-outline"),
    ]
    .into_iter()
    .filter_map(|(is_set, field)| is_set.then_some(field))
    .collect()
}

/// Compound operations `rasterize_region` never reaches for this region.
///
/// A shape field wins over every compound operation, `union` wins over
/// `base`/`intersect`/`subtract`, and `subtract` only applies to a `base`.
fn ignored_operations(region: &RegionDef, has_shape: bool) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if has_shape {
        if region.union.is_some() {
            fields.push("union alongside a shape");
        }
        if region.base.is_some() {
            fields.push("base alongside a shape");
        }
        if region.intersect.is_some() {
            fields.push("intersect alongside a shape");
        }
        if region.subtract.is_some() {
            fields.push("subtract alongside a shape");
        }
    } else if region.union.is_some() {
        if region.base.is_some() {
            fields.push("base alongside union");
        }
        if region.intersect.is_some() {
            fields.push("intersect alongside union");
        }
        if region.subtract.is_some() {
            fields.push("subtract alongside union");
        }
    } else if region.base.is_none() && region.subtract.is_some() {
        fields.push("subtract without base");
    }
    fields
}

/// Regions that cannot be drawn as written, as `(token, message)` pairs sorted
/// by token: see [`transform_string_errors`] and [`from_errors`].
pub fn region_transform_errors(
    regions: &indexmap::IndexMap<String, RegionDef>,
) -> Vec<(String, String)> {
    let mut errors = transform_string_errors(regions);
    errors.extend(from_errors(regions));
    errors.sort();
    errors
}

/// Invalid region `transform` strings in `regions`, including on nested
/// `union`/`base`/`subtract`/`intersect` regions. A rotation that is not a
/// multiple of 90deg, a non-integer scale or offset, or an unknown operation is
/// an error at validate and render.
pub(crate) fn transform_string_errors(
    regions: &indexmap::IndexMap<String, RegionDef>,
) -> Vec<(String, String)> {
    let mut errors = Vec::new();
    for (token, region) in regions {
        let mut stack = vec![region];
        while let Some(region) = stack.pop() {
            if let Some(transform) = &region.transform {
                let check = if matches!(region.from, Some(RegionFrom::Region(_))) {
                    crate::region_transform::parse_derived_transform(transform).map(|_| ())
                } else {
                    crate::region_transform::parse_region_transform(transform).map(|_| ())
                };
                if let Err(e) = check {
                    errors.push((token.clone(), format!("transform '{}': {}", transform, e)));
                }
            }
            stack.extend(nested_regions(region));
        }
    }
    errors
}

/// Names in `from` that no region has, and circles that consist of `from` only.
/// `regions` must be complete, so an extending sprite is checked once merged.
pub(crate) fn from_errors(
    regions: &indexmap::IndexMap<String, RegionDef>,
) -> Vec<(String, String)> {
    let mut errors = Vec::new();
    for (token, region) in regions {
        let mut sources = Vec::new();
        from_references(region, &mut sources);
        for source in sources.into_iter().filter(|source| !regions.contains_key(*source)) {
            errors.push((token.clone(), format!("from '{}': no region has this name", source)));
        }
    }
    for cycle in from_cycles(regions) {
        errors.push((cycle[0].clone(), format!("from: {}", cycle_message(&cycle))));
    }
    errors
}

/// Regions nested directly inside a compound region.
fn nested_regions(region: &RegionDef) -> impl Iterator<Item = &RegionDef> {
    region
        .base
        .as_deref()
        .into_iter()
        .chain([&region.union, &region.subtract, &region.intersect].into_iter().flatten().flatten())
}

/// Inclusive `[lo, hi]` bound from a `[min, max]` range limit, clamped to `0..size`.
///
/// `None` when the clamped range is empty, so every pixel is dropped.
fn range_bounds(range: [u32; 2], size: i32) -> Option<(i64, i64)> {
    let lo = i64::from(range[0].min(range[1]));
    let hi = i64::from(range[0].max(range[1])).min(i64::from(size) - 1);
    (lo <= hi).then_some((lo, hi))
}

/// Apply the `x` / `y` range limits: keep only pixels whose column (row) lies
/// in the inclusive `[min, max]` bound. Bounds past the canvas edge clamp to it.
/// Runs after `repeat`/`jitter` and before `except`, `symmetric` and `translate`.
fn apply_range_limits(
    region: &RegionDef,
    pixels: HashSet<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
) -> HashSet<(i32, i32)> {
    if region.x.is_none() && region.y.is_none() {
        return pixels;
    }
    let x = region.x.map(|range| range_bounds(range, canvas_width));
    let y = region.y.map(|range| range_bounds(range, canvas_height));
    let within = |bound: Option<Option<(i64, i64)>>, v: i32| match bound {
        None => true,
        Some(None) => false,
        Some(Some((lo, hi))) => (lo..=hi).contains(&i64::from(v)),
    };
    pixels.into_iter().filter(|&(px, py)| within(x, px) && within(y, py)).collect()
}

/// Deterministic 64-bit mix (SplitMix64), so a `seed` always jitters the same way.
fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A value in `[min, max]` (inclusive) for element `index` on `axis`.
fn jitter_offset(range: Option<[i32; 2]>, seed: u64, index: u64, axis: u64) -> i32 {
    let Some([a, b]) = range else { return 0 };
    let (lo, hi) = (i64::from(a.min(b)), i64::from(a.max(b)));
    let span = (hi - lo + 1) as u64;
    let roll = mix64(seed ^ mix64(index.wrapping_mul(2).wrapping_add(axis)));
    (lo + (roll % span) as i64) as i32
}

/// Apply `repeat`/`spacing`/`offset-alternate` tiling, then `jitter`.
///
/// `repeat: [columns, rows]` copies the shape on a grid whose step is the
/// shape's bounding box plus `spacing` (default `[0, 0]`). With
/// `offset-alternate`, odd rows shift right by half a step, as in brickwork.
/// Tiles wholly outside the canvas are skipped, so a large count is cheap.
///
/// `jitter: {x: [min, max], y: [min, max]}` moves each element by a
/// deterministic offset drawn from `seed` (default 0). An element is one tile
/// when `repeat` is set, otherwise one point of a `points` region, otherwise
/// the whole shape.
fn apply_repeat_and_jitter(
    region: &RegionDef,
    pixels: HashSet<(i32, i32)>,
    canvas_width: i32,
    canvas_height: i32,
    warnings: &mut Vec<Warning>,
) -> HashSet<(i32, i32)> {
    if region.repeat.is_none() && region.jitter.is_none() {
        return pixels;
    }
    if pixels.is_empty() {
        return pixels;
    }

    // Split into the elements that tile or jitter independently.
    let mut elements: Vec<HashSet<(i32, i32)>> = Vec::new();
    if let Some([columns, rows]) = region.repeat {
        if columns == 0 || rows == 0 {
            warnings.push(Warning::new("repeat count of 0 produces no pixels".to_string()));
            return HashSet::new();
        }
        let min_x = pixels.iter().map(|p| p.0).min().unwrap_or(0);
        let max_x = pixels.iter().map(|p| p.0).max().unwrap_or(0);
        let min_y = pixels.iter().map(|p| p.1).min().unwrap_or(0);
        let max_y = pixels.iter().map(|p| p.1).max().unwrap_or(0);
        let [space_x, space_y] = region.spacing.unwrap_or([0, 0]);
        let step_x = i64::from(max_x - min_x + 1) + i64::from(space_x);
        let step_y = i64::from(max_y - min_y + 1) + i64::from(space_y);
        let shift = if region.offset_alternate.unwrap_or(false) { step_x / 2 } else { 0 };
        // Only tiles that can reach the canvas are generated.
        let reach_x = (i64::from(canvas_width) - i64::from(min_x)).max(0) / step_x + 2;
        let reach_y = (i64::from(canvas_height) - i64::from(min_y)).max(0) / step_y + 2;
        for row in 0..i64::from(rows).min(reach_y) {
            let offset_x = if row % 2 == 1 { shift } else { 0 };
            for column in 0..i64::from(columns).min(reach_x) {
                let dx = column * step_x + offset_x;
                let dy = row * step_y;
                let tile: HashSet<(i32, i32)> = pixels
                    .iter()
                    .filter_map(|&(x, y)| {
                        Some((
                            i32::try_from(i64::from(x) + dx).ok()?,
                            i32::try_from(i64::from(y) + dy).ok()?,
                        ))
                    })
                    .collect();
                elements.push(tile);
            }
        }
    } else if region.points.is_some() {
        let mut points: Vec<(i32, i32)> = pixels.into_iter().collect();
        points.sort_unstable();
        elements.extend(points.into_iter().map(|p| HashSet::from([p])));
    } else {
        elements.push(pixels);
    }

    let Some(jitter) = &region.jitter else {
        return elements.into_iter().flatten().collect();
    };
    let seed = match region.seed {
        Some(RegionSeed::Random(seed)) => u64::from(seed),
        _ => 0,
    };
    let mut out = HashSet::new();
    for (index, element) in elements.into_iter().enumerate() {
        let dx = jitter_offset(jitter.x, seed, index as u64, 0);
        let dy = jitter_offset(jitter.y, seed, index as u64, 1);
        out.extend(element.into_iter().map(|(x, y)| (x + dx, y + dy)));
    }
    out
}

/// Collect the names of the other regions that `region` reads while rasterizing:
/// `from`, `fill`, `except`, `inset`, `auto-outline` and `auto-shadow` targets,
/// including those nested inside `union`, `base`, `subtract` and `intersect`.
pub(crate) fn region_references<'a>(region: &'a RegionDef, refs: &mut Vec<&'a str>) {
    if let Some(target) = region.fill.as_deref().and_then(parse_fill_reference) {
        refs.push(target);
    }
    if let Some(RegionFrom::Region(target)) = &region.from {
        refs.push(target);
    }
    if let Some(target) = &region.inset {
        refs.push(target);
    }
    if let Some(target) = &region.auto_outline {
        refs.push(target);
    }
    if let Some(target) = &region.auto_shadow {
        refs.push(target);
    }
    if let Some(tokens) = &region.except {
        refs.extend(tokens.iter().map(String::as_str));
    }
    for sub in nested_regions(region) {
        region_references(sub, refs);
    }
}

/// The part of [`region_references`] that comes from `from: "name"`.
fn from_references<'a>(region: &'a RegionDef, refs: &mut Vec<&'a str>) {
    if let Some(RegionFrom::Region(target)) = &region.from {
        refs.push(target);
    }
    for sub in nested_regions(region) {
        from_references(sub, refs);
    }
}

/// Regions that refer to each other in a circle, so that no order resolves them.
///
/// Each circle is a list of names in the direction of the references, starting
/// with the one written first. A region is listed in one circle at most.
pub fn region_cycles(regions: &indexmap::IndexMap<String, RegionDef>) -> Vec<Vec<String>> {
    find_cycles(regions, region_references)
}

/// Circles that consist of `from: "name"` references only.
pub(crate) fn from_cycles(regions: &indexmap::IndexMap<String, RegionDef>) -> Vec<Vec<String>> {
    find_cycles(regions, from_references)
}

/// Describe a circle of [`region_cycles`] with the names in it.
pub(crate) fn cycle_message(cycle: &[String]) -> String {
    let names: Vec<&str> = cycle.iter().chain(cycle.first()).map(String::as_str).collect();
    format!("regions refer to each other in a circle: {}", names.join(" -> "))
}

fn find_cycles<'a>(
    regions: &'a indexmap::IndexMap<String, RegionDef>,
    references: fn(&'a RegionDef, &mut Vec<&'a str>),
) -> Vec<Vec<String>> {
    // Regions that are not known to be resolvable yet, with what they read.
    let mut open: indexmap::IndexMap<&str, Vec<&str>> = regions
        .iter()
        .map(|(name, region)| {
            let mut refs = Vec::new();
            references(region, &mut refs);
            (name.as_str(), refs)
        })
        .collect();
    let mut cycles = Vec::new();
    loop {
        // Drop every region whose references can be resolved, until none is left.
        loop {
            let waiting: HashSet<&str> = open
                .iter()
                .filter(|(_, refs)| refs.iter().any(|name| open.contains_key(name)))
                .map(|(name, _)| *name)
                .collect();
            if waiting.len() == open.len() {
                break;
            }
            open.retain(|name, _| waiting.contains(name));
        }
        // Each of the others waits for another one, so following the references
        // comes back to a region on the path.
        let Some(start) = open.keys().next().copied() else { break };
        let mut path = vec![start];
        let mut cycle = loop {
            let last = path[path.len() - 1];
            let Some(next) = open[last].iter().copied().find(|name| open.contains_key(name)) else {
                break Vec::new();
            };
            match path.iter().position(|name| *name == next) {
                Some(position) => break path.split_off(position),
                None => path.push(next),
            }
        };
        if cycle.is_empty() {
            break;
        }
        let first = (0..cycle.len()).min_by_key(|&position| open.get_index_of(cycle[position]));
        cycle.rotate_left(first.unwrap_or(0));
        open.retain(|name, _| !cycle.contains(name));
        cycles.push(cycle);
    }
    cycles.sort_by_key(|cycle| regions.get_index_of(cycle[0]));
    cycles.into_iter().map(|cycle| cycle.into_iter().map(str::to_string).collect()).collect()
}

/// Rasterize every region of a sprite, each one after the regions it refers to.
///
/// A region that reads another (`from`, `fill: "inside(x)"`, `except`, `inset`,
/// `auto-outline`, `auto-shadow`) only sees it once it has been rasterized, so
/// regions are resolved in the order that follows from the names, and in the
/// written order wherever nothing depends on it. A circle is reported with the
/// names in it. Its regions are resolved as well, starting with the first by
/// name, and a reference to one that is not resolved yet is ignored with a warning.
///
/// This order does not decide what is painted on top: see [`render_structured`].
pub fn rasterize_regions(
    regions: &indexmap::IndexMap<String, RegionDef>,
    canvas_width: i32,
    canvas_height: i32,
    warnings: &mut Vec<Warning>,
) -> HashMap<String, HashSet<(i32, i32)>> {
    for cycle in region_cycles(regions) {
        let message = cycle_message(&cycle);
        warnings.push(Warning::new(format!("Region '{}': {}", cycle[0], message)));
    }
    let mut remaining: Vec<&String> = regions.keys().collect();
    let mut rasterized: HashMap<String, HashSet<(i32, i32)>> = HashMap::new();

    while !remaining.is_empty() {
        let ready = remaining.iter().position(|token| {
            let mut refs = Vec::new();
            region_references(&regions[*token], &mut refs);
            refs.iter().all(|r| {
                *r == token.as_str() || !regions.contains_key(*r) || rasterized.contains_key(*r)
            })
        });
        // A circle: nothing is ready, so take the first name anyway.
        let next = ready.unwrap_or_else(|| {
            (0..remaining.len()).min_by_key(|&index| remaining[index]).unwrap_or(0)
        });
        let token = remaining.remove(next);
        let pixels =
            rasterize_region(&regions[token], &rasterized, canvas_width, canvas_height, warnings);
        rasterized.insert(token.clone(), pixels);
    }
    rasterized
}

/// Parse a fill reference like "inside(token_name)" to extract the token name.
fn parse_fill_reference(fill_ref: &str) -> Option<&str> {
    let trimmed = fill_ref.trim();
    if trimmed.starts_with("inside(") && trimmed.ends_with(')') {
        Some(&trimmed[7..trimmed.len() - 1])
    } else {
        None
    }
}

/// Apply symmetric mirroring to a set of pixels.
fn apply_symmetric(
    pixels: &HashSet<(i32, i32)>,
    symmetric: &str,
    canvas_width: i32,
    canvas_height: i32,
    _warnings: &mut Vec<Warning>,
) -> HashSet<(i32, i32)> {
    let mut result = pixels.clone();

    match symmetric {
        "x" => {
            // Mirror across vertical center line
            let center_x = canvas_width / 2;
            for (x, y) in pixels {
                let mirrored_x = 2 * center_x - x - 1;
                if mirrored_x >= 0 && mirrored_x < canvas_width {
                    result.insert((mirrored_x, *y));
                }
            }
        }
        "y" => {
            // Mirror across horizontal center line
            let center_y = canvas_height / 2;
            for (x, y) in pixels {
                let mirrored_y = 2 * center_y - y - 1;
                if mirrored_y >= 0 && mirrored_y < canvas_height {
                    result.insert((*x, mirrored_y));
                }
            }
        }
        "xy" | "yx" => {
            // Mirror across both axes
            let center_x = canvas_width / 2;
            let center_y = canvas_height / 2;
            for (x, y) in pixels {
                let mirrored_x = 2 * center_x - x - 1;
                let mirrored_y = 2 * center_y - y - 1;

                // Add x-mirrored
                if mirrored_x >= 0 && mirrored_x < canvas_width {
                    result.insert((mirrored_x, *y));
                }
                // Add y-mirrored
                if mirrored_y >= 0 && mirrored_y < canvas_height {
                    result.insert((*x, mirrored_y));
                }
                // Add both-mirrored
                if mirrored_x >= 0
                    && mirrored_x < canvas_width
                    && mirrored_y >= 0
                    && mirrored_y < canvas_height
                {
                    result.insert((mirrored_x, mirrored_y));
                }
            }
        }
        _ => {
            // Could be a specific coordinate, but we'll skip that for now
        }
    }

    result
}

/// Render a structured sprite (regions format) to an RGBA image buffer.
///
/// # Arguments
///
/// * `name` - Sprite name (for error messages)
/// * `size` - Sprite size [width, height]
/// * `regions` - Map of region names to region definitions
/// * `palette` - Map of token names to hex color strings
///
/// # Returns
///
/// The rendered image and any warnings generated.
pub fn render_structured(
    name: &str,
    size: Option<[u32; 2]>,
    regions: &indexmap::IndexMap<String, RegionDef>,
    palette: &HashMap<String, String>,
) -> (RgbaImage, Vec<Warning>) {
    let mut warnings = Vec::new();

    // Determine canvas size
    let (width, height) = if let Some([w, h]) = size {
        (w as i32, h as i32)
    } else {
        warnings.push(Warning::new(format!("Structured sprite '{}' requires explicit size", name)));
        return (RgbaImage::from_pixel(1, 1, TRANSPARENT), warnings);
    };

    if width <= 0 || height <= 0 {
        warnings.push(Warning::new(format!(
            "Invalid size for sprite '{}': {}x{}",
            name, width, height
        )));
        return (RgbaImage::from_pixel(1, 1, TRANSPARENT), warnings);
    }

    // Build color lookup with parsed RGBA values
    let mut color_cache: HashMap<String, Rgba<u8>> = HashMap::new();
    for (token, hex_color) in palette {
        match parse_color(hex_color) {
            Ok(rgba) => {
                color_cache.insert(token.clone(), rgba);
            }
            Err(e) => {
                warnings.push(Warning::new(format!(
                    "Invalid color '{}' for token {}: {}, using magenta",
                    hex_color, token, e
                )));
                color_cache.insert(token.clone(), MAGENTA);
            }
        }
    }

    // Rasterize all regions first, each after the regions it refers to
    let rasterized_regions = rasterize_regions(regions, width, height, &mut warnings);

    // Create image
    let mut image = RgbaImage::new(width as u32, height as u32);

    // Collect regions with their z-order for sorting
    // Uses explicit z if provided, otherwise infers from semantic role
    let mut region_order: Vec<(String, i32)> = regions
        .iter()
        .map(|(token, region)| {
            let z = region.z.unwrap_or_else(|| default_z_for_role(region.role.as_ref()));
            (token.clone(), z)
        })
        .collect();

    // Sort by z-order (lowest to highest)
    region_order.sort_by_key(|(_, z)| *z);

    // Render regions in z-order
    for (region, _z) in region_order {
        if let Some(pixels) = rasterized_regions.get(&region) {
            let token = regions[&region].color_token(&region);
            let color = if let Some(&rgba) = color_cache.get(token) {
                rgba
            } else {
                warnings
                    .push(Warning::new(format!("Unknown token {} in sprite '{}'", token, name)));
                color_cache.insert(token.to_string(), MAGENTA);
                MAGENTA
            };

            // Render all pixels for this region
            for (x, y) in pixels {
                if *x >= 0 && *x < width && *y >= 0 && *y < height {
                    image.put_pixel(*x as u32, *y as u32, color);
                }
            }
        }
    }

    (image, warnings)
}

/// Extract bounding boxes for all anchor-role regions in a structured sprite.
///
/// This is used for anchor preservation during scaling operations.
/// Regions with `role: "anchor"` are identified and their pixel coordinates
/// are converted to bounding boxes.
///
/// # Arguments
///
/// * `regions` - Map of token names to region definitions
/// * `canvas_width` - Width of the sprite canvas
/// * `canvas_height` - Height of the sprite canvas
///
/// # Returns
///
/// A vector of `AnchorBounds` representing the bounding box of each anchor region.
pub fn extract_anchor_bounds(
    regions: &indexmap::IndexMap<String, RegionDef>,
    canvas_width: i32,
    canvas_height: i32,
) -> Vec<crate::transforms::AnchorBounds> {
    let mut anchor_bounds = Vec::new();
    let mut warnings = Vec::new();

    let rasterized_regions = rasterize_regions(regions, canvas_width, canvas_height, &mut warnings);

    // Now extract bounding boxes for anchor regions
    for (token, region) in regions {
        if region.role == Some(Role::Anchor) {
            if let Some(pixels) = rasterized_regions.get(token) {
                let points: Vec<(i32, i32)> = pixels.iter().copied().collect();
                if let Some(bounds) = crate::transforms::AnchorBounds::from_points(&points) {
                    anchor_bounds.push(bounds);
                }
            }
        }
    }

    anchor_bounds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_line;
    use crate::registry::{PaletteRegistry, SpriteRegistry};

    #[test]
    fn test_concave_fill_stays_inside_with_nested_operations() {
        let boundary: RegionDef = serde_json::from_value(serde_json::json!({
            "line": [[0,0],[3,0],[3,6],[6,6],[6,0],[9,0],[9,9],[0,9],[0,0]]
        }))
        .unwrap();
        for fill in [
            serde_json::json!({"fill":"inside(outline)"}),
            serde_json::json!({"union":[{"fill":"inside(outline)"}]}),
            serde_json::json!({"intersect":[{"fill":"inside(outline)"},{"rect":[0,0,10,10]}]}),
        ] {
            let regions = indexmap::IndexMap::from([
                ("outline".into(), boundary.clone()),
                ("body".into(), serde_json::from_value(fill).unwrap()),
            ]);
            let mut warnings = Vec::new();
            let raster = rasterize_regions(&regions, 10, 10, &mut warnings);
            assert!(warnings.is_empty(), "{warnings:?}");
            assert!(raster["body"].contains(&(1, 1)));
            assert!(raster["body"].contains(&(8, 1)));
            assert!(!raster["body"].contains(&(4, 0)), "filled exterior notch");
            assert!(!raster["body"].contains(&(4, 4)), "filled exterior notch");
        }
    }

    #[test]
    fn test_fill_coordinate_seed_and_invalid_controls() {
        let regions =
            HashMap::from([("outline".into(), crate::shapes::rasterize_stroke(1, 1, 5, 5, 1))]);
        for (seed, expected) in [
            (serde_json::json!([2, 2]), 9),
            (serde_json::json!([1, 1]), 0),
            (serde_json::json!([-1, 2]), 0),
            (serde_json::json!([10, 2]), 0),
        ] {
            let fill: RegionDef =
                serde_json::from_value(serde_json::json!({"fill":"inside(outline)","seed":seed}))
                    .unwrap();
            let mut warnings = Vec::new();
            assert_eq!(rasterize_region(&fill, &regions, 10, 10, &mut warnings).len(), expected);
            assert_eq!(warnings.is_empty(), expected != 0);
        }
        let jitter: RegionDef =
            serde_json::from_value(serde_json::json!({"rect":[0,0,1,1],"seed":42})).unwrap();
        assert_eq!(serde_json::to_value(jitter).unwrap()["seed"], 42);
    }

    /// Rasterize one `body` region on a 16x16 canvas.
    fn body_pixels(body: serde_json::Value) -> (HashSet<(i32, i32)>, Vec<Warning>) {
        let regions = indexmap::IndexMap::from([(
            "body".to_string(),
            serde_json::from_value::<RegionDef>(body).unwrap(),
        )]);
        let mut warnings = Vec::new();
        let mut raster = rasterize_regions(&regions, 16, 16, &mut warnings);
        (raster.remove("body").unwrap(), warnings)
    }

    fn rect_pixels(x: i32, y: i32, w: i32, h: i32) -> HashSet<(i32, i32)> {
        (x..x + w).flat_map(|px| (y..y + h).map(move |py| (px, py))).collect()
    }

    #[test]
    fn test_base_with_intersect_keeps_only_the_overlap() {
        let (pixels, warnings) = body_pixels(serde_json::json!({
            "base": {"rect": [0, 0, 6, 6]},
            "intersect": [{"rect": [3, 3, 6, 6]}]
        }));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(pixels, rect_pixels(3, 3, 3, 3));
    }

    #[test]
    fn test_base_with_multiple_intersects_keeps_the_common_overlap() {
        let (pixels, warnings) = body_pixels(serde_json::json!({
            "base": {"rect": [0, 0, 8, 8]},
            "intersect": [{"rect": [2, 0, 8, 8]}, {"rect": [0, 4, 8, 8]}]
        }));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(pixels, rect_pixels(2, 4, 6, 4));
    }

    #[test]
    fn test_base_intersect_then_subtract() {
        let (pixels, warnings) = body_pixels(serde_json::json!({
            "base": {"rect": [0, 0, 6, 6]},
            "intersect": [{"rect": [2, 2, 6, 6]}],
            "subtract": [{"rect": [3, 3, 1, 1]}]
        }));
        assert!(warnings.is_empty(), "{warnings:?}");
        let mut expected = rect_pixels(2, 2, 4, 4);
        expected.remove(&(3, 3));
        assert_eq!(pixels, expected);
    }

    #[test]
    fn test_base_with_subtract_only_is_unchanged() {
        let (pixels, warnings) = body_pixels(serde_json::json!({
            "base": {"rect": [0, 0, 4, 4]},
            "subtract": [{"rect": [0, 0, 2, 4]}]
        }));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(pixels, rect_pixels(2, 0, 2, 4));
    }

    #[test]
    fn test_intersect_without_base_is_unchanged() {
        let (pixels, warnings) = body_pixels(serde_json::json!({
            "intersect": [{"rect": [0, 0, 6, 6]}, {"rect": [3, 3, 6, 6]}]
        }));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(pixels, rect_pixels(3, 3, 3, 3));
    }

    #[test]
    fn test_dropped_compound_operations_are_reported() {
        let region = |v: serde_json::Value| serde_json::from_value::<RegionDef>(v).unwrap();
        assert_eq!(
            ignored_modifiers(&region(serde_json::json!({"subtract": [{"rect": [0, 0, 1, 1]}]}))),
            vec!["subtract without base"]
        );
        assert_eq!(
            ignored_modifiers(&region(serde_json::json!({
                "union": [{"rect": [0, 0, 1, 1]}],
                "intersect": [{"rect": [0, 0, 1, 1]}]
            }))),
            vec!["intersect alongside union"]
        );
        assert_eq!(
            ignored_modifiers(&region(serde_json::json!({
                "rect": [0, 0, 2, 2],
                "base": {"rect": [0, 0, 1, 1]}
            }))),
            vec!["base alongside a shape"]
        );
        for used in [
            serde_json::json!({"base": {"rect": [0, 0, 2, 2]}, "intersect": [{"rect": [0, 0, 1, 1]}], "subtract": [{"rect": [0, 0, 1, 1]}]}),
            serde_json::json!({"intersect": [{"rect": [0, 0, 1, 1]}]}),
            serde_json::json!({"union": [{"rect": [0, 0, 1, 1]}]}),
        ] {
            assert!(ignored_modifiers(&region(used.clone())).is_empty(), "{used}");
        }
        let (_, warnings) = body_pixels(serde_json::json!({"subtract": [{"rect": [0, 0, 1, 1]}]}));
        assert!(
            warnings.iter().any(|w| w.message.contains("'subtract without base'")),
            "{warnings:?}"
        );
    }

    #[test]
    fn test_ignored_modifiers_no_longer_lists_round_ranges_or_transform() {
        let region = RegionDef {
            rect: Some([0, 0, 4, 4]),
            round: Some(2),
            x: Some([0, 1]),
            y: Some([0, 1]),
            transform: Some("rotate(45deg)".to_string()),
            ..Default::default()
        };
        assert!(ignored_modifiers(&region).is_empty());
        let spacing = RegionDef { spacing: Some([1, 1]), ..Default::default() };
        assert_eq!(ignored_modifiers(&spacing), vec!["spacing"]);
    }

    #[test]
    fn test_parse_fill_reference() {
        assert_eq!(parse_fill_reference("inside(outline)"), Some("outline"));
        assert_eq!(parse_fill_reference("inside(o)"), Some("o"));
        assert_eq!(parse_fill_reference(" inside(token) "), Some("token"));
        assert_eq!(parse_fill_reference("invalid"), None);
        assert_eq!(parse_fill_reference("inside("), None);
    }

    #[test]
    fn test_rasterize_region_rect() {
        let region = RegionDef { rect: Some([0, 0, 3, 2]), ..Default::default() };
        let all_regions = HashMap::new();
        let mut warnings = Vec::new();

        let pixels = rasterize_region(&region, &all_regions, 10, 10, &mut warnings);

        assert_eq!(pixels.len(), 6);
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(2, 1)));
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_line_thickness_odd_even_zero_and_legacy() {
        let mut warnings = Vec::new();
        let regions = HashMap::new();
        let line = RegionDef { line: Some(vec![[2, 4], [5, 4]]), ..Default::default() };
        let draw = |region: &RegionDef, warnings: &mut Vec<Warning>| {
            rasterize_region(region, &regions, 8, 8, warnings)
        };
        let legacy = rasterize_line((2, 4), (5, 4));
        assert_eq!(draw(&line, &mut warnings), legacy);
        assert_eq!(draw(&RegionDef { thickness: Some(1), ..line.clone() }, &mut warnings), legacy);
        let odd: HashSet<_> = (1..=6).flat_map(|x| (3..=5).map(move |y| (x, y))).collect();
        assert_eq!(draw(&RegionDef { thickness: Some(3), ..line.clone() }, &mut warnings), odd);
        let even: HashSet<_> = (1..=5).flat_map(|x| (3..=4).map(move |y| (x, y))).collect();
        assert_eq!(draw(&RegionDef { thickness: Some(2), ..line.clone() }, &mut warnings), even);
        assert!(draw(&RegionDef { thickness: Some(0), ..line }, &mut warnings).is_empty());
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_line_thickness_compounds_and_diagonal() {
        let line = RegionDef {
            line: Some(vec![[2, 2], [4, 4]]),
            thickness: Some(3),
            ..Default::default()
        };
        let regions = HashMap::new();
        let mut warnings = Vec::new();
        let direct = rasterize_region(&line, &regions, 8, 8, &mut warnings);
        assert_eq!(direct.len(), 19);
        assert!(direct.contains(&(1, 1)) && direct.contains(&(5, 5)));
        assert!(!direct.contains(&(5, 1)));
        let nested = RegionDef { union: Some(vec![line.clone()]), ..Default::default() };
        assert_eq!(rasterize_region(&nested, &regions, 8, 8, &mut warnings), direct);
        let shifted = RegionDef { translate: Some([-2, -2]), ..nested };
        let expected: HashSet<_> = direct.iter().map(|&(x, y)| (x - 2, y - 2)).collect();
        assert_eq!(rasterize_region(&shifted, &regions, 8, 8, &mut warnings), expected);
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_rasterize_region_stroke() {
        let region =
            RegionDef { stroke: Some([0, 0, 4, 4]), thickness: Some(1), ..Default::default() };
        let all_regions = HashMap::new();
        let mut warnings = Vec::new();

        let pixels = rasterize_region(&region, &all_regions, 10, 10, &mut warnings);

        // Should have border pixels but not interior
        assert!(pixels.contains(&(0, 0)));
        assert!(pixels.contains(&(3, 0)));
        assert!(!pixels.contains(&(1, 1))); // Interior
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_rasterize_region_fill() {
        // Create an outline region first
        let mut all_regions = HashMap::new();
        let outline_region =
            RegionDef { stroke: Some([0, 0, 5, 5]), thickness: Some(1), ..Default::default() };
        let mut warnings = Vec::new();
        let outline_pixels = rasterize_region(&outline_region, &all_regions, 10, 10, &mut warnings);
        all_regions.insert("outline".to_string(), outline_pixels);

        // Now create a fill region
        let fill_region =
            RegionDef { fill: Some("inside(outline)".to_string()), ..Default::default() };

        let pixels = rasterize_region(&fill_region, &all_regions, 10, 10, &mut warnings);

        // Should fill the interior
        assert!(pixels.contains(&(2, 2)));
        assert!(!pixels.contains(&(0, 0))); // Border
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_render_structured_basic() {
        let mut regions = indexmap::IndexMap::new();
        regions.insert(
            "o".to_string(),
            RegionDef { stroke: Some([0, 0, 8, 8]), thickness: Some(1), ..Default::default() },
        );
        regions.insert(
            "f".to_string(),
            RegionDef { fill: Some("inside(o)".to_string()), z: Some(1), ..Default::default() },
        );

        let mut palette = HashMap::new();
        palette.insert("o".to_string(), "#000000".to_string());
        palette.insert("f".to_string(), "#FF0000".to_string());

        let (image, warnings) = render_structured("test", Some([8, 8]), &regions, &palette);

        assert_eq!(image.width(), 8);
        assert_eq!(image.height(), 8);
        assert!(warnings.is_empty());

        // Check border is black
        assert_eq!(*image.get_pixel(0, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(7, 0), Rgba([0, 0, 0, 255]));

        // Check interior is red
        assert_eq!(*image.get_pixel(2, 2), Rgba([255, 0, 0, 255]));
        assert_eq!(*image.get_pixel(5, 5), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn test_verification_example_from_spec() {
        // This is the verification example from the task specification
        // Create palette
        let palette_line =
            "{type: \"palette\", name: \"p\", colors: {_: \"#0000\", o: \"#000\", f: \"#FF0000\"}}";
        let palette_obj = parse_line(palette_line, 0).unwrap();

        // Create sprite with regions
        let sprite_line = "{type: \"sprite\", name: \"s\", size: [8, 8], palette: \"p\", regions: { o: { stroke: [0, 0, 8, 8] }, f: { fill: \"inside(o)\" } }}";
        let sprite_obj = parse_line(sprite_line, 0).unwrap();

        // Build registries
        let mut palette_registry = PaletteRegistry::new();
        let mut sprite_registry = SpriteRegistry::new();

        // Register objects
        match palette_obj {
            crate::models::TtpObject::Palette(p) => palette_registry.register(p),
            _ => panic!("Expected palette"),
        }

        match sprite_obj {
            crate::models::TtpObject::Sprite(s) => sprite_registry.register_sprite(s),
            _ => panic!("Expected sprite"),
        }

        // Resolve and render
        let resolved = sprite_registry
            .resolve("s", &palette_registry, false)
            .expect("Failed to resolve sprite");
        let (image, warnings) = crate::renderer::render_resolved(&resolved);

        assert!(warnings.is_empty(), "Unexpected warnings: {:?}", warnings);
        assert_eq!(image.width(), 8);
        assert_eq!(image.height(), 8);

        // Verify it's a red square with black outline
        // Corners should be black (outline)
        assert_eq!(*image.get_pixel(0, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(7, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(0, 7), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(7, 7), Rgba([0, 0, 0, 255]));

        // Edges should be black
        assert_eq!(*image.get_pixel(3, 0), Rgba([0, 0, 0, 255]));
        assert_eq!(*image.get_pixel(0, 3), Rgba([0, 0, 0, 255]));

        // Interior should be red (#F00 = #FF0000)
        assert_eq!(*image.get_pixel(1, 1), Rgba([255, 0, 0, 255]));
        assert_eq!(*image.get_pixel(4, 4), Rgba([255, 0, 0, 255]));
        assert_eq!(*image.get_pixel(6, 6), Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn test_rasterize_auto_shadow() {
        // Create a body region first
        let mut all_regions = HashMap::new();
        let body_region = RegionDef { rect: Some([2, 2, 4, 4]), ..Default::default() };
        let mut warnings = Vec::new();
        let body_pixels = rasterize_region(&body_region, &all_regions, 10, 10, &mut warnings);
        all_regions.insert("body".to_string(), body_pixels);

        // Now create an auto-shadow region with offset
        let shadow_region = RegionDef {
            auto_shadow: Some("body".to_string()),
            offset: Some([2, 2]),
            ..Default::default()
        };

        let pixels = rasterize_region(&shadow_region, &all_regions, 10, 10, &mut warnings);

        // Shadow should be offset by [2, 2] from body
        // Body is at (2,2) to (5,5), so shadow should be at (4,4) to (7,7)
        assert!(pixels.contains(&(4, 4)));
        assert!(pixels.contains(&(7, 7)));
        assert!(!pixels.contains(&(2, 2))); // Body position, not shadow
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_render_structured_with_auto_shadow() {
        let mut regions = indexmap::IndexMap::new();
        regions.insert(
            "body".to_string(),
            RegionDef { rect: Some([1, 1, 4, 4]), z: Some(1), ..Default::default() },
        );
        regions.insert(
            "shadow".to_string(),
            RegionDef {
                auto_shadow: Some("body".to_string()),
                offset: Some([1, 1]),
                z: Some(0), // Shadow behind body
                ..Default::default()
            },
        );

        let mut palette = HashMap::new();
        palette.insert("body".to_string(), "#FF0000".to_string());
        palette.insert("shadow".to_string(), "#000000".to_string());

        let (image, warnings) = render_structured("test", Some([8, 8]), &regions, &palette);

        assert_eq!(image.width(), 8);
        assert_eq!(image.height(), 8);
        assert!(warnings.is_empty(), "Unexpected warnings: {:?}", warnings);

        // Body at (1,1)-(4,4) should be red
        assert_eq!(*image.get_pixel(1, 1), Rgba([255, 0, 0, 255]));
        assert_eq!(*image.get_pixel(4, 4), Rgba([255, 0, 0, 255]));

        // Shadow visible at offset (5,5) where body doesn't overlap
        assert_eq!(*image.get_pixel(5, 5), Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn test_rasterize_regions_resolves_except_before_use() {
        // `except` reads another region, so it must be rasterized after it. A
        // fresh HashMap iterates in a new random order every time; before
        // dependency ordering this chain came out wrong in most runs.
        for _ in 0..64 {
            let mut regions = indexmap::IndexMap::new();
            regions.insert(
                "a".to_string(),
                RegionDef { rect: Some([0, 0, 2, 4]), ..Default::default() },
            );
            let b = RegionDef {
                rect: Some([0, 0, 4, 4]),
                except: Some(vec!["a".to_string()]),
                ..Default::default()
            };
            regions.insert("b".to_string(), b);
            let c = RegionDef {
                rect: Some([0, 0, 4, 4]),
                except: Some(vec!["b".to_string()]),
                ..Default::default()
            };
            regions.insert("c".to_string(), c);
            let mut warnings = Vec::new();
            let raster = rasterize_regions(&regions, 4, 4, &mut warnings);
            assert!(
                warnings.is_empty(),
                "{:?}",
                warnings.iter().map(|w| &w.message).collect::<Vec<_>>()
            );
            assert_eq!(raster["b"].len(), 8);
            assert!(!raster["b"].contains(&(0, 0)));
            // c = everything minus b = exactly a
            assert_eq!(raster["c"], raster["a"]);
        }
    }

    #[test]
    fn test_rasterize_regions_survives_a_reference_cycle() {
        let mut regions = indexmap::IndexMap::new();
        let a = RegionDef {
            rect: Some([0, 0, 2, 2]),
            except: Some(vec!["b".to_string()]),
            ..Default::default()
        };
        let b = RegionDef {
            rect: Some([1, 1, 2, 2]),
            except: Some(vec!["a".to_string()]),
            ..Default::default()
        };
        regions.insert("a".to_string(), a);
        regions.insert("b".to_string(), b);
        let mut warnings = Vec::new();
        let raster = rasterize_regions(&regions, 4, 4, &mut warnings);
        // Name order breaks the cycle: `a` runs first and cannot see `b`.
        assert_eq!(raster["a"].len(), 4);
        assert_eq!(raster["b"].len(), 3);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].message.contains("a -> b -> a"), "{warnings:?}");
    }

    #[test]
    fn test_auto_outline_surrounds_source() {
        // auto-outline dilates the source 8-connected and subtracts it, leaving
        // a 1px band around the shape.
        let mut all_regions = HashMap::new();
        let body = RegionDef { rect: Some([3, 3, 2, 2]), ..Default::default() };
        let mut warnings = Vec::new();
        let body_pixels = rasterize_region(&body, &all_regions, 10, 10, &mut warnings);
        all_regions.insert("body".to_string(), body_pixels);

        let outline = RegionDef { auto_outline: Some("body".to_string()), ..Default::default() };
        let pixels = rasterize_region(&outline, &all_regions, 10, 10, &mut warnings);

        // Source rect is (3,3)-(4,4). The outline rings it: corners and edges.
        assert!(pixels.contains(&(2, 2))); // diagonal corner (8-connected)
        assert!(pixels.contains(&(3, 2))); // top edge
        assert!(pixels.contains(&(5, 5))); // far diagonal corner
                                           // The source pixels themselves are NOT part of the outline.
        assert!(!pixels.contains(&(3, 3)));
        assert!(!pixels.contains(&(4, 4)));
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_auto_outline_missing_source_warns() {
        let all_regions = HashMap::new();
        let outline = RegionDef { auto_outline: Some("ghost".to_string()), ..Default::default() };
        let mut warnings = Vec::new();
        let pixels = rasterize_region(&outline, &all_regions, 10, 10, &mut warnings);
        assert!(pixels.is_empty());
        assert!(warnings.iter().any(|w| w.message.contains("ghost")));
    }

    #[test]
    fn test_region_translate_shifts_pixels() {
        // A region with `translate` shifts its rasterized pixels by [dx, dy].
        let region =
            RegionDef { rect: Some([0, 0, 2, 2]), translate: Some([2, 3]), ..Default::default() };
        let all_regions = HashMap::new();
        let mut warnings = Vec::new();
        let pixels = rasterize_region(&region, &all_regions, 16, 16, &mut warnings);
        // Original (0,0) moves to (2,3); (1,1) to (3,4).
        assert!(pixels.contains(&(2, 3)));
        assert!(pixels.contains(&(3, 4)));
        assert!(!pixels.contains(&(0, 0)));
        assert_eq!(pixels.len(), 4);
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_extends_render_golden() {
        // A base frame with a `ring` and a `flame`; an extending frame that
        // overrides only `flame`. Rendering the extender must show the
        // inherited ring AND the moved flame, proving region-level inheritance
        // reaches the pixels.
        let base = "{type: \"sprite\", name: \"frame_a\", size: [8, 8], palette: {_: \"#0000\", ring: \"#888888\", flame: \"#E25822\"}, regions: { ring: { rect: [1, 5, 6, 2], z: 0 }, flame: { rect: [3, 1, 2, 4], z: 1 } }}";
        let ext = "{type: \"sprite\", name: \"frame_b\", extends: \"frame_a\", regions: { flame: { rect: [4, 0, 2, 5], z: 1 } }}";

        let mut sprite_registry = SpriteRegistry::new();
        let palette_registry = PaletteRegistry::new();
        for line in [base, ext] {
            match parse_line(line, 0).unwrap() {
                crate::models::TtpObject::Sprite(s) => sprite_registry.register_sprite(s),
                _ => panic!("expected sprite"),
            }
        }

        let resolved = sprite_registry.resolve("frame_b", &palette_registry, true).unwrap();
        let (image, warnings) = crate::renderer::render_resolved(&resolved);
        assert!(warnings.is_empty(), "Unexpected warnings: {:?}", warnings);

        // Inherited ring at row 5 (e.g. (1,5)) is grey.
        assert_eq!(*image.get_pixel(1, 5), Rgba([0x88, 0x88, 0x88, 255]));
        // Overridden flame now sits at column 4-5, rows 0-4.
        assert_eq!(*image.get_pixel(4, 0), Rgba([0xE2, 0x58, 0x22, 255]));
        assert_eq!(*image.get_pixel(5, 4), Rgba([0xE2, 0x58, 0x22, 255]));
        // The base flame's old column 3 is now empty (override replaced it).
        assert_eq!(*image.get_pixel(3, 1), Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn test_default_z_for_role() {
        // Anchor should be highest
        assert_eq!(default_z_for_role(Some(&Role::Anchor)), 100);
        // Boundary is high
        assert_eq!(default_z_for_role(Some(&Role::Boundary)), 80);
        // Shadow and highlight are medium
        assert_eq!(default_z_for_role(Some(&Role::Shadow)), 60);
        assert_eq!(default_z_for_role(Some(&Role::Highlight)), 60);
        // Fill is low
        assert_eq!(default_z_for_role(Some(&Role::Fill)), 40);
        // No role defaults to 0
        assert_eq!(default_z_for_role(None), 0);
    }

    #[test]
    fn test_role_based_z_ordering() {
        // Create overlapping regions with different roles but no explicit z
        // The anchor (eye) should render on top of fill (skin) despite being added first
        let mut regions = indexmap::IndexMap::new();

        // Fill region at position (2,2)-(5,5) - should be at bottom
        regions.insert(
            "skin".to_string(),
            RegionDef { rect: Some([2, 2, 4, 4]), role: Some(Role::Fill), ..Default::default() },
        );

        // Anchor region at same position - should be on top
        regions.insert(
            "eye".to_string(),
            RegionDef { rect: Some([3, 3, 2, 2]), role: Some(Role::Anchor), ..Default::default() },
        );

        let mut palette = HashMap::new();
        palette.insert("skin".to_string(), "#FFCC99".to_string());
        palette.insert("eye".to_string(), "#000000".to_string());

        let (image, warnings) = render_structured("test", Some([8, 8]), &regions, &palette);

        assert!(warnings.is_empty(), "Unexpected warnings: {:?}", warnings);

        // Eye at (3,3) should be visible (black) because anchor > fill
        assert_eq!(*image.get_pixel(3, 3), Rgba([0, 0, 0, 255]));
        // Skin at (2,2) outside eye should still be visible
        assert_eq!(*image.get_pixel(2, 2), Rgba([255, 204, 153, 255]));
    }

    #[test]
    fn test_explicit_z_overrides_role() {
        // Explicit z should override role-based z
        let mut regions = indexmap::IndexMap::new();

        // Anchor role but explicit low z - should be behind
        regions.insert(
            "anchor_low".to_string(),
            RegionDef {
                rect: Some([2, 2, 4, 4]),
                role: Some(Role::Anchor),
                z: Some(-10), // Explicit low z overrides anchor default of 100
                ..Default::default()
            },
        );

        // Fill role but explicit high z - should be on top
        regions.insert(
            "fill_high".to_string(),
            RegionDef {
                rect: Some([3, 3, 2, 2]),
                role: Some(Role::Fill),
                z: Some(200), // Explicit high z overrides fill default of 40
                ..Default::default()
            },
        );

        let mut palette = HashMap::new();
        palette.insert("anchor_low".to_string(), "#FF0000".to_string());
        palette.insert("fill_high".to_string(), "#00FF00".to_string());

        let (image, warnings) = render_structured("test", Some([8, 8]), &regions, &palette);

        assert!(warnings.is_empty(), "Unexpected warnings: {:?}", warnings);

        // Green fill_high should be on top despite Fill role
        assert_eq!(*image.get_pixel(3, 3), Rgba([0, 255, 0, 255]));
        // Red anchor visible where not overlapped
        assert_eq!(*image.get_pixel(2, 2), Rgba([255, 0, 0, 255]));
    }
}
