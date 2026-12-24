//! Render command implementation and helpers

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::antialias::{AAAlgorithm, AnchorMode, AntialiasConfig};
use crate::atlas::{add_animation_to_atlas, pack_atlas, AtlasBox, AtlasConfig, SpriteInput};
use crate::build::project_registry::ProjectRegistry;
use crate::composition::{render_composition, RenderContext};
use crate::config::loader::{find_config_from, load_config};
use crate::gif::{render_gif, render_gif_with_durations};
use crate::include::{is_include_ref, parse_include_ref, resolve_include_with_detection};
use crate::models::{Animation, Composition, PaletteRef, Sprite, TtpObject};
use crate::output::{apply_antialias, generate_output_path, save_png, scale_image};
use crate::palette_cycle::{generate_cycle_frames, get_cycle_duration};
use crate::parser::parse_stream;
use crate::registry::{PaletteRegistry, PaletteSource, ResolvedPalette, SpriteRegistry};
use crate::renderer::{render_resolved, render_sprite};
use crate::spritesheet::render_spritesheet;
use crate::suggest::{format_suggestion, suggest};

use super::{EXIT_ERROR, EXIT_INVALID_ARGS, EXIT_SUCCESS};

/// Execute the render command
#[allow(clippy::too_many_arguments)]
pub fn run_render(
    palette: &[String],
    inputs: &[PathBuf],
    output: Option<&std::path::Path>,
    sprite_filter: Option<&str>,
    composition_filter: Option<&str>,
    strict: bool,
    scale: u8,
    gif_output: bool,
    apng_output: bool,
    webp_output: bool,
    spritesheet_output: bool,
    _emoji_output: bool,
    animation_filter: Option<&str>,
    format: Option<&str>,
    max_size_arg: Option<&str>,
    padding: u32,
    power_of_two: bool,
    nine_slice_arg: Option<&str>,
    antialias: Option<AAAlgorithm>,
    aa_strength: f32,
    anchor_mode: AnchorMode,
    no_semantic_aa: bool,
    gradient_shadows: bool,
    no_project: bool,
    frames: Option<u32>,
    canvas: Option<&str>,
    origin: Option<&str>,
    fps: Option<u32>,
) -> ExitCode {
    if frames.is_some() && (apng_output || webp_output) {
        eprintln!(
            "Error: --apng and --webp require an animation, and cannot be combined with --frames"
        );
        return ExitCode::from(EXIT_INVALID_ARGS);
    }
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut directory_files = super::find_pixelsrc_files(input);
            directory_files.sort();
            if directory_files.is_empty() {
                eprintln!("Error: No Pixelsrc files in '{}'", input.display());
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
            files.extend(directory_files);
        } else {
            files.push(input.clone());
        }
    }
    let Some(input) = files.first() else {
        eprintln!("Error: At least one input file is required");
        return ExitCode::from(EXIT_INVALID_ARGS);
    };
    let aa_config = AntialiasConfig {
        enabled: antialias.is_some(),
        algorithm: antialias.unwrap_or_default(),
        strength: aa_strength,
        anchor_mode,
        semantic_aware: !no_semantic_aa,
        gradient_shadows,
        ..Default::default()
    };
    if antialias.is_some() && !(0.0..=1.0).contains(&aa_strength) {
        eprintln!("Error: --aa-strength must be between 0 and 1");
        return ExitCode::from(EXIT_INVALID_ARGS);
    }
    if aa_config.enabled
        && aa_config.algorithm.is_enabled()
        && (gif_output
            || apng_output
            || webp_output
            || spritesheet_output
            || frames.is_some()
            || format.is_some())
    {
        eprintln!("Error: --antialias is supported for PNG sprite/composition renders, not animation, particle or atlas output");
        return ExitCode::from(EXIT_INVALID_ARGS);
    }

    // Parse nine-slice target size if provided
    let nine_slice_size = if let Some(size_str) = nine_slice_arg {
        let parts: Vec<&str> = size_str.split('x').collect();
        if parts.len() != 2 {
            eprintln!(
                "Error: Invalid nine-slice size format '{}'. Use WxH format (e.g., '64x32')",
                size_str
            );
            return ExitCode::from(EXIT_INVALID_ARGS);
        }
        match (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
            (Ok(w), Ok(h)) if w > 0 && h > 0 => Some((w, h)),
            _ => {
                eprintln!(
                    "Error: Invalid nine-slice size '{}'. Width and height must be positive integers",
                    size_str
                );
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
        }
    } else {
        None
    };

    // Auto-detect project context from pxl.toml in parent directories
    let project_registry = if no_project {
        None
    } else {
        // Canonicalize the input path so parent-dir walking works from the file's real location
        let input_abs = std::fs::canonicalize(input).unwrap_or_else(|_| input.clone());
        let start_dir = input_abs.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
        if let Some(config_path) = find_config_from(start_dir) {
            match load_config(Some(&config_path)) {
                Ok(config) => {
                    let project_root = config_path.parent().unwrap();
                    let src_dir = project_root.join(&config.project.src);
                    if src_dir.exists() {
                        let mut registry =
                            ProjectRegistry::new(config.project.name.clone(), src_dir);
                        match registry.load_all(strict).and_then(|()| {
                            if !config.dependencies.is_empty() {
                                registry.load_dependencies(
                                    &config.dependencies,
                                    project_root,
                                    strict,
                                )
                            } else {
                                Ok(())
                            }
                        }) {
                            Ok(()) => {
                                for warning in registry.warnings() {
                                    eprintln!("Warning: {}", warning.message);
                                }
                                Some(registry)
                            }
                            Err(e) => {
                                if strict {
                                    eprintln!("Error: Failed to load project registry: {}", e);
                                    return ExitCode::from(EXIT_ERROR);
                                }
                                eprintln!("Warning: Failed to load project registry: {}", e);
                                None
                            }
                        }
                    } else {
                        None
                    }
                }
                Err(e) => {
                    if strict {
                        eprintln!("Error: Failed to load pxl.toml: {}", e);
                        return ExitCode::from(EXIT_ERROR);
                    }
                    eprintln!("Warning: Failed to load pxl.toml: {}", e);
                    None
                }
            }
        } else {
            None
        }
    };

    // Parse each source separately so diagnostics retain original locations.
    let mut objects = Vec::new();
    let mut all_warnings = Vec::new();
    for source in &files {
        let file = match File::open(source) {
            Ok(file) => file,
            Err(error) => {
                eprintln!("Error: Cannot open input file '{}': {}", source.display(), error);
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
        };
        let parsed = parse_stream(BufReader::new(file));
        for warning in parsed.warnings {
            all_warnings.push(format!(
                "{}:line {}: {}",
                source.display(),
                warning.line,
                warning.message
            ));
        }
        for (object, original) in parsed.objects.iter().zip(&parsed.sources) {
            // The parsed sprite has already lost a repeated key, so check its text.
            let TtpObject::Sprite(sprite) = object else { continue };
            for key in crate::validate::duplicate_region_keys(&original.text) {
                all_warnings.push(format!(
                    "{}: Duplicate region key '{}' in sprite '{}', using latest",
                    source.display(),
                    key,
                    sprite.name
                ));
            }
        }
        objects.extend(parsed.objects.into_iter().map(|object| (source, object)));
    }
    if strict && !all_warnings.is_empty() {
        for warning in &all_warnings {
            eprintln!("Error: {}", warning);
        }
        return ExitCode::from(EXIT_ERROR);
    }

    let options = match crate::render_options::RenderOptions::from_palette_args(palette) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::from(EXIT_ERROR);
        }
    };
    // Build local palette registry and sprite registry, and collect sprites, animations, and compositions
    let mut local_palette_registry = PaletteRegistry::new();
    let mut local_sprite_registry = SpriteRegistry::new();
    let mut sprites_by_name: HashMap<String, Sprite> = HashMap::new();
    let mut animations_by_name: HashMap<String, Animation> = HashMap::new();
    let mut compositions_by_name: HashMap<String, Composition> = HashMap::new();
    let mut particles_by_name: HashMap<String, crate::models::Particle> = HashMap::new();

    for (source, obj) in objects {
        match obj {
            TtpObject::Palette(palette) => {
                local_palette_registry.register(palette);
            }
            TtpObject::Sprite(mut sprite) => {
                // Resolve includes against the file that declares the sprite.
                if let PaletteRef::Named(reference) = &sprite.palette {
                    if let Some((path, name)) = parse_include_ref(reference) {
                        let absolute =
                            std::fs::canonicalize(source).unwrap_or_else(|_| source.clone());
                        let directory = absolute.parent().unwrap_or(std::path::Path::new("."));
                        match resolve_include_with_detection(
                            path,
                            directory,
                            &mut HashSet::new(),
                            name,
                        ) {
                            Ok(palette) => sprite.palette = PaletteRef::Inline(palette.colors),
                            Err(_) => {
                                // A broken include is only diagnostic when this sprite is
                                // selected. Keep the renderer's lenient/strict behavior,
                                // but bind its deferred lookup to the declaring source.
                                let path = directory.join(path);
                                let suffix =
                                    name.map(|name| format!("#{name}")).unwrap_or_default();
                                sprite.palette = PaletteRef::Named(format!(
                                    "@include:{}{}",
                                    path.display(),
                                    suffix
                                ));
                            }
                        }
                    }
                }
                if sprites_by_name.contains_key(&sprite.name) {
                    let warning_msg = format!(
                        "{}: Duplicate sprite name '{}', using latest",
                        source.display(),
                        sprite.name
                    );
                    all_warnings.push(warning_msg);
                    if strict {
                        for warning in &all_warnings {
                            eprintln!("Error: {}", warning);
                        }
                        return ExitCode::from(EXIT_ERROR);
                    }
                }
                local_sprite_registry.register_sprite(sprite.clone());
                sprites_by_name.insert(sprite.name.clone(), sprite);
            }
            TtpObject::Animation(anim) => {
                if animations_by_name.contains_key(&anim.name) {
                    let warning_msg = format!(
                        "{}: Duplicate animation name '{}', using latest",
                        source.display(),
                        anim.name
                    );
                    all_warnings.push(warning_msg);
                    if strict {
                        for warning in &all_warnings {
                            eprintln!("Error: {}", warning);
                        }
                        return ExitCode::from(EXIT_ERROR);
                    }
                }
                animations_by_name.insert(anim.name.clone(), anim);
            }
            TtpObject::Composition(comp) => {
                if compositions_by_name.contains_key(&comp.name) {
                    let warning_msg = format!(
                        "{}: Duplicate composition name '{}', using latest",
                        source.display(),
                        comp.name
                    );
                    all_warnings.push(warning_msg);
                    if strict {
                        for warning in &all_warnings {
                            eprintln!("Error: {}", warning);
                        }
                        return ExitCode::from(EXIT_ERROR);
                    }
                }
                compositions_by_name.insert(comp.name.clone(), comp);
            }
            TtpObject::Variant(variant) => {
                // Register variant with sprite registry for transform resolution
                local_sprite_registry.register_variant(variant);
            }
            TtpObject::Particle(particle) => {
                // Particles bake to frames on demand (`--frames`); otherwise
                // they are runtime constructs and not rendered statically.
                particles_by_name.insert(particle.name.clone(), particle);
            }
            TtpObject::Transform(_) => {
                // User-defined transforms are stored in transform registry
                // (future: register in transform_registry)
            }
            TtpObject::StateRules(_) => {
                // State rules are runtime styling, applied during rendering
            }
            TtpObject::Import(_) => {
                // Import declarations are resolved during loading
            }
        }
    }

    // Select registries: project-wide (two-pass) or file-local (single-pass)
    let registry =
        project_registry.as_ref().map(|r| &r.palettes).unwrap_or(&local_palette_registry);
    let sprite_registry =
        project_registry.as_ref().map(|r| &r.sprites).unwrap_or(&local_sprite_registry);

    let swapped_registry;
    let registry = if options.palette.is_empty() {
        registry
    } else {
        swapped_registry = match options.palettes_for(registry, sprite_registry) {
            Ok(registry) => registry,
            Err(error) => {
                eprintln!("Error: {error}");
                return ExitCode::from(EXIT_ERROR);
            }
        };
        &swapped_registry
    };

    // Get the input file's parent directory for resolving includes
    let input_dir = input.parent().unwrap_or(std::path::Path::new("."));

    // Track visited files for circular include detection
    let mut include_visited: HashSet<PathBuf> = HashSet::new();

    // Handle particle baking (`--frames N`): simulate the deterministic
    // particle engine and write a frame-set (PNG per frame, or a GIF).
    if let Some(frame_count) = frames {
        return run_particle_bake(
            input,
            output,
            frame_count,
            canvas,
            origin,
            fps,
            &particles_by_name,
            &sprites_by_name,
            sprite_registry,
            registry,
            input_dir,
            &mut include_visited,
            sprite_filter,
            strict,
            scale,
            gif_output,
        );
    }

    // Handle animation rendering (--gif or --spritesheet)
    if gif_output || apng_output || webp_output || spritesheet_output {
        return run_animation_render(
            input,
            output,
            &animations_by_name,
            &sprites_by_name,
            &compositions_by_name,
            sprite_registry,
            registry,
            input_dir,
            &mut include_visited,
            &mut all_warnings,
            strict,
            scale,
            gif_output,
            apng_output,
            webp_output,
            animation_filter,
            fps,
        );
    }

    // Handle atlas format rendering (--format atlas)
    if let Some(fmt) = format {
        if fmt.starts_with("atlas") {
            return run_atlas_render(
                input,
                output,
                &sprites_by_name,
                &animations_by_name,
                sprite_registry,
                registry,
                input_dir,
                &mut include_visited,
                &mut all_warnings,
                strict,
                scale,
                fmt,
                max_size_arg,
                padding,
                power_of_two,
            );
        } else {
            eprintln!("Error: Unknown format '{}'. Supported: atlas, atlas-aseprite, atlas-godot, atlas-unity, atlas-libgdx", fmt);
            return ExitCode::from(EXIT_INVALID_ARGS);
        }
    }

    // Handle composition rendering if --composition is provided
    if let Some(comp_name) = composition_filter {
        return run_composition_render(
            input,
            output,
            comp_name,
            &compositions_by_name,
            &sprites_by_name,
            sprite_registry,
            registry,
            input_dir,
            &mut include_visited,
            &mut all_warnings,
            strict,
            scale,
            &aa_config,
        );
    }

    // Determine what to render: sprites and/or compositions
    let render_sprites = sprite_filter.is_some() || !sprites_by_name.is_empty();
    let render_compositions = !compositions_by_name.is_empty() && sprite_filter.is_none();

    // Convert to Vec for sprite rendering
    let mut sprites: Vec<_> = sprites_by_name.values().cloned().collect();

    // Filter sprites if --sprite is provided
    if let Some(name) = sprite_filter {
        sprites.retain(|s| s.name == name);
        if let Some(variant) = sprite_registry.get_variant(name).filter(|_| sprites.is_empty()) {
            let resolved = match sprite_registry.resolve(name, registry, strict) {
                Ok(resolved) => resolved,
                Err(error) => {
                    eprintln!("Error: sprite '{}': {}", name, error);
                    return ExitCode::from(EXIT_ERROR);
                }
            };
            sprites.push(crate::models::Sprite {
                name: name.to_string(),
                size: resolved.size,
                palette: PaletteRef::Inline(resolved.palette),
                regions: resolved.regions,
                nine_slice: resolved.nine_slice,
                transform: variant.transform.clone(),
                ..Default::default()
            });
        }
        if sprites.is_empty() {
            for warning in &all_warnings {
                eprintln!("Warning: {}", warning);
            }
            eprintln!("Error: No sprite named '{}' found in input", name);
            let sprite_names: Vec<&str> = sprite_registry.names().map(|s| s.as_str()).collect();
            if let Some(suggestion) = format_suggestion(&suggest(name, &sprite_names, 3)) {
                eprintln!("{}", suggestion);
            }
            return ExitCode::from(EXIT_ERROR);
        }
    }

    // Check if we have anything to render
    if sprites.is_empty() && compositions_by_name.is_empty() {
        eprintln!("Error: No sprites or compositions found in input file");
        return ExitCode::from(EXIT_ERROR);
    }

    let output_count = if render_sprites { sprites.len() } else { 0 }
        + if render_compositions { compositions_by_name.len() } else { 0 };
    let is_single_output = output_count == 1;

    // Render each sprite
    if render_sprites {
        for sprite in &sprites {
            // A region transform that cannot be applied exactly (e.g. a 45deg
            // rotation) is a render error, never a silent resample.
            if let Some(regions) = &sprite.regions {
                let errors = crate::structured::region_transform_errors(regions);
                if !errors.is_empty() {
                    for (token, message) in errors {
                        eprintln!(
                            "Error: sprite '{}': region '{}' has an invalid {}",
                            sprite.name, token, message
                        );
                    }
                    return ExitCode::from(EXIT_ERROR);
                }
            }
            // TRF-9: Use sprite registry to resolve transforms
            // Check if sprite uses @include: palette (needs special handling)
            let uses_include_palette =
                matches!(&sprite.palette, PaletteRef::Named(name) if is_include_ref(name));

            // For @include: palettes, resolve palette first, then apply transforms
            // For normal palettes, use sprite_registry.resolve() which handles both
            let final_palette = if uses_include_palette {
                // Handle @include: palette specially
                let (include_path, palette_name) = if let PaletteRef::Named(name) = &sprite.palette
                {
                    parse_include_ref(name).expect("is_include_ref validated prefix")
                } else {
                    unreachable!()
                };

                match resolve_include_with_detection(
                    include_path,
                    input_dir,
                    &mut include_visited,
                    palette_name,
                ) {
                    Ok(palette) => palette.colors,
                    Err(e) => {
                        if strict {
                            eprintln!("Error: sprite '{}': {}", sprite.name, e);
                            return ExitCode::from(EXIT_ERROR);
                        }
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, e));
                        std::collections::HashMap::new()
                    }
                }
            } else {
                // Normal path: sprite_registry handles source resolution and palette
                let resolved = match sprite_registry.resolve(&sprite.name, registry, strict) {
                    Ok(r) => {
                        for warning in &r.warnings {
                            all_warnings
                                .push(format!("sprite '{}': {}", sprite.name, warning.message));
                        }
                        r
                    }
                    Err(e) => {
                        if strict {
                            eprintln!("Error: sprite '{}': {}", sprite.name, e);
                            return ExitCode::from(EXIT_ERROR);
                        }
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, e));
                        continue;
                    }
                };
                resolved.palette
            };

            // Get regions from the resolved sprite when it inherits from another
            // (via `source` wholesale-copy or `extends` region-merge) or carries
            // a sprite-level `translate` group shift; the palette was already
            // extracted above.
            let inherits =
                sprite.source.is_some() || sprite.extends.is_some() || sprite.translate.is_some();
            let resolved_regions = if inherits {
                // Need to re-resolve to get the regions (palette was already extracted above)
                match sprite_registry.resolve(&sprite.name, registry, false) {
                    Ok(r) => r.regions,
                    Err(_) => sprite.regions.clone(),
                }
            } else {
                sprite.regions.clone()
            };

            // Create resolved sprite for rendering with correct regions
            let render_sprite_data = crate::registry::ResolvedSprite {
                name: sprite.name.clone(),
                size: sprite.size.or_else(|| {
                    // For inheriting sprites, get size from the resolved base
                    if inherits {
                        sprite_registry
                            .resolve(&sprite.name, registry, false)
                            .ok()
                            .and_then(|r| r.size)
                    } else {
                        None
                    }
                }),
                palette: final_palette.clone(),
                warnings: vec![],
                nine_slice: sprite.nine_slice.clone(),
                regions: resolved_regions,
            };

            // Render the resolved sprite
            let (mut image, render_warnings) = render_resolved(&render_sprite_data);

            if let Some(ref specs) = sprite.transform {
                let (transformed, warnings) = crate::transforms::apply_image_transform_specs(
                    image,
                    specs,
                    Some(&final_palette),
                );
                image = transformed;
                for warning in warnings {
                    let msg = format!("sprite '{}': {}", sprite.name, warning);
                    if strict {
                        eprintln!("Error: {}", msg);
                        return ExitCode::from(EXIT_ERROR);
                    }
                    all_warnings.push(msg);
                }
            }

            // Apply nine-slice rendering if requested
            if let Some((target_w, target_h)) = nine_slice_size {
                if let Some(ref nine_slice) = sprite.nine_slice {
                    let (ns_image, ns_warnings) =
                        crate::renderer::render_nine_slice(&image, nine_slice, target_w, target_h);
                    image = ns_image;
                    for warning in ns_warnings {
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
                    }
                } else {
                    eprintln!(
                        "Warning: --nine-slice specified but sprite '{}' has no nine_slice attribute",
                        sprite.name
                    );
                }
            }

            // Apply scaling if requested
            let image = scale_image(apply_antialias(image, &aa_config), scale);

            // Collect render warnings
            for warning in render_warnings {
                all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
            }

            // In strict mode, render warnings are fatal
            if strict && !all_warnings.is_empty() {
                for warning in &all_warnings {
                    eprintln!("Error: {}", warning);
                }
                return ExitCode::from(EXIT_ERROR);
            }

            // Generate output path
            let output_path = generate_output_path(input, &sprite.name, output, is_single_output);

            // Save PNG
            if let Err(e) = save_png(&image, &output_path) {
                eprintln!("Error: Failed to save '{}': {}", output_path.display(), e);
                return ExitCode::from(EXIT_ERROR);
            }

            println!("Saved: {}", output_path.display());
        }
    }

    // Render compositions (when no --sprite filter is active)
    if render_compositions {
        for (comp_name, comp) in &compositions_by_name {
            // Render the composition with sprite registry for transform support (TRF-9)
            let result = render_composition_to_image(
                comp,
                &compositions_by_name,
                &sprites_by_name,
                sprite_registry,
                registry,
                input_dir,
                &mut include_visited,
                &mut all_warnings,
                strict,
            );

            let image = match result {
                Ok(img) => img,
                Err(code) => return code,
            };

            // Apply scaling if requested
            let image = scale_image(apply_antialias(image, &aa_config), scale);

            // In strict mode, check for accumulated warnings
            if strict && !all_warnings.is_empty() {
                for warning in &all_warnings {
                    eprintln!("Error: {}", warning);
                }
                return ExitCode::from(EXIT_ERROR);
            }

            // Generate output path
            let output_path = generate_output_path(input, comp_name, output, is_single_output);

            // Save PNG
            if let Err(e) = save_png(&image, &output_path) {
                eprintln!("Error: Failed to save '{}': {}", output_path.display(), e);
                return ExitCode::from(EXIT_ERROR);
            }

            println!("Saved: {}", output_path.display());
        }
    }

    // Print warnings to stderr (in lenient mode)
    for warning in &all_warnings {
        eprintln!("Warning: {}", warning);
    }

    ExitCode::from(EXIT_SUCCESS)
}

