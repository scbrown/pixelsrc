//! Region definitions for structured sprites.

use serde::{Deserialize, Serialize};

use super::palette::Role;
use crate::antialias::RegionAAOverride;

/// Jitter specification for controlled randomness.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JitterSpec {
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

/// Region definition for structured sprites (Format v2).
///
/// Defines a single region (token) using shape primitives, compound operations,
/// constraints, and modifiers.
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
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RegionDef {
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

    /// Generate outline around token
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "auto-outline")]
    pub auto_outline: Option<String>,

    /// Select an inward band from another region's boundary.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub inset: Option<String>,
    /// Inclusive boundary depth (outermost pixel layer is zero).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub from: Option<u32>,
    /// Exclusive boundary depth; omitted selects all deeper pixels.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub to: Option<u32>,
    /// Neighbor connectivity for inward distance, 4 or 8 (default 8).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub connectivity: Option<u8>,

    /// Generate shadow from token
    #[serde(skip_serializing_if = "Option::is_none", default, rename = "auto-shadow")]
    pub auto_shadow: Option<String>,

    /// Offset for auto-shadow: [x, y]
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub offset: Option<[i32; 2]>,

    // Validation constraints (checked after all regions resolved)
    /// Must be inside token's bounds
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub within: Option<String>,

    /// Must touch token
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

impl RegionDef {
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
