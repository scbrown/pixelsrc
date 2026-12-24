//! The sprites and variants that go into an atlas.
//!
//! `pxl build` and `pxl render --format atlas` both pack what this module draws, so
//! a frame always holds the pixels that `pxl render --sprite` gives for its name.

use crate::atlas::{checked_points, AtlasBox, SpriteInput};
use crate::models::{SpriteMetadata, TransformSpec};
use crate::registry::{PaletteRegistry, SpriteRegistry};
use std::collections::HashSet;

/// A sprite or variant that is ready to be packed.
pub(crate) struct AtlasSprite {
    pub input: SpriteInput,
    /// Size in pixels before scaling
    pub canvas: (u32, u32),
    /// Problems found while drawing; the caller decides whether they are errors
    pub warnings: Vec<String>,
}

/// Draw the sprite or variant `name` at its real size, times `scale`.
///
/// Everything it inherits through `source`, `extends` or `base` is resolved, and
/// its transforms are applied. `frame_name` is its name in the atlas.
pub(crate) fn draw(
    name: &str,
    frame_name: String,
    sprites: &SpriteRegistry,
    palettes: &PaletteRegistry,
    scale: u32,
    strict: bool,
) -> Result<AtlasSprite, String> {
    let resolved = sprites.resolve(name, palettes, strict).map_err(|e| e.to_string())?;
    let mut warnings: Vec<String> = resolved.warnings.iter().map(|w| w.message.clone()).collect();
    let (mut image, render_warnings) = crate::renderer::render_resolved(&resolved);
    warnings.extend(render_warnings.into_iter().map(|w| w.message));

    if let Some(specs) = transforms_of(name, sprites) {
        let (transformed, transform_warnings) =
            crate::transforms::apply_image_transform_specs(image, specs, Some(&resolved.palette));
        image = transformed;
        warnings.extend(transform_warnings);
    }

    let canvas = image.dimensions();
    if scale > 1 {
        image = image::imageops::resize(
            &image,
            canvas.0 * scale,
            canvas.1 * scale,
            image::imageops::FilterType::Nearest,
        );
    }

    let metadata = metadata_of(name, sprites);
    let boxes = metadata.and_then(|m| m.boxes.as_ref()).map(|boxes| {
        boxes
            .iter()
            .map(|(name, b)| (name.clone(), AtlasBox { x: b.x, y: b.y, w: b.w, h: b.h }))
            .collect()
    });
    let points = metadata
        .and_then(|m| m.points.as_ref())
        .map(|points| checked_points(points, canvas, scale))
        .transpose()?;
    let origin = metadata.and_then(|m| m.origin);
    let input = SpriteInput { name: frame_name, image, origin, boxes, points };
    Ok(AtlasSprite { input, canvas, warnings })
}

fn transforms_of<'a>(name: &str, sprites: &'a SpriteRegistry) -> Option<&'a [TransformSpec]> {
    match sprites.get_sprite(name) {
        Some(sprite) => sprite.transform.as_deref(),
        None => sprites.get_variant(name)?.transform.as_deref(),
    }
}

/// The metadata of a sprite, or for a variant that of the sprite it recolors.
///
/// A variant cannot declare metadata. It has the shape of its base, so the origin,
/// boxes and points of the base fit it too, unless a transform moves the pixels.
pub(crate) fn metadata_of<'a>(
    name: &str,
    sprites: &'a SpriteRegistry,
) -> Option<&'a SpriteMetadata> {
    if let Some(sprite) = sprites.get_sprite(name) {
        return sprite.metadata.as_ref();
    }
    let mut variant = sprites.get_variant(name)?;
    let mut visited = HashSet::new();
    while variant.transform.is_none() && visited.insert(&variant.name) {
        if let Some(sprite) = sprites.get_sprite(&variant.base) {
            return sprite.metadata.as_ref().filter(|_| sprite.transform.is_none());
        }
        variant = sprites.get_variant(&variant.base)?;
    }
    None
}