/// Bake a particle system to a frame-set.
///
/// The particle engine (`ParticleEngine::generate_frames`) is seeded and
/// deterministic, so the same input always yields the same frames. Writes a
/// numbered PNG per frame (`{name}_NN.png`, the validator's frame-set
/// convention) or, with `--gif`, a single animated GIF.
#[allow(clippy::too_many_arguments)]
fn run_particle_bake(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
    frame_count: u32,
    canvas: Option<&str>,
    origin: Option<&str>,
    fps: Option<u32>,
    particles: &HashMap<String, crate::models::Particle>,
    sprites: &HashMap<String, Sprite>,
    sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    _input_dir: &std::path::Path,
    _include_visited: &mut HashSet<PathBuf>,
    particle_filter: Option<&str>,
    strict: bool,
    scale: u8,
    gif_output: bool,
) -> ExitCode {
    if particles.is_empty() {
        eprintln!("Error: --frames given but no particle systems found in input file");
        return ExitCode::from(EXIT_ERROR);
    }
    if frame_count == 0 {
        eprintln!("Error: --frames must be at least 1");
        return ExitCode::from(EXIT_INVALID_ARGS);
    }

    // Canvas size (default 32x32) and emitter origin (default bottom-center).
    let (cw, ch) = match canvas {
        Some(s) => match parse_wxh(s) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Error: --canvas {}", e);
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
        },
        None => (32, 32),
    };
    let (ox, oy) = match origin {
        Some(s) => match parse_xy(s) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Error: --origin {}", e);
                return ExitCode::from(EXIT_INVALID_ARGS);
            }
        },
        None => (cw as i32 / 2, ch as i32 - 1),
    };

    let fps = fps.unwrap_or(10).max(1);
    let duration_ms = (1000.0 / fps as f64).round() as u32;

    // Select which particle systems to bake.
    let selected: Vec<&crate::models::Particle> = match particle_filter {
        Some(name) => match particles.get(name) {
            Some(p) => vec![p],
            None => {
                eprintln!("Error: no particle system named '{}' in input", name);
                let names: Vec<&str> = particles.keys().map(|s| s.as_str()).collect();
                if let Some(suggestion) = format_suggestion(&suggest(name, &names, 3)) {
                    eprintln!("{}", suggestion);
                }
                return ExitCode::from(EXIT_ERROR);
            }
        },
        None => particles.values().collect(),
    };

    for particle in selected {
        // Render the particle's referenced sprite to an image to emit.
        if !sprites.contains_key(&particle.sprite) && !sprite_registry.contains(&particle.sprite) {
            eprintln!(
                "Error: particle '{}' references unknown sprite '{}'",
                particle.name, particle.sprite
            );
            return ExitCode::from(EXIT_ERROR);
        }
        let resolved = match sprite_registry.resolve(&particle.sprite, palette_registry, strict) {
            Ok(r) => {
                for w in &r.warnings {
                    eprintln!("Warning: particle '{}': {}", particle.name, w.message);
                }
                r
            }
            Err(e) => {
                eprintln!("Error: particle '{}': {}", particle.name, e);
                return ExitCode::from(EXIT_ERROR);
            }
        };
        let (sprite_image, render_warnings) = render_resolved(&resolved);
        if strict && !render_warnings.is_empty() {
            for w in &render_warnings {
                eprintln!("Error: particle '{}': {}", particle.name, w.message);
            }
            return ExitCode::from(EXIT_ERROR);
        }

        let mut engine = crate::particle::ParticleEngine::new(particle, &sprite_image);
        let raw_frames = engine.generate_frames(frame_count, [cw, ch], [ox, oy]);

        if gif_output {
            let gif_frames: Vec<_> =
                raw_frames.into_iter().map(|f| scale_image(f, scale)).collect();
            let path = particle_output_path(input, output, &particle.name, None, "gif");
            if let Err(e) = render_gif(&gif_frames, duration_ms, true, &path) {
                eprintln!("Error: Failed to save '{}': {}", path.display(), e);
                return ExitCode::from(EXIT_ERROR);
            }
            println!("Saved: {} ({} frames @ {} fps)", path.display(), frame_count, fps);
        } else {
            for (i, frame) in raw_frames.into_iter().enumerate() {
                let img = scale_image(frame, scale);
                let path =
                    particle_output_path(input, output, &particle.name, Some(i as u32), "png");
                if let Err(e) = save_png(&img, &path) {
                    eprintln!("Error: Failed to save '{}': {}", path.display(), e);
                    return ExitCode::from(EXIT_ERROR);
                }
                println!("Saved: {}", path.display());
            }
        }
    }

    ExitCode::from(EXIT_SUCCESS)
}

