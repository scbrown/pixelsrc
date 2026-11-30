//! Composition rendering functions

use image::{Rgba, RgbaImage};
use std::collections::HashMap;

use crate::models::{Composition, CompositionLayer};
use crate::registry::CompositionRegistry;
use crate::variables::VariableRegistry;

use super::blend::{blit_sprite, blit_sprite_positioned};
use super::context::RenderContext;
use super::error::{CompositionError, Warning};
use super::resolve::{resolve_blend_mode, resolve_opacity};

/// Check transformed placement against the canvas, independently of grid spacing.
fn check_canvas_bounds(
    image: &RgbaImage,
    (x, y): (i64, i64),
    (width, height): (u32, u32),
    sprite_name: &str,
    composition_name: &str,
    strict: bool,
    warnings: &mut Vec<Warning>,
) -> Result<(), CompositionError> {
    if x < 0
        || y < 0
        || x + i64::from(image.width()) > i64::from(width)
        || y + i64::from(image.height()) > i64::from(height)
    {
        let error = CompositionError::CanvasClipping {
            sprite_name: sprite_name.to_string(),
            composition_name: composition_name.to_string(),
            position: (x, y),
            sprite_size: image.dimensions(),
            canvas_size: (width, height),
        };
        if strict {
            return Err(error);
        }
        warnings.push(Warning::new(error.to_string()));
    }
    Ok(())
}

/// Transform a layer's input before placement, without mutating cached sprites
/// or nested compositions reused by other layers.
fn transform_layer_sprite<'a>(
    image: &'a RgbaImage,
    layer: &CompositionLayer,
    composition_name: &str,
    strict: bool,
    warnings: &mut Vec<Warning>,
) -> Result<std::borrow::Cow<'a, RgbaImage>, CompositionError> {
    let Some(specs) = layer.transform.as_deref().filter(|specs| !specs.is_empty()) else {
        return Ok(std::borrow::Cow::Borrowed(image));
    };
    let (image, diagnostics) =
        crate::transforms::apply_image_transform_specs(image.clone(), specs, None);
    for diagnostic in diagnostics {
        let message =
            format!("layer '{}': {}", layer.name.as_deref().unwrap_or("unnamed"), diagnostic);
        if strict {
            return Err(CompositionError::LayerTransform {
                composition_name: composition_name.to_string(),
                message,
            });
        }
        warnings.push(Warning::new(message));
    }
    Ok(std::borrow::Cow::Owned(image))
}

