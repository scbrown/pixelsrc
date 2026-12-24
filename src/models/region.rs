//! Region definitions for structured sprites.

use serde::{Deserialize, Serialize};

use super::palette::Role;
use crate::antialias::RegionAAOverride;

/// Jitter specification for controlled randomness.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JitterSpec {
    /// Fields jitter does not support; reported and kept like those of a region.
    #[serde(flatten)]
    pub unknown_fields: std::collections::BTreeMap<String, serde_json::Value>,

    /// Horizontal jitter range: [min, max]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub x: Option<[i32; 2]>,

    /// Vertical jitter range: [min, max]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub y: Option<[i32; 2]>,
}

/// A numeric jitter seed or an explicit flood-fill starting coordinate.
/// Numeric seeds retain their original JSON representation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum RegionSeed {
    /// Deterministic randomness for jitter.
    Random(u32),
    /// Starting pixel for an inside fill.
    Fill([i32; 2]),
}

/// Source of a derived region, or the numeric lower depth of an inset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum RegionFrom {
    /// Named region to resample, written earlier or later.
    Region(String),
    /// Inclusive inset boundary depth.
    Depth(u32),
}

impl RegionFrom {
    /// Numeric inset depth, defaulting to zero for a named source.
    pub fn depth(&self) -> u32 {
        match self {
            Self::Depth(n) => *n,
            Self::Region(_) => 0,
        }
    }
}

/// Winding rule for closed SVG path subpaths.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum FillRule {
    /// Fill where the signed winding count is nonzero (SVG default).
    #[default]
    Nonzero,
    /// Fill where the crossing count is odd.
    Evenodd,
}

/// Pixels that a `polygon` covers.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Coverage {
    /// A corner is the pixel `[x, y]` and is always painted, so a single point
    /// at the top is a row of one pixel.
    #[default]
    Corners,
    /// A corner is a point of the pixel grid, as in SVG, and a pixel is painted
    /// when its center is inside the polygon or on its edge (even-odd).
    Center,
}