/// Parse a "WxH" string into a (width, height) pair.
fn parse_wxh(s: &str) -> Result<(u32, u32), String> {
    let parts: Vec<&str> = s.split('x').collect();
    if parts.len() != 2 {
        return Err(format!("invalid size '{}'; use WxH (e.g. 16x32)", s));
    }
    match (parts[0].trim().parse::<u32>(), parts[1].trim().parse::<u32>()) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err(format!("invalid size '{}'; width and height must be positive integers", s)),
    }
}

/// Parse an "X,Y" string into an (x, y) coordinate pair.
fn parse_xy(s: &str) -> Result<(i32, i32), String> {
    let parts: Vec<&str> = s.split(',').collect();
    if parts.len() != 2 {
        return Err(format!("invalid coordinate '{}'; use X,Y (e.g. 8,31)", s));
    }
    match (parts[0].trim().parse::<i32>(), parts[1].trim().parse::<i32>()) {
        (Ok(x), Ok(y)) => Ok((x, y)),
        _ => Err(format!("invalid coordinate '{}'; X and Y must be integers", s)),
    }
}

/// Build the output path for a baked particle frame or gif.
///
/// `frame` is `Some(n)` for a numbered PNG frame (`{name}_NN.png`) or `None`
/// for a single file (`{name}.gif`). Honors an `-o` directory or file stem,
/// else writes alongside the input file.
fn particle_output_path(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
    particle_name: &str,
    frame: Option<u32>,
    ext: &str,
) -> PathBuf {
    let file_name = match frame {
        Some(n) => format!("{}_{:02}.{}", particle_name, n, ext),
        None => format!("{}.{}", particle_name, ext),
    };
    match output {
        Some(out) => {
            let is_dir = out.as_os_str().to_string_lossy().ends_with('/') || out.is_dir();
            if is_dir {
                out.join(file_name)
            } else if frame.is_none() {
                // Single gif: use the given path verbatim.
                out.to_path_buf()
            } else {
                // Numbered frames: use the path's stem as the base name.
                let stem = out.file_stem().and_then(|s| s.to_str()).unwrap_or(particle_name);
                let parent = out.parent().unwrap_or(std::path::Path::new(""));
                parent.join(format!("{}_{:02}.{}", stem, frame.unwrap(), ext))
            }
        }
        None => {
            let parent = input.parent().unwrap_or(std::path::Path::new(""));
            parent.join(file_name)
        }
    }
}