/// Render a composition to an RGBA image buffer.
///
/// Takes a composition and a map of sprite name -> rendered image.
/// Returns the rendered composition and any warnings generated.
///
/// # Basic Rendering (Task 2.1)
///
/// This implementation supports:
/// - Single layer rendering
/// - cell_size [1, 1] (pixel-perfect placement)
/// - Size inference from layers
///
/// # Cell Size Scaling (Task 2.3)
///
/// The `cell_size` field determines how many pixels each grid character represents:
/// - `cell_size: [4, 4]` means each character in the layer map represents a 4x4 pixel area
/// - Sprites are placed at positions calculated as `(col * cell_size[0], row * cell_size[1])`
/// - Sprite top-left aligns to cell top-left
///
/// # Size Inference
///
/// Canvas size is determined by (in order of priority):
/// 1. `composition.size` if explicitly set
/// 2. `composition.base` sprite dimensions (if base is set and found)
/// 3. Inferred from layer maps and cell_size
///
/// # Canvas clipping
///
/// Sprites may exceed cell dimensions and draw across adjacent cells without warnings.
/// Placed sprites extending beyond the canvas warn in lenient mode and fail in strict mode.
///
/// # Examples
///
/// # CSS Variable Support (CSS-9)
///
/// Layer `blend` and `opacity` properties can use CSS variable syntax:
/// ```json
/// {
///   "blend": "var(--layer-blend)",
///   "opacity": "var(--layer-opacity, 0.8)"
/// }
/// ```
///
/// Pass a `VariableRegistry` to resolve these references before rendering.
///
/// ```ignore
/// use pixelsrc::composition::render_composition;
/// use pixelsrc::models::Composition;
/// use pixelsrc::variables::VariableRegistry;
/// use std::collections::HashMap;
/// use image::RgbaImage;
///
/// let comp = Composition { /* ... */ };
/// let sprites: HashMap<String, RgbaImage> = HashMap::new();
/// let mut registry = VariableRegistry::new();
/// registry.define("--layer-opacity", "0.5");
///
/// // Lenient mode with variable registry
/// let result = render_composition(&comp, &sprites, false, Some(&registry));
/// assert!(result.is_ok());
/// let (image, warnings) = result.unwrap();
/// ```
pub fn render_composition(
    comp: &Composition,
    sprites: &HashMap<String, RgbaImage>,
    strict: bool,
    variables: Option<&VariableRegistry>,
) -> Result<(RgbaImage, Vec<Warning>), CompositionError> {
    let mut warnings = Vec::new();

    // Determine cell size (default to [1, 1])
    let cell_size = comp.cell_size.unwrap_or([1, 1]);

    // Look up base sprite if specified
    let base_sprite = if let Some(ref base_name) = comp.base {
        match sprites.get(base_name) {
            Some(img) => Some(img),
            None => {
                warnings.push(Warning::new(format!(
                    "Base sprite '{}' not found for composition '{}'",
                    base_name, comp.name
                )));
                None
            }
        }
    } else {
        None
    };

    // Determine canvas size with priority:
    // 1. Explicit size
    // 2. Base sprite dimensions
    // 3. Inferred from layers + cell_size
    let (width, height) = if let Some([w, h]) = comp.size {
        (w, h)
    } else if let Some(base_img) = base_sprite {
        // Infer from base sprite dimensions
        (base_img.width(), base_img.height())
    } else {
        // Infer from layers
        let (inferred_w, inferred_h) =
            infer_size_with_positioned_layers(&comp.layers, cell_size, sprites);
        if inferred_w == 0 || inferred_h == 0 {
            warnings.push(Warning::new(format!(
                "Could not infer size for composition '{}', using 1x1",
                comp.name
            )));
            (1, 1)
        } else {
            (inferred_w, inferred_h)
        }
    };

    // Validate size is divisible by cell_size (only meaningful when cell_size > [1,1])
    if comp.layers.iter().any(|l| l.map.is_some()) && (cell_size[0] > 1 || cell_size[1] > 1) {
        let width_divisible = width % cell_size[0] == 0;
        let height_divisible = height % cell_size[1] == 0;

        if !width_divisible || !height_divisible {
            if strict {
                return Err(CompositionError::SizeNotDivisible {
                    size: (width, height),
                    cell_size: (cell_size[0], cell_size[1]),
                    composition_name: comp.name.clone(),
                });
            } else {
                warnings.push(Warning::new(format!(
                    "Size ({}x{}) is not divisible by cell_size ({}x{}) in composition '{}'",
                    width, height, cell_size[0], cell_size[1], comp.name
                )));
            }
        }
    }

    // Calculate expected grid dimensions for map validation
    let expected_cols = width.checked_div(cell_size[0]).unwrap_or(width);
    let expected_rows = height.checked_div(cell_size[1]).unwrap_or(height);

    // Create canvas (transparent by default)
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));

    // Render base sprite first if present
    if let Some(base_img) = base_sprite {
        blit_sprite(&mut canvas, base_img, 0, 0);
    }

    // Render each layer (bottom to top)
    for layer in &comp.layers {
        // Parse layer blend mode and opacity with CSS variable resolution (ATF-10, CSS-9)
        let (blend_mode, blend_warning) = resolve_blend_mode(layer.blend.as_deref(), variables);
        if let Some(w) = blend_warning {
            warnings.push(w);
        }

        let (opacity, opacity_warning) = resolve_opacity(layer.opacity.as_ref(), variables);
        if let Some(w) = opacity_warning {
            warnings.push(w);
        }

        let direct_map = vec!["\0".to_string()];
        if let Some(map) =
            if layer.sprite.is_some() { Some(&direct_map) } else { layer.map.as_ref() }
        {
            // Validate map dimensions match expected grid (only when cell_size > [1,1])
            if layer.sprite.is_none() && (cell_size[0] > 1 || cell_size[1] > 1) {
                let actual_rows = map.len();
                let actual_cols = map.iter().map(|r| r.chars().count()).max().unwrap_or(0);

                if actual_rows != expected_rows as usize || actual_cols != expected_cols as usize {
                    if strict {
                        return Err(CompositionError::MapDimensionMismatch {
                            layer_name: layer.name.clone(),
                            actual_dimensions: (actual_cols, actual_rows),
                            expected_dimensions: (expected_cols, expected_rows),
                            composition_name: comp.name.clone(),
                        });
                    } else {
                        let layer_desc = layer
                            .name
                            .as_ref()
                            .map(|n| format!("layer '{}'", n))
                            .unwrap_or_else(|| "unnamed layer".to_string());
                        warnings.push(Warning::new(format!(
                            "Map dimensions ({}x{}) don't match expected grid size ({}x{}) for {} in composition '{}'",
                            actual_cols, actual_rows, expected_cols, expected_rows, layer_desc, comp.name
                        )));
                    }
                }
            }

            for (row_idx, row) in map.iter().enumerate() {
                for (col_idx, char_key) in row.chars().enumerate() {
                    let key = char_key.to_string();

                    // Look up sprite name from sprites map
                    let sprite_name = match layer
                        .sprite
                        .as_ref()
                        .map(Some)
                        .or_else(|| comp.sprites.get(&key).map(|s| s.as_ref()))
                    {
                        Some(Some(name)) => name,
                        Some(None) => continue, // null means transparent/skip
                        None => {
                            warnings.push(Warning::new(format!(
                                "Unknown sprite key '{}' in composition '{}'",
                                key, comp.name
                            )));
                            continue;
                        }
                    };

                    // Get the rendered sprite image
                    let sprite_image = match sprites.get(sprite_name) {
                        Some(img) => img,
                        None => {
                            warnings.push(Warning::new(format!(
                                "Sprite '{}' not found for composition '{}'",
                                sprite_name, comp.name
                            )));
                            continue;
                        }
                    };

                    let sprite_image = transform_layer_sprite(
                        sprite_image,
                        layer,
                        &comp.name,
                        strict,
                        &mut warnings,
                    )?;

                    // Calculate position
                    let x = (col_idx as u32) * cell_size[0];
                    let y = (row_idx as u32) * cell_size[1];

                    check_canvas_bounds(
                        &sprite_image,
                        (i64::from(x) + i64::from(layer.x), i64::from(y) + i64::from(layer.y)),
                        (width, height),
                        sprite_name,
                        &comp.name,
                        strict,
                        &mut warnings,
                    )?;
                    blit_sprite_positioned(
                        &mut canvas,
                        &sprite_image,
                        i64::from(x) + i64::from(layer.x),
                        i64::from(y) + i64::from(layer.y),
                        blend_mode,
                        opacity,
                    );
                }
            }
        }
    }

    Ok((canvas, warnings))
}