// Keep the public array-based API and the serde helper in sync.
macro_rules! region_model {
    ($(#[$attr:meta])* pub struct RegionDef {
        $($(#[doc = $doc:expr])* $(#[serde($($serde:tt)*)])* pub $field:ident: $ty:ty,)*
    }) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Default, PartialEq)]
        pub struct RegionDef { $($(#[doc = $doc])* pub $field: $ty,)* }

        #[derive(Serialize, Deserialize)]
        #[serde(remote = "RegionDef")]
        struct RegionSerde { $($(#[doc = $doc])* $(#[serde($($serde)*)])* pub $field: $ty,)* }
    };
}

region_model! {
/// Region definition for structured sprites (Format v2).
///
/// Defines a single region using shape primitives, compound operations,
/// constraints, and modifiers. Its name is its palette token, unless `token` is set.
///
/// Example:
/// ```json5
/// {
///   "eye": {
///     "rect": [5, 6, 2, 2],
///     "symmetric": "x",
///     "within": "face"
///   }
/// }
/// ```

pub struct RegionDef {
    /// Original SVG forms, retained for format-preserving serialization.
    #[serde(skip)]
    pub svg_forms: std::collections::BTreeMap<String, serde_json::Value>,

    /// Fields no region supports, such as a misspelled name. They have no effect
    /// on the pixels; the renderer and the validator report them, and
    /// serialization keeps them so that formatting a file never deletes them.
    #[serde(flatten)]
    pub unknown_fields: std::collections::BTreeMap<String, serde_json::Value>,

    /// Palette token that colors this region (default: the name of the region).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub token: Option<String>,

    /// Open SVG polyline, stroked with `stroke-width` or `thickness`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub polyline: Option<Vec<[u32; 2]>>,

    // Shape primitives (exactly one, or compound)
    /// Individual pixels at specific coordinates: [[x, y], ...]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub points: Option<Vec<[u32; 2]>>,

    /// Bresenham line between points: [[x1, y1], [x2, y2], ...]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub line: Option<Vec<[u32; 2]>>,

    /// Filled rectangle: [x, y, width, height]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub rect: Option<[u32; 4]>,

    /// Rectangle outline (unfilled): [x, y, width, height]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub stroke: Option<[u32; 4]>,

    /// Filled ellipse: [cx, cy, rx, ry]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub ellipse: Option<[u32; 4]>,

    /// Shorthand for equal-radius ellipse: [cx, cy, r]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub circle: Option<[u32; 3]>,

    /// Annulus [cx, cy, outer_radius, inner_radius], using circle pixel rounding.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub ring: Option<[i32; 4]>,

    /// Annular sector [cx, cy, outer_radius, inner_radius, start_degrees, end_degrees].
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub arc: Option<[f64; 6]>,

    /// Filled polygon from vertices: [[x, y], ...]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub polygon: Option<Vec<[u32; 2]>>,

    /// Pixels the `polygon` covers: "corners" (default) or "center".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub coverage: Option<Coverage>,

    /// SVG path syntax, including curves, arcs and independent subpaths.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub path: Option<String>,

    /// Fill rule for closed path subpaths (default: nonzero).
    #[serde(default, rename = "fill-rule", skip_serializing_if = "is_nonzero")]
    pub fill_rule: FillRule,

    /// Flood fill inside a boundary: "inside(token_name)"
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub fill: Option<String>,

    // Compound operations
    /// Combine multiple shapes
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub union: Option<Vec<RegionDef>>,

    /// Base shape for subtraction operations
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub base: Option<Box<RegionDef>>,

    /// Remove shapes from base
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub subtract: Option<Vec<RegionDef>>,

    /// Keep only overlapping area
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub intersect: Option<Vec<RegionDef>>,

    // Pixel-affecting modifiers (require forward definition)
    /// Subtract these tokens' pixels
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub except: Option<Vec<String>>,

    /// Generate outline around token (`thickness` wide, see `connectivity`)
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "auto-outline")]
    pub auto_outline: Option<String>,

    /// Select an inward band from another region's boundary.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub inset: Option<String>,
    /// Inclusive boundary depth (outermost pixel layer is zero).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub from: Option<RegionFrom>,
    /// Exclusive boundary depth; omitted selects all deeper pixels.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub to: Option<u32>,
    /// Neighbor connectivity of an `inset` or `auto-outline`, 4 or 8 (default 8).
    /// An outline with 4 leaves the diagonal corners of its source open.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub connectivity: Option<u8>,

    /// Generate shadow from token
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "auto-shadow")]
    pub auto_shadow: Option<String>,

    /// Offset for auto-shadow: [x, y]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub offset: Option<[i32; 2]>,

    // Validation constraints (checked after all regions resolved)
    /// Must be inside token's bounding box (checked by the validator)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub within: Option<String>,

    /// Must touch or overlap token, diagonals included (checked by the validator)
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "adjacent-to")]
    pub adjacent_to: Option<String>,

    // Range constraints
    /// Limit region to specific columns: [min, max]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub x: Option<[u32; 2]>,

    /// Limit region to specific rows: [min, max]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub y: Option<[u32; 2]>,

    // Modifiers
    /// Auto-mirror across axis: "x", "y", "xy", or specific coordinate
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub symmetric: Option<String>,

    /// Explicit render order (default: definition order)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub z: Option<i32>,

    /// Corner radius for rect/stroke
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub round: Option<u32>,

    /// Line thickness for stroke/line
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub thickness: Option<u32>,

    /// Fixed transform origin for derived regions (default [0, 0]).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub origin: Option<[f64; 2]>,

    // Transform modifiers
    /// Tile a shape: [count_x, count_y]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub repeat: Option<[u32; 2]>,

    /// Spacing between repeated tiles: [x, y]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub spacing: Option<[u32; 2]>,

    /// Offset alternating rows in repeat
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "offset-alternate")]
    pub offset_alternate: Option<bool>,

    /// Geometric transform: rotate/translate/scale
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub transform: Option<String>,

    /// Shift this region's rasterized pixels by `[dx, dy]`, applied last (after
    /// every shape op, modifier, and `symmetric`). Used directly for a region
    /// that offsets itself, and as the expansion target of a sprite-level
    /// `translate` group shift — the one-line walk-cycle bob.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub translate: Option<[i32; 2]>,

    /// Controlled randomness for jitter
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub jitter: Option<JitterSpec>,

    /// Numeric jitter seed, or `[x, y]` starting pixel for an inside fill
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub seed: Option<RegionSeed>,

    // Semantic metadata
    /// Semantic role of this region (boundary, fill, shadow, etc.)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub role: Option<Role>,

    // Antialiasing override
    /// Per-region antialiasing configuration (overrides sprite/atlas/defaults)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub antialias: Option<RegionAAOverride>,
}

}

impl RegionDef {
    /// Palette token that colors this region, given the name of the region.
    pub fn color_token<'a>(&'a self, name: &'a str) -> &'a str {
        self.token.as_deref().unwrap_or(name)
    }

    /// Diagnose invalid annular geometry before integer conversion or allocation.
    pub fn annular_error(&self) -> Option<String> {
        let values = if let Some(ring) = self.ring {
            ring.map(f64::from).to_vec()
        } else {
            self.arc?.to_vec()
        };
        if values.iter().any(|value| !value.is_finite()) {
            return Some("ring/arc coordinates and angles must be finite".into());
        }
        if values[..4].iter().any(|value| {
            value.fract() != 0.0 || *value < f64::from(i32::MIN) || *value > f64::from(i32::MAX)
        }) {
            return Some("ring/arc centers and radii must be 32-bit integers".into());
        }
        let (cx, cy, outer, inner) = (values[0], values[1], values[2], values[3]);
        if outer <= 0.0 || inner < 0.0 || inner > outer {
            return Some("ring/arc requires outer > 0 and 0 <= inner <= outer".into());
        }
        if [cx - outer, cx + outer, cy - outer, cy + outer]
            .iter()
            .any(|value| *value < f64::from(i32::MIN) || *value > f64::from(i32::MAX))
        {
            return Some("ring/arc bounds exceed 32-bit coordinates".into());
        }
        None
    }
}