/// Render a specific composition
/// TRF-9: Now uses SpriteRegistry for transform support
#[allow(clippy::too_many_arguments)]
fn run_composition_render(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
    comp_name: &str,
    compositions: &HashMap<String, Composition>,
    sprites: &HashMap<String, Sprite>,
    sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    input_dir: &std::path::Path,
    include_visited: &mut HashSet<PathBuf>,
    all_warnings: &mut Vec<String>,
    strict: bool,
    scale: u8,
    aa_config: &AntialiasConfig,
) -> ExitCode {
    // Find the composition
    let comp = match compositions.get(comp_name) {
        Some(c) => c,
        None => {
            for warning in all_warnings.iter() {
                eprintln!("Warning: {}", warning);
            }
            eprintln!("Error: No composition named '{}' found in input", comp_name);
            let comp_names: Vec<&str> = compositions.keys().map(|s| s.as_str()).collect();
            if let Some(suggestion) = format_suggestion(&suggest(comp_name, &comp_names, 3)) {
                eprintln!("{}", suggestion);
            }
            return ExitCode::from(EXIT_ERROR);
        }
    };

    // Render the composition with sprite registry for transform support
    let result = render_composition_to_image(
        comp,
        compositions,
        sprites,
        sprite_registry,
        palette_registry,
        input_dir,
        include_visited,
        all_warnings,
        strict,
    );

    let image = match result {
        Ok(img) => img,
        Err(code) => return code,
    };

    // Apply scaling if requested
    let image = scale_image(apply_antialias(image, aa_config), scale);

    // In strict mode, check for accumulated warnings
    if strict && !all_warnings.is_empty() {
        for warning in all_warnings.iter() {
            eprintln!("Error: {}", warning);
        }
        return ExitCode::from(EXIT_ERROR);
    }

    // Generate output path
    let output_path = generate_output_path(input, comp_name, output, true);

    // Save PNG
    if let Err(e) = save_png(&image, &output_path) {
        eprintln!("Error: Failed to save '{}': {}", output_path.display(), e);
        return ExitCode::from(EXIT_ERROR);
    }

    println!("Saved: {}", output_path.display());

    // Print warnings to stderr (in lenient mode)
    for warning in all_warnings.iter() {
        eprintln!("Warning: {}", warning);
    }

    ExitCode::from(EXIT_SUCCESS)
}

