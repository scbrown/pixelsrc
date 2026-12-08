//! Sprite-related types.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

use super::palette::PaletteRef;
use super::region::RegionDef;
use super::transform::TransformSpec;
use crate::antialias::AntialiasConfig;

/// Nine-slice region definition for scalable sprites.
///
/// Nine-slice (or 9-patch) sprites have fixed corners and stretchable edges/center,
/// allowing them to be scaled without distorting the corners. Common for UI elements
/// like buttons, panels, and dialog boxes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NineSlice {
    /// Left border width in pixels
    pub left: u32,
    /// Right border width in pixels
    pub right: u32,
    /// Top border height in pixels
    pub top: u32,
    /// Bottom border height in pixels
    pub bottom: u32,
}

/// A collision box (hit/hurt/collide/trigger region).
///
/// Used for game engine integration to define collision regions on sprites.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CollisionBox {
    /// Box X position relative to sprite origin
    pub x: i32,
    /// Box Y position relative to sprite origin
    pub y: i32,
    /// Box width in pixels
    pub w: u32,
    /// Box height in pixels
    pub h: u32,
}

/// Sprite metadata for game engine integration.
///
/// Contains origin point, collision boxes, and attachment points for sprites.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SpriteMetadata {
    /// Sprite origin point `[x, y]` - used for positioning and rotation
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub origin: Option<[i32; 2]>,
    /// Collision boxes (hit, hurt, collide, trigger, etc.)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub boxes: Option<HashMap<String, CollisionBox>>,
    /// Where this sprite connects to parent/previous segment in a chain `[x, y]`
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub attach_in: Option<[i32; 2]>,
    /// Where the next segment attaches to this sprite `[x, y]`
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub attach_out: Option<[i32; 2]>,
    /// Named attachment points `{name: [x, y]}` (for example `head`, `neck`) where
    /// accessories are placed. Coordinates are canvas pixels from the top-left.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub points: Option<BTreeMap<String, [i32; 2]>>,
}

/// Per-frame metadata for animations.
///
/// Allows defining frame-specific collision boxes that change during animation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FrameMetadata {
    /// Per-frame collision boxes (can override or nullify sprite-level boxes)
    /// Use `null` value to disable a box for this frame
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub boxes: Option<HashMap<String, Option<CollisionBox>>>,
    /// Per-frame attachment point overrides. A value replaces the frame sprite's
    /// point for this frame; `null` hides the point on this frame.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub points: Option<BTreeMap<String, Option<[i32; 2]>>>,
}

/// A frame tag for game engine integration - identifies named ranges of frames.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FrameTag {
    /// Start frame index (0-based, inclusive)
    pub start: u32,
    /// End frame index (0-based, inclusive)
    pub end: u32,
    /// Whether this tag's frames should loop (overrides animation default)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub r#loop: Option<bool>,
    /// Tag-specific FPS override
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub fps: Option<u32>,
}

/// A sprite-level group translation: shift a set of regions by one offset.
///
/// Expands at resolution into a per-region `translate`, so a walk-cycle bob —
/// "move the whole upper body up one pixel" — is a single line instead of
/// re-deriving every member region's coordinates. Composes with `extends`: a
/// frame can inherit a base and shift part of it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GroupTranslate {
    /// Pixel offset `[dx, dy]` applied to each targeted region.
    pub by: [i32; 2],
    /// Region keys to shift. Omit to shift every region in the sprite.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub regions: Option<Vec<String>>,
}

/// Apply a group translation to a region map in place, composing with any
/// translation a region already carries.
pub fn apply_group_translate(
    regions: &mut indexmap::IndexMap<String, RegionDef>,
    gt: &GroupTranslate,
) {
    for (key, def) in regions.iter_mut() {
        let targeted = gt.regions.as_ref().is_none_or(|rs| rs.contains(key));
        if targeted {
            let cur = def.translate.unwrap_or([0, 0]);
            def.translate = Some([cur[0] + gt.by[0], cur[1] + gt.by[1]]);
        }
    }
}

/// A sprite definition.
///
/// A sprite uses `regions` for structured rendering, or can reference another sprite via `source`
/// with optional transforms applied. The `regions` and `source` fields are mutually exclusive.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Sprite {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub size: Option<[u32; 2]>,
    /// The sprite's palette. May be omitted (defaults to an empty Named ref)
    /// when `extends` or `source` is set, in which case the base sprite's palette is
    /// inherited; the validator flags an omitted palette on any other sprite.
    #[serde(default)]
    pub palette: PaletteRef,
    /// Remap inherited region tokens to tokens in the effective palette.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub tokens: HashMap<String, String>,
    /// Reference to another sprite by name (mutually exclusive with `regions`)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub source: Option<String>,
    /// Inherit a base sprite's regions, palette, and size, then override/add
    /// individual regions via `regions` and delete inherited ones via `remove`.
    ///
    /// Unlike `source` (which copies the base wholesale and can only apply
    /// whole-image `transform`s), `extends` merges at the region level: the
    /// base's regions are the starting map, `regions` here patch it key-by-key
    /// (replacing the whole `RegionDef` — including its `z`/`role`), and
    /// `remove` deletes inherited keys. Built for animation frame-sets where
    /// most regions are shared and only a few differ per frame.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub extends: Option<String>,
    /// Inherited region keys to delete (only meaningful with `extends`).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub remove: Option<Vec<String>>,
    /// Shift a group of regions by one offset (expands to per-region
    /// `translate`). Applied after `extends` inheritance and region merging.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub translate: Option<GroupTranslate>,
    /// Structured regions for rendering
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub regions: Option<indexmap::IndexMap<String, RegionDef>>,
    /// Transforms to apply when resolving this sprite
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub transform: Option<Vec<TransformSpec>>,
    /// Sprite metadata for game engine integration (origin, collision boxes)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub metadata: Option<SpriteMetadata>,
    /// Nine-slice region definition for scalable UI sprites
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub nine_slice: Option<NineSlice>,
    /// Per-sprite antialiasing configuration (overrides atlas/defaults)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub antialias: Option<AntialiasConfig>,
}