fn is_nonzero(rule: &FillRule) -> bool {
    *rule == FillRule::Nonzero
}

impl<'de> Deserialize<'de> for RegionDef {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut value = serde_json::Value::deserialize(deserializer)?;
        let mut forms = std::collections::BTreeMap::new();
        if let Some(map) = value.as_object_mut() {
            for (shape, keys) in [
                ("rect", &["x", "y", "width", "height"][..]),
                ("circle", &["cx", "cy", "r"][..]),
                ("ellipse", &["cx", "cy", "rx", "ry"][..]),
            ] {
                if let Some(serde_json::Value::Object(object)) = map.get(shape).cloned() {
                    let mut accepted = keys.to_vec();
                    if shape == "rect" {
                        accepted.push("rx");
                    }
                    for key in object.keys() {
                        if !accepted.contains(&key.as_str()) {
                            return Err(D::Error::custom(format!(
                                "unknown field `{key}` in {shape}; accepted names: {}",
                                accepted.join(", ")
                            )));
                        }
                    }
                    let coordinates = keys
                        .iter()
                        .map(|key| {
                            object.get(*key).cloned().ok_or_else(|| {
                                D::Error::custom(format!("missing field `{key}` in {shape}"))
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if let Some(rx) = object.get("rx").filter(|_| shape == "rect") {
                        serde_json::from_value::<u32>(rx.clone()).map_err(D::Error::custom)?;
                        map.entry("round").or_insert_with(|| rx.clone());
                    }
                    forms.insert(shape.into(), serde_json::Value::Object(object));
                    map.insert(shape.into(), coordinates.into());
                }
            }
            if let Some(serde_json::Value::String(points)) = map.get("polygon").cloned() {
                let coordinates = parse_svg_points(&points).map_err(D::Error::custom)?;
                forms.insert("polygon".into(), points.into());
                map.insert(
                    "polygon".into(),
                    serde_json::to_value(coordinates).map_err(D::Error::custom)?,
                );
            }
            if let Some(width) = map.remove("stroke-width") {
                if map.contains_key("thickness") {
                    return Err(D::Error::custom("duplicate thickness and stroke-width"));
                }
                forms.insert("stroke-width".into(), width.clone());
                map.insert("thickness".into(), width);
            }
        }
        let mut region = RegionSerde::deserialize(value).map_err(D::Error::custom)?;
        region.svg_forms = forms;
        Ok(region)
    }
}

impl Serialize for RegionDef {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error;
        if self.svg_forms.is_empty() {
            return RegionSerde::serialize(self, serializer);
        }
        let mut value = RegionSerde::serialize(self, serde_json::value::Serializer)
            .map_err(S::Error::custom)?;
        if let Some(map) = value.as_object_mut() {
            for (shape, keys) in [
                ("rect", &["x", "y", "width", "height"][..]),
                ("circle", &["cx", "cy", "r"][..]),
                ("ellipse", &["cx", "cy", "rx", "ry"][..]),
            ] {
                if let (Some(original), Some(serde_json::Value::Array(coordinates))) =
                    (self.svg_forms.get(shape), map.get(shape))
                {
                    let mut object: serde_json::Map<String, serde_json::Value> = keys
                        .iter()
                        .zip(coordinates)
                        .map(|(key, value)| ((*key).into(), value.clone()))
                        .collect();
                    if shape == "rect" && original.get("rx").is_some() {
                        object.insert("rx".into(), self.round.unwrap_or(0).into());
                        map.remove("round");
                    }
                    map.insert(shape.into(), object.into());
                }
            }
            if let (Some(serde_json::Value::String(original)), Some(points)) =
                (self.svg_forms.get("polygon"), &self.polygon)
            {
                let text = if parse_svg_points(original).ok().as_ref() == Some(points) {
                    original.clone()
                } else {
                    points.iter().map(|[x, y]| format!("{x},{y}")).collect::<Vec<_>>().join(" ")
                };
                map.insert("polygon".into(), text.into());
            }
            if self.svg_forms.contains_key("stroke-width") {
                if let Some(width) = map.remove("thickness") {
                    map.insert("stroke-width".into(), width);
                }
            }
        }
        value.serialize(serializer)
    }
}

fn parse_svg_points(points: &str) -> Result<Vec<[u32; 2]>, String> {
    let values = points
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u32>().map_err(|e| format!("invalid polygon coordinate `{s}`: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    if values.len() % 2 != 0 {
        return Err("polygon points require coordinate pairs".into());
    }
    Ok(values.as_chunks::<2>().0.to_vec())
}