/// Render a composition to an image buffer
/// Resolve sprite geometry and apply image transforms before caching composition inputs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_composition_to_image(
    comp: &Composition,
    compositions: &HashMap<String, Composition>,
    sprites: &HashMap<String, Sprite>,
    sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    input_dir: &std::path::Path,
    include_visited: &mut HashSet<PathBuf>,
    all_warnings: &mut Vec<String>,
    strict: bool,
) -> Result<image::RgbaImage, ExitCode> {
    render_composition_with_context(
        comp,
        compositions,
        sprites,
        sprite_registry,
        palette_registry,
        input_dir,
        include_visited,
        all_warnings,
        strict,
        &mut RenderContext::new(),
    )
}

// Keep each nested composition on the same validated rendering path as a
// top-level one; share only cycle detection and completed-image caching.
#[allow(clippy::too_many_arguments)]
fn render_composition_with_context(
    comp: &Composition,
    compositions: &HashMap<String, Composition>,
    sprites: &HashMap<String, Sprite>,
    sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    input_dir: &std::path::Path,
    include_visited: &mut HashSet<PathBuf>,
    all_warnings: &mut Vec<String>,
    strict: bool,
    context: &mut RenderContext,
) -> Result<image::RgbaImage, ExitCode> {
    if let Some(image) = context.get_cached(&comp.name) {
        return Ok(image.clone());
    }
    if let Err(error) = context.push(&comp.name) {
        eprintln!("Error: {}", error);
        return Err(ExitCode::from(EXIT_ERROR));
    }
    let result = (|| {
        use image::RgbaImage;

        // Collect all sprite names referenced by the composition
        let mut required_sprites: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        // Add base sprite if specified
        if let Some(ref base_name) = comp.base {
            required_sprites.insert(base_name.clone());
        }

        // Add sprites from the sprites map
        for sprite_name in comp
            .sprites
            .values()
            .flatten()
            .chain(comp.layers.iter().filter_map(|l| l.sprite.as_ref()))
        {
            required_sprites.insert(sprite_name.clone());
        }

        // Render all required sprites using sprite registry for transform resolution (TRF-9)
        let mut rendered_sprites: HashMap<String, RgbaImage> = HashMap::new();

        for sprite_name in &required_sprites {
            if !sprite_registry.contains(sprite_name) {
                if let Some(nested) = compositions.get(sprite_name) {
                    let image = render_composition_with_context(
                        nested,
                        compositions,
                        sprites,
                        sprite_registry,
                        palette_registry,
                        input_dir,
                        include_visited,
                        all_warnings,
                        strict,
                        context,
                    )?;
                    rendered_sprites.insert(sprite_name.clone(), image);
                    continue;
                }
            }

            // First check if sprite exists in the raw sprites map (for @include: handling)
            let original_sprite = sprites.get(sprite_name);

            // Resolve inherited sprite geometry; image transforms are applied below.
            let resolved_sprite =
                match sprite_registry.resolve(sprite_name, palette_registry, strict) {
                    Ok(resolved) => {
                        // Collect any sprite warnings
                        for warning in &resolved.warnings {
                            all_warnings
                                .push(format!("sprite '{}': {}", sprite_name, warning.message));
                        }
                        resolved
                    }
                    Err(e) => {
                        let warning_msg = format!(
                            "composition '{}': sprite '{}' resolution failed: {}",
                            comp.name, sprite_name, e
                        );
                        if strict {
                            eprintln!("Error: {}", warning_msg);
                            return Err(ExitCode::from(EXIT_ERROR));
                        }
                        all_warnings.push(warning_msg);
                        continue;
                    }
                };

            // Check if we need to handle @include: syntax for palette
            let final_palette = if resolved_sprite.palette.is_empty() {
                if let Some(sprite) = original_sprite {
                    if let PaletteRef::Named(name) = &sprite.palette {
                        if is_include_ref(name) {
                            let (include_path, palette_name) =
                                parse_include_ref(name).expect("is_include_ref validated prefix");
                            match resolve_include_with_detection(
                                include_path,
                                input_dir,
                                include_visited,
                                palette_name,
                            ) {
                                Ok(palette) => palette.colors,
                                Err(e) => {
                                    if strict {
                                        eprintln!("Error: sprite '{}': {}", sprite_name, e);
                                        return Err(ExitCode::from(EXIT_ERROR));
                                    }
                                    all_warnings.push(format!("sprite '{}': {}", sprite_name, e));
                                    std::collections::HashMap::new()
                                }
                            }
                        } else {
                            resolved_sprite.palette.clone()
                        }
                    } else {
                        resolved_sprite.palette.clone()
                    }
                } else {
                    resolved_sprite.palette.clone()
                }
            } else {
                resolved_sprite.palette.clone()
            };

            // Create resolved sprite with final palette for rendering
            let render_sprite_data = crate::registry::ResolvedSprite {
                name: resolved_sprite.name.clone(),
                size: resolved_sprite.size,
                palette: final_palette,
                warnings: vec![],
                nine_slice: resolved_sprite.nine_slice.clone(),
                regions: resolved_sprite.regions.clone(),
            };

            // Registry resolution inherits regions and size, not transformed pixels.
            let (mut image, render_warnings) = render_resolved(&render_sprite_data);
            if let Some(specs) = original_sprite.and_then(|sprite| sprite.transform.as_deref()) {
                let (transformed, warnings) = crate::transforms::apply_image_transform_specs(
                    image,
                    specs,
                    Some(&render_sprite_data.palette),
                );
                image = transformed;
                for warning in warnings {
                    all_warnings.push(format!("sprite '{}': {}", sprite_name, warning));
                }
            }

            // Collect render warnings
            for warning in render_warnings {
                all_warnings.push(format!("sprite '{}': {}", sprite_name, warning.message));
            }

            if strict && !all_warnings.is_empty() {
                for w in all_warnings.iter() {
                    eprintln!("Error: {}", w);
                }
                return Err(ExitCode::from(EXIT_ERROR));
            }

            rendered_sprites.insert(sprite_name.clone(), image);
        }

        // Render the composition
        // TODO(CSS-9): Pass variable registry when available from palette parsing
        let result = render_composition(comp, &rendered_sprites, strict, None);

        match result {
            Ok((image, comp_warnings)) => {
                // Collect composition warnings
                for warning in comp_warnings {
                    all_warnings.push(format!("composition '{}': {}", comp.name, warning.message));
                }
                Ok(image)
            }
            Err(e) => {
                eprintln!("Error: composition '{}': {}", comp.name, e);
                Err(ExitCode::from(EXIT_ERROR))
            }
        }
    })();
    context.pop();
    if let Ok(image) = &result {
        context.cache(comp.name.clone(), image.clone());
    }
    result
}

