//! Spritesheets and previews of the project's animations.

use crate::animated_output::{encode, AnimationFormat};
use crate::build::project_registry::ProjectRegistry;
use crate::build::result::Built;
use crate::build::{BuildContext, BuildTarget};
use crate::config::SheetLayout;
use crate::models::{Animation, Palette, Sprite, TtpObject};
use crate::output::scale_image;
use crate::registry::{CompositionRegistry, PaletteRegistry, SpriteRegistry};
use crate::renderer::render_resolved;
use crate::resolve_imports::ImportResolver;
use crate::scene::{render_named, Scene};
use image::RgbaImage;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Frames per second at which keyframes are sampled, as in `pxl render`.
const KEYFRAME_FPS: u32 = 10;

/// The images of an animation and how long each one is shown.
struct Frames {
    images: Vec<RgbaImage>,
    durations: Vec<u32>,
}

/// Write the spritesheet of every animation in the sources of the target.
pub(crate) fn build_sheets(ctx: &BuildContext, target: &BuildTarget) -> Result<Built, String> {
    let layout = ctx.config().animations.sheet_layout;
    let mut warnings = Vec::new();
    if target.sources.is_empty() {
        warnings.push(format!(
            "[animations] sources match no files: {}",
            ctx.config().animations.sources.join(", ")
        ));
    }
    if ctx.config().defaults.antialias.enabled {
        warnings.push(format!(
            "defaults.antialias has no effect on the sheet of '{}': pxl build does not antialias",
            target.name
        ));
    }
    build(ctx, target, ctx.default_scale(), warnings, |_, frames, output| {
        let columns = match layout {
            SheetLayout::Horizontal => None,
            SheetLayout::Vertical => Some(1),
            SheetLayout::Grid => Some((frames.images.len() as f64).sqrt().ceil() as u32),
        };
        crate::spritesheet::render_spritesheet(&frames.images, columns)
            .save(output)
            .map_err(|e| e.to_string())
    })
}

/// Write the animated preview of every animation in the sources of the target.
pub(crate) fn build_previews(ctx: &BuildContext, target: &BuildTarget) -> Result<Built, String> {
    let format = match target.output.extension().and_then(|e| e.to_str()) {
        Some("webp") => AnimationFormat::Webp,
        Some("png") => AnimationFormat::Apng,
        _ => AnimationFormat::Gif,
    };
    let scale = ctx.config().animations.preview_scale;
    let mut built = build(ctx, target, scale, Vec::new(), |animation, frames, output| {
        let bytes = encode(&frames.images, &frames.durations, animation.loops(), format)
            .map_err(|e| e.to_string())?;
        std::fs::write(output, bytes).map_err(|e| e.to_string())
    })?;
    // The sheet of the same animation has already reported them.
    built.warnings.clear();
    Ok(built)
}

fn build(
    ctx: &BuildContext,
    target: &BuildTarget,
    scale: u32,
    mut warnings: Vec<String>,
    write: impl Fn(&Animation, &Frames, &Path) -> Result<(), String>,
) -> Result<Built, String> {
    let scale = u8::try_from(scale)
        .ok()
        .filter(|scale| *scale > 0)
        .ok_or("The scale of an animation must be 1..=255")?;
    let project = load_project(ctx)?;

    let mut animations: BTreeMap<String, (Animation, Frames)> = BTreeMap::new();
    for source in &target.sources {
        let (scene, found) = load_source(ctx, source, project.as_ref())?;
        if found.is_empty() {
            warnings.push(format!("{} has no animation, so it has no sheet", source.display()));
        }
        for animation in found {
            let context = format!("animation '{}' in {}", animation.name, source.display());
            let mut problems = Vec::new();
            let frames = draw(&animation, &scene, scale, ctx.is_strict(), &mut problems)
                .map_err(|e| format!("{context}: {e}"))?;
            warnings.extend(problems.into_iter().map(|problem| format!("{context}: {problem}")));
            if animations.contains_key(&animation.name) {
                warnings.push(format!(
                    "Target '{}' has two animations named '{}', using the last one",
                    target.name, animation.name
                ));
            }
            animations.insert(animation.name.clone(), (animation, frames));
        }
    }
    if ctx.is_strict() && !warnings.is_empty() {
        return Err(warnings.join("; "));
    }

    let mut outputs = Vec::new();
    let single = animations.len() == 1;
    for (name, (animation, frames)) in &animations {
        let output = if single { target.output.clone() } else { output_of(target, name)? };
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        write(animation, frames, &output)
            .map_err(|e| format!("animation '{}': {}: {}", name, output.display(), e))?;
        outputs.push(output);
    }
    Ok(Built { outputs, warnings })
}

/// Where one of several animations of a target goes: `hero.png` becomes `hero/walk.png`.
fn output_of(target: &BuildTarget, animation: &str) -> Result<PathBuf, String> {
    if animation.is_empty() || animation.starts_with('.') || animation.contains(['/', '\\']) {
        return Err(format!("animation '{animation}': the name cannot be used for a file"));
    }
    let file = target.output.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    let ending = file.strip_prefix(target.name.as_str()).unwrap_or(".png");
    Ok(target.output.with_file_name(&target.name).join(format!("{animation}{ending}")))
}

/// Everything that the project defines, for frames from other files.
fn load_project(ctx: &BuildContext) -> Result<Option<ProjectRegistry>, String> {
    let Some(src_dir) = ctx.src_dir_if_exists() else { return Ok(None) };
    let config = ctx.config();
    let mut project = ProjectRegistry::new(config.project.name.clone(), src_dir);
    // Not strict: animation files may define palettes and sprites of the same name,
    // because the definitions in its own file always come first for an animation.
    project.load_all(false).map_err(|e| e.to_string())?;
    project
        .load_dependencies(&config.dependencies, ctx.project_root(), false)
        .map_err(|e| e.to_string())?;
    Ok(Some(project))
}

