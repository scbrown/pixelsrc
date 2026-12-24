//! Shared in-memory rendering for embedded APIs.
use crate::composition::{render_composition, RenderContext};
use crate::models::{Composition, Sprite, TtpObject};
#[cfg(feature = "wasm")]
use crate::parser::parse_stream;
use crate::registry::{PaletteRegistry, SpriteRegistry};
use crate::renderer::render_resolved;
use image::RgbaImage;
use std::collections::HashMap;
#[cfg(feature = "wasm")]
use std::io::Cursor;

/// Everything a stream defines, indexed for rendering by name.
pub(crate) struct Scene {
    palettes: PaletteRegistry,
    registry: SpriteRegistry,
    sprites: HashMap<String, Sprite>,
    compositions: HashMap<String, Composition>,
    /// Sprites, variants and compositions in definition order.
    #[cfg_attr(not(feature = "wasm"), allow(dead_code))]
    // Only the WASM API lists renderables.
    pub(crate) names: Vec<(&'static str, String)>,
    pub(crate) warnings: Vec<String>,
}

impl Scene {
    /// A scene with everything that the given registries hold.
    pub(crate) fn from_registries(
        palettes: PaletteRegistry,
        registry: SpriteRegistry,
        compositions: HashMap<String, Composition>,
    ) -> Self {
        let sprites = registry.sprites().map(|(n, s)| (n.clone(), s.clone())).collect();
        Self { palettes, registry, sprites, compositions, names: Vec::new(), warnings: Vec::new() }
    }

    pub(crate) fn palettes(&self) -> &PaletteRegistry {
        &self.palettes
    }

    pub(crate) fn sprites(&self) -> &SpriteRegistry {
        &self.registry
    }
}

#[cfg(feature = "wasm")]
pub(crate) fn load_scene(jsonl: &str) -> Scene {
    let parsed = parse_stream(Cursor::new(jsonl));
    let warnings =
        parsed.warnings.iter().map(|w| format!("line {}: {}", w.line, w.message)).collect();
    prepare_scene(parsed.objects, warnings)
}

pub(crate) fn prepare_scene(objects: Vec<TtpObject>, warnings: Vec<String>) -> Scene {
    let mut scene = Scene {
        palettes: PaletteRegistry::new(),
        registry: SpriteRegistry::new(),
        sprites: HashMap::new(),
        compositions: HashMap::new(),
        names: Vec::new(),
        warnings,
    };
    for obj in objects {
        match obj {
            TtpObject::Palette(p) => scene.palettes.register(p),
            TtpObject::Sprite(s) => {
                scene.names.push(("sprite", s.name.clone()));
                scene.registry.register_sprite(s.clone());
                scene.sprites.insert(s.name.clone(), s);
            }
            TtpObject::Variant(v) => {
                scene.names.push(("variant", v.name.clone()));
                scene.registry.register_variant(v);
            }
            TtpObject::Composition(c) => {
                scene.names.push(("composition", c.name.clone()));
                scene.compositions.insert(c.name.clone(), c);
            }
            _ => {}
        }
    }
    scene
}

/// Render one sprite or variant, applying a derived sprite's image transforms.
fn render_sprite_named(scene: &Scene, name: &str, warnings: &mut Vec<String>) -> Option<RgbaImage> {
    let resolved = match scene.registry.resolve(name, &scene.palettes, false) {
        Ok(r) => r,
        Err(e) => {
            warnings.push(format!("sprite '{}': {}", name, e));
            return None;
        }
    };
    for w in &resolved.warnings {
        warnings.push(format!("sprite '{}': {}", name, w.message));
    }
    let (mut image, render_warnings) = render_resolved(&resolved);
    for w in render_warnings {
        warnings.push(format!("sprite '{}': {}", name, w.message));
    }
    if let Some(specs) = scene.sprites.get(name).and_then(|s| s.transform.as_deref()) {
        let (transformed, tw) =
            crate::transforms::apply_image_transform_specs(image, specs, Some(&resolved.palette));
        image = transformed;
        for w in tw {
            warnings.push(format!("sprite '{}': {}", name, w));
        }
    }
    Some(image)
}

/// Render a composition, sprite or variant by name. Compositions take precedence.
pub(crate) fn render_named(
    scene: &Scene,
    name: &str,
    warnings: &mut Vec<String>,
) -> Option<RgbaImage> {
    render_named_with_context(scene, name, warnings, &mut RenderContext::new())
}

fn render_named_with_context(
    scene: &Scene,
    name: &str,
    warnings: &mut Vec<String>,
    context: &mut RenderContext,
) -> Option<RgbaImage> {
    let Some(comp) = scene.compositions.get(name) else {
        if scene.registry.contains(name) {
            return render_sprite_named(scene, name, warnings);
        }
        warnings.push(format!("No sprite, variant or composition named '{}'", name));
        return None;
    };
    if let Some(image) = context.get_cached(name) {
        return Some(image.clone());
    }
    if let Err(error) = context.push(name) {
        warnings.push(error.to_string());
        return None;
    }
    let result = {
        let mut rendered: HashMap<String, RgbaImage> = HashMap::new();
        let wanted = comp
            .base
            .iter()
            .chain(comp.sprites.values().flatten())
            .chain(comp.layers.iter().filter_map(|l| l.sprite.as_ref()));
        for sprite_name in wanted {
            if rendered.contains_key(sprite_name) {
                continue;
            }
            let image = if scene.compositions.contains_key(sprite_name) {
                render_named_with_context(scene, sprite_name, warnings, context)
            } else {
                render_sprite_named(scene, sprite_name, warnings)
            };
            if let Some(image) = image {
                rendered.insert(sprite_name.clone(), image);
            }
        }
        match render_composition(comp, &rendered, false, None) {
            Ok((image, comp_warnings)) => {
                for w in comp_warnings {
                    warnings.push(format!("composition '{}': {}", name, w.message));
                }
                Some(image)
            }
            Err(e) => {
                warnings.push(format!("composition '{}': {}", name, e));
                None
            }
        }
    };
    context.pop();
    if let Some(image) = &result {
        context.cache(name.to_string(), image.clone());
    }
    result
}

#[cfg(feature = "wasm")]
pub(crate) fn encode_png(image: &RgbaImage) -> Vec<u8> {
    use image::ImageEncoder;
    let mut png_data = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png_data)
        .write_image(image.as_raw(), image.width(), image.height(), image::ColorType::Rgba8)
        .ok();
    png_data
}