/// Render an animation as GIF or spritesheet
/// TRF-9: Now uses SpriteRegistry for transform support
// TTP-9qjwr: Added compositions parameter to support compositions as animation frames
#[allow(clippy::too_many_arguments)]
fn run_animation_render(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
    animations: &HashMap<String, Animation>,
    sprites: &HashMap<String, Sprite>,
    compositions: &HashMap<String, Composition>,
    sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    input_dir: &std::path::Path,
    include_visited: &mut HashSet<PathBuf>,
    all_warnings: &mut Vec<String>,
    strict: bool,
    scale: u8,
    gif_output: bool,
    apng_output: bool,
    webp_output: bool,
    animation_filter: Option<&str>,
    fps: Option<u32>,
) -> ExitCode {
    // Find the animation to render
    let animation = if let Some(name) = animation_filter {
        match animations.get(name) {
            Some(anim) => anim,
            None => {
                eprintln!("Error: No animation named '{}' found in input", name);
                let anim_names: Vec<&str> = animations.keys().map(|s| s.as_str()).collect();
                if let Some(suggestion) = format_suggestion(&suggest(name, &anim_names, 3)) {
                    eprintln!("{}", suggestion);
                }
                return ExitCode::from(EXIT_ERROR);
            }
        }
    } else {
        // Use the first animation found
        match animations.values().next() {
            Some(anim) => anim,
            None => {
                eprintln!("Error: No animations found in input file");
                return ExitCode::from(EXIT_ERROR);
            }
        }
    };

    if let Err(error) = crate::attachments::validate(animation.attachments()) {
        eprintln!("Error: animation '{}': {error}", animation.name);
        return ExitCode::from(EXIT_ERROR);
    }
    let per_frame_durations = match animation.frame_durations_ms() {
        Ok(durations) => durations,
        Err(error) => {
            eprintln!("Error: animation '{}': {}", animation.name, error);
            return ExitCode::from(EXIT_ERROR);
        }
    };
    let mut rendered_durations = Vec::new();

    // Validate animation: check that all frame references exist (sprites OR compositions)
    // TTP-9qjwr: Now also checks compositions as valid frame references
    let mut missing_frames = Vec::new();
    for frame_name in &animation.frames {
        if !sprites.contains_key(frame_name) && !compositions.contains_key(frame_name) {
            missing_frames.push(frame_name.clone());
        }
    }

    if !missing_frames.is_empty() {
        let warning_msg = format!(
            "Animation '{}' references missing sprites/compositions: {}",
            animation.name,
            missing_frames.join(", ")
        );
        if strict {
            eprintln!("Error: {}", warning_msg);
            return ExitCode::from(EXIT_ERROR);
        }
        all_warnings.push(warning_msg);
    }

    if animation.frames.is_empty() && animation.keyframes.is_none() {
        let warning_msg = format!("Animation '{}' has no frames", animation.name);
        if strict {
            eprintln!("Error: {}", warning_msg);
            return ExitCode::from(EXIT_ERROR);
        }
        all_warnings.push(warning_msg);
    }

    // Check if this is a palette-cycle animation
    // Palette cycling is used when animation has palette_cycle defined
    let (mut frame_images, frame_duration) = if animation.keyframes.is_some() {
        let sampled = crate::keyframes::Timeline::new(animation).and_then(|timeline| {
            timeline.render(fps.unwrap_or(10), |name, pose| {
                if !sprite_registry.contains(name) {
                    return Err(format!("keyframe sprite '{name}' not found"));
                }
                let mut resolved = sprite_registry
                    .resolve(name, palette_registry, strict)
                    .map_err(|e| format!("keyframe sprite '{name}': {e}"))?;
                crate::keyframes::apply_pose(&mut resolved, pose)?;
                for warning in &resolved.warnings {
                    all_warnings.push(format!("sprite '{name}': {}", warning.message));
                }
                let (image, warnings) = render_resolved(&resolved);
                if strict && !warnings.is_empty() {
                    return Err(format!("keyframe sprite '{name}': {}", warnings[0].message));
                }
                for warning in warnings {
                    all_warnings.push(format!("sprite '{name}': {}", warning.message));
                }
                Ok(image)
            })
        });
        match sampled {
            Ok((images, durations)) => {
                rendered_durations = durations;
                (images.into_iter().map(|image| scale_image(image, scale)).collect(), 0)
            }
            Err(error) => {
                eprintln!("Error: animation '{}': {error}", animation.name);
                return ExitCode::from(EXIT_ERROR);
            }
        }
    } else if animation.has_palette_cycle() && animation.frames.len() == 1 {
        // Palette cycle mode: generate frames by rotating colors
        let frame_name = &animation.frames[0];
        let sprite = match sprites.get(frame_name) {
            Some(s) => s,
            None => {
                eprintln!(
                    "Error: Animation '{}' references missing sprite '{}'",
                    animation.name, frame_name
                );
                return ExitCode::from(EXIT_ERROR);
            }
        };

        // Resolve base palette
        let resolved = match &sprite.palette {
            PaletteRef::Named(name) if is_include_ref(name) => {
                let (include_path, palette_name) =
                    parse_include_ref(name).expect("is_include_ref validated prefix");
                match resolve_include_with_detection(
                    include_path,
                    input_dir,
                    include_visited,
                    palette_name,
                ) {
                    Ok(palette) => ResolvedPalette {
                        colors: palette.colors,
                        source: PaletteSource::Named(name.clone()),
                    },
                    Err(e) => {
                        if strict {
                            eprintln!("Error: sprite '{}': {}", sprite.name, e);
                            return ExitCode::from(EXIT_ERROR);
                        }
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, e));
                        ResolvedPalette {
                            colors: std::collections::HashMap::new(),
                            source: PaletteSource::Fallback,
                        }
                    }
                }
            }
            _ => match palette_registry.resolve(sprite, strict) {
                Ok(result) => {
                    if let Some(warning) = result.warning {
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
                        if strict {
                            for warning in all_warnings.iter() {
                                eprintln!("Error: {}", warning);
                            }
                            return ExitCode::from(EXIT_ERROR);
                        }
                    }
                    result.palette
                }
                Err(e) => {
                    eprintln!("Error: sprite '{}': {}", sprite.name, e);
                    return ExitCode::from(EXIT_ERROR);
                }
            },
        };

        // Generate palette-cycled frames
        let (frames, cycle_warnings) = generate_cycle_frames(sprite, &resolved.colors, animation);

        // Collect warnings
        for warning in cycle_warnings {
            all_warnings.push(format!("sprite '{}': {}", sprite.name, warning));
        }

        if strict && !all_warnings.is_empty() {
            for warning in all_warnings.iter() {
                eprintln!("Error: {}", warning);
            }
            return ExitCode::from(EXIT_ERROR);
        }

        // Apply scaling to all frames
        let scaled_frames: Vec<_> = frames.into_iter().map(|f| scale_image(f, scale)).collect();

        // Use cycle duration for GIF timing
        let duration = get_cycle_duration(animation);

        (scaled_frames, duration)
    } else {
        // Traditional frame-based animation
        // TTP-9qjwr: Now supports both sprites and compositions as frames
        let mut frame_images = Vec::new();
        for (frame_index, frame_name) in animation.frames.iter().enumerate() {
            // First try to get as sprite
            if let Some(sprite) = sprites.get(frame_name) {
                // Resolve palette
                let resolved = match &sprite.palette {
                    PaletteRef::Named(name) if is_include_ref(name) => {
                        let (include_path, palette_name) =
                            parse_include_ref(name).expect("is_include_ref validated prefix");
                        match resolve_include_with_detection(
                            include_path,
                            input_dir,
                            include_visited,
                            palette_name,
                        ) {
                            Ok(palette) => ResolvedPalette {
                                colors: palette.colors,
                                source: PaletteSource::Named(name.clone()),
                            },
                            Err(e) => {
                                if strict {
                                    eprintln!("Error: sprite '{}': {}", sprite.name, e);
                                    return ExitCode::from(EXIT_ERROR);
                                }
                                all_warnings.push(format!("sprite '{}': {}", sprite.name, e));
                                ResolvedPalette {
                                    colors: std::collections::HashMap::new(),
                                    source: PaletteSource::Fallback,
                                }
                            }
                        }
                    }
                    _ => match palette_registry.resolve(sprite, strict) {
                        Ok(result) => {
                            if let Some(warning) = result.warning {
                                all_warnings
                                    .push(format!("sprite '{}': {}", sprite.name, warning.message));
                                if strict {
                                    for warning in all_warnings.iter() {
                                        eprintln!("Error: {}", warning);
                                    }
                                    return ExitCode::from(EXIT_ERROR);
                                }
                            }
                            result.palette
                        }
                        Err(e) => {
                            eprintln!("Error: sprite '{}': {}", sprite.name, e);
                            return ExitCode::from(EXIT_ERROR);
                        }
                    },
                };

                // Render sprite
                let (image, render_warnings) = render_sprite(sprite, &resolved.colors);

                // Apply scaling if requested
                let image = scale_image(image, scale);

                // Collect render warnings
                for warning in render_warnings {
                    all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
                }

                if strict && !all_warnings.is_empty() {
                    for warning in all_warnings.iter() {
                        eprintln!("Error: {}", warning);
                    }
                    return ExitCode::from(EXIT_ERROR);
                }

                frame_images.push(image);
                if let Some(durations) = &per_frame_durations {
                    rendered_durations.push(durations[frame_index]);
                }
            } else if let Some(comp) = compositions.get(frame_name) {
                // TTP-9qjwr: Render composition as animation frame
                let result = render_composition_to_image(
                    comp,
                    compositions,
                    sprites,
                    sprite_registry,
                    palette_registry,
                    input_dir,
                    include_visited,
                    all_warnings,
                    strict,
                );

                match result {
                    Ok(image) => {
                        // Apply scaling if requested
                        let image = scale_image(image, scale);
                        frame_images.push(image);
                        if let Some(durations) = &per_frame_durations {
                            rendered_durations.push(durations[frame_index]);
                        }
                    }
                    Err(code) => return code,
                }
            }
            // If neither sprite nor composition found, skip (warned above)
        }

        (frame_images, animation.duration_ms())
    };

    if frame_images.is_empty() {
        eprintln!("Error: No valid frames to render in animation '{}'", animation.name);
        return ExitCode::from(EXIT_ERROR);
    }

    if let Err(error) =
        crate::attachments::apply(&mut frame_images, animation.attachments(), scale, |name| {
            if !sprite_registry.contains(name) {
                return Err(format!("sprite '{name}' not found"));
            }
            let resolved = sprite_registry
                .resolve(name, palette_registry, strict)
                .map_err(|error| error.to_string())?;
            for warning in &resolved.warnings {
                all_warnings.push(format!("attachment sprite '{name}': {}", warning.message));
            }
            let (image, warnings) = render_resolved(&resolved);
            for warning in warnings {
                all_warnings.push(format!("attachment sprite '{name}': {}", warning.message));
            }
            Ok(scale_image(image, scale))
        })
    {
        eprintln!("Error: animation '{}': {error}", animation.name);
        return ExitCode::from(EXIT_ERROR);
    }
    if strict && !all_warnings.is_empty() {
        for warning in all_warnings.iter() {
            eprintln!("Error: {warning}");
        }
        return ExitCode::from(EXIT_ERROR);
    }

    // Generate output path
    let output_path = if let Some(path) = output {
        path.to_path_buf()
    } else {
        // Default: input_animation.gif or input_animation.png
        let extension = if gif_output {
            "gif"
        } else if webp_output {
            "webp"
        } else {
            "png"
        };
        let stem = input.file_stem().unwrap_or_default().to_string_lossy();
        input
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join(format!("{}_{}.{}", stem, animation.name, extension))
    };

    // Output as GIF or spritesheet
    if apng_output || webp_output {
        let durations = if rendered_durations.is_empty() {
            vec![frame_duration; frame_images.len()]
        } else {
            rendered_durations
        };
        let format = if apng_output {
            crate::animated_output::AnimationFormat::Apng
        } else {
            crate::animated_output::AnimationFormat::Webp
        };
        let result =
            crate::animated_output::encode(&frame_images, &durations, animation.loops(), format)
                .and_then(|bytes| {
                    if let Some(parent) = output_path.parent().filter(|p| !p.as_os_str().is_empty())
                    {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&output_path, bytes).map_err(Into::into)
                });
        if let Err(error) = result {
            eprintln!("Error: Failed to save animation '{}': {error}", output_path.display());
            return ExitCode::from(EXIT_ERROR);
        }
    } else if gif_output {
        let result = if !rendered_durations.is_empty() {
            render_gif_with_durations(
                &frame_images,
                &rendered_durations,
                animation.loops(),
                &output_path,
            )
        } else {
            render_gif(&frame_images, frame_duration, animation.loops(), &output_path)
        };
        if let Err(e) = result {
            eprintln!("Error: Failed to save GIF '{}': {}", output_path.display(), e);
            return ExitCode::from(EXIT_ERROR);
        }
    } else {
        // Spritesheet output
        let sheet = render_spritesheet(&frame_images, None);
        if let Err(e) = save_png(&sheet, &output_path) {
            eprintln!("Error: Failed to save spritesheet '{}': {}", output_path.display(), e);
            return ExitCode::from(EXIT_ERROR);
        }
    }

    println!("Saved: {}", output_path.display());

    // Print warnings to stderr (in lenient mode)
    for warning in all_warnings.iter() {
        eprintln!("Warning: {}", warning);
    }

    ExitCode::from(EXIT_SUCCESS)
}

