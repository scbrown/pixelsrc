//! Shared parsed sources for named image targets.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::build::{BuildContext, BuildTarget};
use crate::models::TtpObject;
use crate::registry::{PaletteRegistry, SpriteRegistry};

pub(crate) fn load(targets: &[&BuildTarget], strict: bool) -> Result<Vec<TtpObject>, String> {
    let mut seen = HashSet::new();
    let mut objects = Vec::new();
    for target in targets {
        for source in &target.sources {
            if !seen.insert(source) {
                continue;
            }
            let file = std::fs::File::open(source).map_err(|e| e.to_string())?;
            let parsed = crate::parser::parse_stream(std::io::BufReader::new(file));
            if strict && !parsed.warnings.is_empty() {
                return Err(format!("{}: {:?}", source.display(), parsed.warnings));
            }
            objects.extend(parsed.objects);
        }
    }
    Ok(objects)
}

pub(crate) fn options(ctx: &BuildContext, target: &BuildTarget) -> String {
    serde_json::to_string(
        &ctx.config().images[target.name.parse::<usize>().expect("image target index")],
    )
    .expect("image config is serializable")
}

pub(crate) fn render(
    ctx: &BuildContext,
    target: &BuildTarget,
    objects: &[TtpObject],
) -> Result<Vec<PathBuf>, String> {
    let config = &ctx.config().images[target.name.parse::<usize>().map_err(|e| e.to_string())?];
    let build = || -> Result<Vec<PathBuf>, String> {
        let mut objects = objects.to_vec();
        crate::render_options::RenderOptions { palette: config.palette.clone() }
            .apply(&mut objects)?;
        let mut palettes = PaletteRegistry::new();
        let mut registry = SpriteRegistry::new();
        let mut sprites = HashMap::new();
        let mut compositions = HashMap::new();
        for object in objects {
            match object {
                TtpObject::Palette(p) => palettes.register(p),
                TtpObject::Sprite(s) => {
                    sprites.insert(s.name.clone(), s.clone());
                    registry.register_sprite(s);
                }
                TtpObject::Variant(v) => registry.register_variant(v),
                TtpObject::Composition(c) => {
                    compositions.insert(c.name.clone(), c);
                }
                _ => {}
            }
        }
        let image = if let Some(name) = &config.composition {
            let comp =
                compositions.get(name).ok_or_else(|| format!("Unknown composition '{name}'"))?;
            crate::cli::render::render_composition_to_image(
                comp,
                &compositions,
                &sprites,
                &registry,
                &palettes,
                &ctx.src_dir(),
                &mut HashSet::new(),
                &mut Vec::new(),
                ctx.is_strict(),
            )
            .map_err(|_| format!("Failed to render composition '{name}'"))?
        } else {
            let name = config.sprite.as_deref().ok_or("Missing sprite or composition")?;
            let resolved =
                registry.resolve(name, &palettes, ctx.is_strict()).map_err(|e| e.to_string())?;
            let (mut image, _) = crate::renderer::render_resolved(&resolved);
            if let Some(specs) = sprites.get(name).and_then(|s| s.transform.as_deref()) {
                image = crate::transforms::apply_image_transform_specs(
                    image,
                    specs,
                    Some(&resolved.palette),
                )
                .0;
            }
            image
        };
        let scale = u32::try_from(config.scale).ok().filter(|s| *s > 0).ok_or("Invalid scale")?;
        let width = image.width().checked_mul(scale).ok_or("Scaled width overflow")?;
        let height = image.height().checked_mul(scale).ok_or("Scaled height overflow")?;
        let image =
            image::imageops::resize(&image, width, height, image::imageops::FilterType::Nearest);
        image
            .save_with_format(&target.output, image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        Ok(vec![target.output.clone()])
    };
    build().map_err(|e| format!("{}: {e}", config.label()))
}