/// The animations of a file, and a scene to draw them in.
fn load_source(
    ctx: &BuildContext,
    source: &Path,
    project: Option<&ProjectRegistry>,
) -> Result<(Scene, Vec<Animation>), String> {
    let file = std::fs::File::open(source)
        .map_err(|e| format!("Failed to open {}: {}", source.display(), e))?;
    let objects = crate::parser::parse_stream(std::io::BufReader::new(file)).objects;

    let (mut palettes, mut sprites, mut compositions) = match project {
        Some(p) => (p.palettes.clone(), p.sprites.clone(), p.compositions.clone()),
        None => (PaletteRegistry::new(), SpriteRegistry::new(), CompositionRegistry::new()),
    };

    let mut imports = Vec::new();
    let mut local_names = HashSet::new();
    for object in &objects {
        match object {
            TtpObject::Import(import) => imports.push(import.clone()),
            TtpObject::Palette(Palette { name, .. }) | TtpObject::Sprite(Sprite { name, .. }) => {
                local_names.insert(name.clone());
            }
            _ => {}
        }
    }
    if !imports.is_empty() {
        let base_dir = source.parent().unwrap_or(Path::new("."));
        let mut resolver = ImportResolver::new(ctx.src_dir_if_exists(), ctx.is_strict());
        resolver.mark_visited(source);
        let imported = resolver
            .resolve_all(&imports, base_dir, &local_names)
            .map_err(|e| format!("Import resolution error in {}: {}", source.display(), e))?;
        imported.palettes.into_iter().for_each(|p| palettes.register(p));
        imported.sprites.into_iter().for_each(|s| sprites.define_sprite(s));
        imported.variants.into_iter().for_each(|v| sprites.define_variant(v));
        imported.compositions.into_iter().for_each(|c| compositions.register(c));
    }

    let mut animations = Vec::new();
    for object in objects {
        match object {
            TtpObject::Palette(p) => palettes.register(p),
            TtpObject::Sprite(s) => sprites.define_sprite(s),
            TtpObject::Variant(v) => sprites.define_variant(v),
            TtpObject::Composition(c) => compositions.register(c),
            TtpObject::Animation(a) => animations.push(a),
            _ => {}
        }
    }
    let compositions = compositions.iter().map(|(n, c)| (n.clone(), c.clone())).collect();
    Ok((Scene::from_registries(palettes, sprites, compositions), animations))
}

/// Draw a frame array, keyframes or a palette cycle, with its attachments.
fn draw(
    animation: &Animation,
    scene: &Scene,
    scale: u8,
    strict: bool,
    warnings: &mut Vec<String>,
) -> Result<Frames, String> {
    let (mut images, durations) = if animation.keyframes.is_some() {
        let timeline = crate::keyframes::Timeline::new(animation)?;
        timeline.render(KEYFRAME_FPS, |name, pose| {
            draw_sprite(scene, name, strict, warnings, |resolved| {
                crate::keyframes::apply_pose(resolved, pose)
            })
        })?
    } else if animation.has_palette_cycle() && animation.frames.len() == 1 {
        let name = &animation.frames[0];
        let sprite =
            scene.sprites().get_sprite(name).ok_or_else(|| format!("sprite '{name}' not found"))?;
        let palette = scene.palettes().resolve(sprite, strict).map_err(|e| e.to_string())?;
        warnings.extend(palette.warning.map(|warning| warning.message));
        let (images, problems) =
            crate::palette_cycle::generate_cycle_frames(sprite, &palette.palette.colors, animation);
        warnings.extend(problems);
        let duration = crate::palette_cycle::get_cycle_duration(animation);
        let durations = vec![duration; images.len()];
        (images, durations)
    } else {
        let durations = animation
            .frame_durations_ms()?
            .unwrap_or_else(|| vec![animation.duration_ms(); animation.frames.len()]);
        let mut images = Vec::new();
        for name in &animation.frames {
            let image = render_named(scene, name, warnings)
                .ok_or_else(|| format!("cannot draw frame '{name}': {}", warnings.join("; ")))?;
            images.push(image);
        }
        (images, durations)
    };
    if images.is_empty() {
        return Err("it has no frames".to_string());
    }

    images = images.into_iter().map(|image| scale_image(image, scale)).collect();
    crate::attachments::apply(&mut images, animation.attachments(), scale, |name| {
        draw_sprite(scene, name, strict, warnings, |_| Ok(()))
            .map(|image| scale_image(image, scale))
    })?;
    warnings.dedup();
    Ok(Frames { images, durations })
}

fn draw_sprite(
    scene: &Scene,
    name: &str,
    strict: bool,
    warnings: &mut Vec<String>,
    pose: impl FnOnce(&mut crate::registry::ResolvedSprite) -> Result<(), String>,
) -> Result<RgbaImage, String> {
    if !scene.sprites().contains(name) {
        return Err(format!("sprite '{name}' not found"));
    }
    let mut resolved =
        scene.sprites().resolve(name, scene.palettes(), strict).map_err(|e| e.to_string())?;
    pose(&mut resolved)?;
    warnings.extend(resolved.warnings.iter().map(|w| format!("sprite '{name}': {}", w.message)));
    let (image, problems) = render_resolved(&resolved);
    warnings.extend(problems.iter().map(|w| format!("sprite '{name}': {}", w.message)));
    Ok(image)
}