/// Parse max-size argument (e.g., "512x512") into (width, height)
fn parse_max_size(arg: Option<&str>) -> Result<(u32, u32), String> {
    match arg {
        None => Ok((4096, 4096)), // Default
        Some(s) => {
            let parts: Vec<&str> = s.split('x').collect();
            if parts.len() != 2 {
                return Err(format!("Invalid max-size format '{}'. Use WxH (e.g., 512x512)", s));
            }
            let w = parts[0].parse::<u32>().map_err(|_| format!("Invalid width in '{}'", s))?;
            let h = parts[1].parse::<u32>().map_err(|_| format!("Invalid height in '{}'", s))?;
            if w == 0 || h == 0 {
                return Err("Width and height must be greater than 0".to_string());
            }
            Ok((w, h))
        }
    }
}

/// Execute atlas rendering
#[allow(clippy::too_many_arguments)]
fn run_atlas_render(
    input: &std::path::Path,
    output: Option<&std::path::Path>,
    sprites: &HashMap<String, Sprite>,
    animations: &HashMap<String, Animation>,
    _sprite_registry: &SpriteRegistry,
    palette_registry: &PaletteRegistry,
    input_dir: &std::path::Path,
    include_visited: &mut HashSet<PathBuf>,
    all_warnings: &mut Vec<String>,
    strict: bool,
    scale: u8,
    format: &str,
    max_size_arg: Option<&str>,
    padding: u32,
    power_of_two: bool,
) -> ExitCode {
    // Parse max-size
    let max_size = match parse_max_size(max_size_arg) {
        Ok(size) => size,
        Err(e) => {
            eprintln!("Error: {}", e);
            return ExitCode::from(EXIT_INVALID_ARGS);
        }
    };

    // Configure atlas packing
    let config = AtlasConfig { max_size, padding, power_of_two };

    // Render all sprites to images
    let mut sprite_inputs: Vec<SpriteInput> = Vec::new();
    let mut canvases: HashMap<String, (u32, u32)> = HashMap::new();

    for sprite in sprites.values() {
        // Resolve palette
        let resolved = match &sprite.palette {
            PaletteRef::Named(name) if is_include_ref(name) => {
                let (include_path, palette_name) =
                    parse_include_ref(name).expect("is_include_ref validated prefix");
                match resolve_include_with_detection(
                    include_path,
                    input_dir,
                    include_visited,
                    palette_name,
                ) {
                    Ok(palette) => ResolvedPalette {
                        colors: palette.colors,
                        source: PaletteSource::Named(name.clone()),
                    },
                    Err(e) => {
                        if strict {
                            eprintln!("Error: sprite '{}': {}", sprite.name, e);
                            return ExitCode::from(EXIT_ERROR);
                        }
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, e));
                        continue;
                    }
                }
            }
            _ => match palette_registry.resolve(sprite, strict) {
                Ok(result) => {
                    if let Some(warning) = result.warning {
                        all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
                        if strict {
                            for w in all_warnings.iter() {
                                eprintln!("Error: {}", w);
                            }
                            return ExitCode::from(EXIT_ERROR);
                        }
                    }
                    result.palette
                }
                Err(e) => {
                    eprintln!("Error: sprite '{}': {}", sprite.name, e);
                    return ExitCode::from(EXIT_ERROR);
                }
            },
        };

        // Render sprite
        let (image, render_warnings) = render_sprite(sprite, &resolved.colors);

        // Canvas size before scaling, for checking attachment points
        let canvas = (image.width(), image.height());

        // Apply scaling if requested
        let image = scale_image(image, scale);

        // Collect render warnings
        for warning in render_warnings {
            all_warnings.push(format!("sprite '{}': {}", sprite.name, warning.message));
        }

        if strict && !all_warnings.is_empty() {
            for w in all_warnings.iter() {
                eprintln!("Error: {}", w);
            }
            return ExitCode::from(EXIT_ERROR);
        }

        // Extract metadata for atlas export
        let (origin, boxes) = if let Some(ref meta) = sprite.metadata {
            let origin = meta.origin;
            let boxes = meta.boxes.as_ref().map(|b| {
                b.iter()
                    .map(|(name, cb)| {
                        (name.clone(), AtlasBox { x: cb.x, y: cb.y, w: cb.w, h: cb.h })
                    })
                    .collect()
            });
            (origin, boxes)
        } else {
            (None, None)
        };
        canvases.insert(sprite.name.clone(), canvas);
        let points = match sprite
            .metadata
            .as_ref()
            .and_then(|m| m.points.as_ref())
            .map(|p| crate::atlas::checked_points(p, canvas, u32::from(scale)))
            .transpose()
        {
            Ok(points) => points,
            Err(message) => {
                eprintln!("Error: sprite '{}': {}", sprite.name, message);
                return ExitCode::from(EXIT_ERROR);
            }
        };

        sprite_inputs.push(SpriteInput { name: sprite.name.clone(), image, origin, boxes, points });
    }

    if sprite_inputs.is_empty() {
        eprintln!("Error: No sprites to pack into atlas");
        return ExitCode::from(EXIT_ERROR);
    }

    // Determine output base name
    let base_name = if let Some(out_path) = output {
        out_path.file_stem().and_then(|s| s.to_str()).unwrap_or("atlas").to_string()
    } else {
        input
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| format!("{}_atlas", s))
            .unwrap_or_else(|| "atlas".to_string())
    };

    let output_dir = output
        .and_then(|p| p.parent())
        .unwrap_or_else(|| input.parent().unwrap_or(std::path::Path::new(".")));

    // Check per-frame attachment point overrides against their frame canvases
    for anim in animations.values() {
        if let Err(message) = crate::atlas::check_point_overrides(
            &anim.frames,
            anim.frame_metadata.as_deref(),
            |frame| canvases.get(frame).copied(),
        ) {
            eprintln!("Error: animation '{}': {}", anim.name, message);
            return ExitCode::from(EXIT_ERROR);
        }
    }

    // Pack sprites into atlas(es)
    let result = pack_atlas(&sprite_inputs, &config, &base_name);

    if result.atlases.is_empty() {
        eprintln!("Error: Failed to pack sprites into atlas");
        return ExitCode::from(EXIT_ERROR);
    }

    // Save each atlas
    for (image, mut metadata) in result.atlases {
        // Add animation metadata
        for anim in animations.values() {
            let fps = 1000 / anim.duration_ms().max(1);
            add_animation_to_atlas(&mut metadata, &anim.name, &anim.frames, fps);
            let points = crate::atlas::resolve_animation_points(
                &anim.frames,
                anim.frame_metadata.as_deref(),
                |frame| {
                    sprites
                        .get(frame)
                        .and_then(|s| s.metadata.as_ref())
                        .and_then(|m| m.points.as_ref())
                },
            )
            .map(|points| scale_point_tracks(points, scale));
            if let Some(entry) = metadata.animations.get_mut(&anim.name) {
                entry.points = points;
            }
        }

        // Determine file paths
        let image_path = output_dir.join(&metadata.image);
        let json_name = metadata.image.replace(".png", ".json");
        let json_path = output_dir.join(&json_name);

        // Save PNG
        if let Err(e) = save_png(&image, &image_path) {
            eprintln!("Error: Failed to save atlas '{}': {}", image_path.display(), e);
            return ExitCode::from(EXIT_ERROR);
        }

        // Generate JSON based on format variant
        let json_content = match format {
            "atlas" => serde_json::to_string_pretty(&metadata).expect("metadata serialization"),
            "atlas-aseprite" => generate_aseprite_json(&metadata),
            "atlas-godot" => generate_godot_json(&metadata),
            "atlas-unity" => generate_unity_json(&metadata),
            "atlas-libgdx" => generate_libgdx_atlas(&metadata),
            _ => serde_json::to_string_pretty(&metadata).expect("metadata serialization"),
        };

        // Determine JSON file extension for libGDX
        let final_json_path = if format == "atlas-libgdx" {
            output_dir.join(metadata.image.replace(".png", ".atlas"))
        } else {
            json_path
        };

        // Save JSON/metadata
        if let Err(e) = std::fs::write(&final_json_path, &json_content) {
            eprintln!("Error: Failed to save metadata '{}': {}", final_json_path.display(), e);
            return ExitCode::from(EXIT_ERROR);
        }

        println!("Saved: {} + {}", image_path.display(), final_json_path.display());
    }

    // Print warnings
    for warning in all_warnings.iter() {
        eprintln!("Warning: {}", warning);
    }

    ExitCode::from(EXIT_SUCCESS)
}