/// Render a composition with support for nested composition references (NC-4).
///
/// This function extends `render_composition` to support compositions that reference
/// other compositions in their sprite maps. When a sprite name is not found in the
/// `sprites` HashMap, the function checks the `composition_registry` for a composition
/// with that name and recursively renders it.
///
/// # Cycle Detection
/// The function uses `RenderContext` to track which compositions are currently being
/// rendered. If a composition attempts to reference itself (directly or indirectly),
/// a `CycleDetected` error is returned.
///
/// # Caching
/// Rendered compositions are cached in the `RenderContext`. When the same composition
/// is referenced multiple times, the cached result is reused.
pub fn render_composition_nested(
    comp: &Composition,
    sprites: &HashMap<String, RgbaImage>,
    composition_registry: Option<&CompositionRegistry>,
    ctx: &mut RenderContext,
    strict: bool,
    variables: Option<&VariableRegistry>,
) -> Result<(RgbaImage, Vec<Warning>), CompositionError> {
    // Push this composition onto the render stack for cycle detection
    ctx.push(&comp.name)?;

    let result =
        render_composition_inner(comp, sprites, composition_registry, ctx, strict, variables);

    // Pop from render stack when done
    ctx.pop();

    result
}

/// Internal implementation of nested composition rendering.
fn render_composition_inner(
    comp: &Composition,
    sprites: &HashMap<String, RgbaImage>,
    composition_registry: Option<&CompositionRegistry>,
    ctx: &mut RenderContext,
    strict: bool,
    variables: Option<&VariableRegistry>,
) -> Result<(RgbaImage, Vec<Warning>), CompositionError> {
    let mut warnings = Vec::new();

    // Determine cell size (default to [1, 1])
    let cell_size = comp.cell_size.unwrap_or([1, 1]);

    // Look up base sprite/composition if specified (NC-4: supports nested compositions)
    let base_image: Option<std::borrow::Cow<'_, RgbaImage>> = if let Some(ref base_name) = comp.base
    {
        if let Some(img) = sprites.get(base_name) {
            Some(std::borrow::Cow::Borrowed(img))
        } else if let Some(reg) = composition_registry {
            if let Some(nested_comp) = reg.get(base_name) {
                if let Some(cached) = ctx.get_cached(base_name) {
                    Some(std::borrow::Cow::Owned(cached.clone()))
                } else {
                    let (rendered, nested_warnings) = render_composition_nested(
                        nested_comp,
                        sprites,
                        composition_registry,
                        ctx,
                        strict,
                        variables,
                    )?;
                    warnings.extend(nested_warnings);
                    ctx.cache(base_name.to_string(), rendered.clone());
                    Some(std::borrow::Cow::Owned(rendered))
                }
            } else {
                warnings.push(Warning::new(format!(
                    "Base '{}' not found for composition '{}'",
                    base_name, comp.name
                )));
                None
            }
        } else {
            warnings.push(Warning::new(format!(
                "Base sprite '{}' not found for composition '{}'",
                base_name, comp.name
            )));
            None
        }
    } else {
        None
    };

    // Determine canvas size
    let (width, height) = if let Some([w, h]) = comp.size {
        (w, h)
    } else if let Some(ref base_img) = base_image {
        (base_img.width(), base_img.height())
    } else {
        let (w, h) = infer_size_with_positioned_layers(&comp.layers, cell_size, sprites);
        if w == 0 || h == 0 {
            (1, 1)
        } else {
            (w, h)
        }
    };

    // Create canvas
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));

    // Render base first
    if let Some(ref base_img) = base_image {
        blit_sprite(&mut canvas, base_img, 0, 0);
    }

    // Render each layer
    for layer in &comp.layers {
        let (blend_mode, blend_warning) = resolve_blend_mode(layer.blend.as_deref(), variables);
        if let Some(w) = blend_warning {
            warnings.push(w);
        }

        let (opacity, opacity_warning) = resolve_opacity(layer.opacity.as_ref(), variables);
        if let Some(w) = opacity_warning {
            warnings.push(w);
        }

        let direct_map = vec!["\0".to_string()];
        if let Some(map) =
            if layer.sprite.is_some() { Some(&direct_map) } else { layer.map.as_ref() }
        {
            for (row_idx, row) in map.iter().enumerate() {
                for (col_idx, char_key) in row.chars().enumerate() {
                    let key = char_key.to_string();

                    let sprite_name = match layer
                        .sprite
                        .as_ref()
                        .map(Some)
                        .or_else(|| comp.sprites.get(&key).map(|s| s.as_ref()))
                    {
                        Some(Some(name)) => name,
                        Some(None) => continue,
                        None => {
                            warnings.push(Warning::new(format!(
                                "Unknown sprite key '{}' in composition '{}'",
                                key, comp.name
                            )));
                            continue;
                        }
                    };

                    // Get sprite/composition image (NC-4: check compositions too)
                    let sprite_image: std::borrow::Cow<'_, RgbaImage> =
                        if let Some(img) = sprites.get(sprite_name) {
                            std::borrow::Cow::Borrowed(img)
                        } else if let Some(reg) = composition_registry {
                            if let Some(nested_comp) = reg.get(sprite_name) {
                                if let Some(cached) = ctx.get_cached(sprite_name) {
                                    std::borrow::Cow::Owned(cached.clone())
                                } else {
                                    let (rendered, nested_warnings) = render_composition_nested(
                                        nested_comp,
                                        sprites,
                                        composition_registry,
                                        ctx,
                                        strict,
                                        variables,
                                    )?;
                                    warnings.extend(nested_warnings);
                                    ctx.cache(sprite_name.to_string(), rendered.clone());
                                    std::borrow::Cow::Owned(rendered)
                                }
                            } else {
                                warnings.push(Warning::new(format!(
                                    "Sprite '{}' not found for composition '{}'",
                                    sprite_name, comp.name
                                )));
                                continue;
                            }
                        } else {
                            warnings.push(Warning::new(format!(
                                "Sprite '{}' not found for composition '{}'",
                                sprite_name, comp.name
                            )));
                            continue;
                        };

                    let sprite_image = transform_layer_sprite(
                        &sprite_image,
                        layer,
                        &comp.name,
                        strict,
                        &mut warnings,
                    )?;

                    let x = (col_idx as u32) * cell_size[0];
                    let y = (row_idx as u32) * cell_size[1];

                    check_canvas_bounds(
                        &sprite_image,
                        (i64::from(x) + i64::from(layer.x), i64::from(y) + i64::from(layer.y)),
                        (width, height),
                        sprite_name,
                        &comp.name,
                        strict,
                        &mut warnings,
                    )?;
                    blit_sprite_positioned(
                        &mut canvas,
                        &sprite_image,
                        i64::from(x) + i64::from(layer.x),
                        i64::from(y) + i64::from(layer.y),
                        blend_mode,
                        opacity,
                    );
                }
            }
        }
    }

    Ok((canvas, warnings))
}

/// Infer canvas size from layer maps and cell size
pub(crate) fn infer_size_from_layers(
    layers: &[crate::models::CompositionLayer],
    cell_size: [u32; 2],
) -> (u32, u32) {
    let mut max_cols = 0u32;
    let mut max_rows = 0u32;

    for layer in layers {
        if let Some(ref map) = layer.map {
            let rows = map.len() as u32;
            let cols = map.iter().map(|r| r.chars().count() as u32).max().unwrap_or(0);
            max_rows = max_rows.max(rows);
            max_cols = max_cols.max(cols);
        }
    }

    (max_cols * cell_size[0], max_rows * cell_size[1])
}

fn infer_size_with_positioned_layers(
    layers: &[CompositionLayer],
    cell_size: [u32; 2],
    sprites: &HashMap<String, RgbaImage>,
) -> (u32, u32) {
    let (mut width, mut height) = infer_size_from_layers(layers, cell_size);
    for layer in layers {
        if let Some(image) = layer.sprite.as_ref().and_then(|name| sprites.get(name)) {
            width = width.max((i64::from(layer.x) + i64::from(image.width())).max(0) as u32);
            height = height.max((i64::from(layer.y) + i64::from(image.height())).max(0) as u32);
        }
    }
    (width, height)
}