/// Generate Aseprite-compatible JSON format
fn generate_aseprite_json(metadata: &crate::atlas::AtlasMetadata) -> String {
    let frames: serde_json::Map<String, serde_json::Value> = metadata
        .frames
        .iter()
        .map(|(name, frame)| {
            (
                format!("{}.png", name),
                serde_json::json!({
                    "frame": {"x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h},
                    "rotated": false,
                    "trimmed": false,
                    "spriteSourceSize": {"x": 0, "y": 0, "w": frame.w, "h": frame.h},
                    "sourceSize": {"w": frame.w, "h": frame.h}
                }),
            )
        })
        .collect();

    let meta = serde_json::json!({
        "app": "pixelsrc",
        "version": "1.0",
        "image": metadata.image,
        "format": "RGBA8888",
        "size": {"w": metadata.size[0], "h": metadata.size[1]},
        "scale": "1"
    });

    serde_json::to_string_pretty(&serde_json::json!({
        "frames": frames,
        "meta": meta
    }))
    .expect("JSON value serialization")
}

/// Generate Godot-compatible JSON format
fn generate_godot_json(metadata: &crate::atlas::AtlasMetadata) -> String {
    let textures: Vec<serde_json::Value> = metadata
        .frames
        .iter()
        .map(|(name, frame)| {
            serde_json::json!({
                "name": name,
                "region": {"x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h}
            })
        })
        .collect();

    serde_json::to_string_pretty(&serde_json::json!({
        "textures": [{
            "image": metadata.image,
            "size": {"w": metadata.size[0], "h": metadata.size[1]},
            "sprites": textures
        }]
    }))
    .expect("JSON value serialization")
}

/// Generate Unity-compatible JSON format
fn generate_unity_json(metadata: &crate::atlas::AtlasMetadata) -> String {
    let sprites: Vec<serde_json::Value> = metadata
        .frames
        .iter()
        .map(|(name, frame)| {
            serde_json::json!({
                "name": name,
                "rect": {
                    "x": frame.x,
                    "y": metadata.size[1] - frame.y - frame.h, // Unity uses bottom-left origin
                    "width": frame.w,
                    "height": frame.h
                },
                "pivot": {"x": 0.5, "y": 0.5}
            })
        })
        .collect();

    serde_json::to_string_pretty(&serde_json::json!({
        "texture": metadata.image,
        "textureSize": {"width": metadata.size[0], "height": metadata.size[1]},
        "sprites": sprites
    }))
    .expect("JSON value serialization")
}

/// Generate libGDX-compatible atlas format
fn generate_libgdx_atlas(metadata: &crate::atlas::AtlasMetadata) -> String {
    let mut lines = vec![
        metadata.image.clone(),
        format!("size: {},{}", metadata.size[0], metadata.size[1]),
        "format: RGBA8888".to_string(),
        "filter: Nearest,Nearest".to_string(),
        "repeat: none".to_string(),
    ];

    for (name, frame) in &metadata.frames {
        lines.push(name.clone());
        lines.push("  rotate: false".to_string());
        lines.push(format!("  xy: {}, {}", frame.x, frame.y));
        lines.push(format!("  size: {}, {}", frame.w, frame.h));
        lines.push(format!("  orig: {}, {}", frame.w, frame.h));
        lines.push("  offset: 0, 0".to_string());
        lines.push("  index: -1".to_string());
    }

    lines.join("\n")
}

/// Scale resolved per-frame attachment point tracks.
fn scale_point_tracks(
    tracks: std::collections::BTreeMap<String, Vec<Option<[i32; 2]>>>,
    scale: u8,
) -> std::collections::BTreeMap<String, Vec<Option<[i32; 2]>>> {
    let s = i32::from(scale.max(1));
    tracks
        .into_iter()
        .map(|(name, frames)| {
            (name, frames.into_iter().map(|p| p.map(|[x, y]| [x * s, y * s])).collect())
        })
        .collect()
}
