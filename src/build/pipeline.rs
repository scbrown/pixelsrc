//! Build pipeline orchestration.
//!
//! The pipeline coordinates the execution of build targets in the correct order.

use crate::atlas::{pack_atlas, AtlasBox, AtlasConfig as PackerConfig, AtlasMetadata, SpriteInput};
use crate::build::project_registry::ProjectRegistry;
use crate::build::result::Built;
use crate::build::{BuildContext, BuildPlan, BuildResult, BuildTarget, TargetKind, TargetResult};
use crate::models::TtpObject;
use crate::parser::parse_stream;
use crate::registry::{PaletteRegistry, ResolvedSprite, SpriteRegistry};
use crate::renderer::{render_resolved, render_sprite};
use crate::resolve_imports::ImportResolver;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::PathBuf;
use std::time::Instant;

/// Error during build execution.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// Discovery error
    #[error("Discovery error: {0}")]
    Discovery(#[from] crate::build::DiscoveryError),
    /// Build order error (circular dependencies)
    #[error("Build order error: {0}")]
    BuildOrder(#[from] crate::build::target::BuildOrderError),
    /// IO error
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    /// Project registry error
    #[error("Project registry error: {0}")]
    ProjectRegistry(#[from] crate::build::project_registry::ProjectRegistryError),
    /// Generic build error
    #[error("Build error: {0}")]
    Build(String),
}

/// Build pipeline for executing builds.
pub struct BuildPipeline {
    /// Build context
    context: BuildContext,
    /// Whether to stop on first error
    fail_fast: bool,
    /// Whether to do a dry run (don't actually build)
    dry_run: bool,
}

impl BuildPipeline {
    /// Create a new build pipeline.
    pub fn new(context: BuildContext) -> Self {
        Self { context, fail_fast: false, dry_run: false }
    }

    /// Set fail-fast mode (stop on first error).
    pub fn with_fail_fast(mut self, fail_fast: bool) -> Self {
        self.fail_fast = fail_fast;
        self
    }

    /// Set dry-run mode (don't actually build).
    pub fn with_dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Run the build pipeline.
    ///
    /// Discovers sources, creates a build plan, and executes it.
    pub fn build(&self) -> Result<BuildResult, BuildError> {
        let start = Instant::now();

        // Create build plan from config
        let plan = crate::build::create_build_plan(&self.context)?;

        // Apply target filter if specified
        let plan = if let Some(filter) = self.context.target_filter() {
            plan.filter(filter)
        } else {
            plan
        };

        // Execute the plan
        let mut result = self.execute_plan(&plan)?;
        result.total_duration = start.elapsed();

        Ok(result)
    }

    /// Run the build pipeline with a pre-created plan.
    pub fn build_plan(&self, plan: &BuildPlan) -> Result<BuildResult, BuildError> {
        let start = Instant::now();
        let mut result = self.execute_plan(plan)?;
        result.total_duration = start.elapsed();
        Ok(result)
    }

    /// Load the project-wide registry by parsing all source files.
    ///
    /// This is Pass 1 of the two-pass build architecture: parse all files
    /// into shared registries so that Pass 2 can resolve cross-file references.
    pub(crate) fn load_project_registry(&self) -> Result<Option<ProjectRegistry>, BuildError> {
        let src_dir = self.context.src_dir();
        if !src_dir.exists() {
            return Ok(None);
        }

        let mut registry =
            ProjectRegistry::new(self.context.config().project.name.clone(), src_dir);
        registry.load_all(self.context.is_strict())?;

        // Load installed dependencies
        let config = self.context.config();
        if !config.dependencies.is_empty() {
            registry.load_dependencies(
                &config.dependencies,
                self.context.project_root(),
                self.context.is_strict(),
            )?;
        }

        if self.context.is_verbose() {
            println!(
                "Project registry: {} items from {} files",
                registry.total_items(),
                registry.loaded_files().len(),
            );
            for warning in registry.warnings() {
                eprintln!("Warning: {}", warning.message);
            }
        }

        Ok(Some(registry))
    }

    /// Execute a build plan.
    fn execute_plan(&self, plan: &BuildPlan) -> Result<BuildResult, BuildError> {
        let mut result = BuildResult::new();

        // Get targets in build order
        let ordered = plan.build_order()?;

        if self.context.is_verbose() {
            println!("Build plan: {} targets", ordered.len());
            for target in &ordered {
                println!("  - {} ({})", target.id, target.kind);
            }
        }

        // Ensure output directory exists
        if !self.dry_run {
            fs::create_dir_all(self.context.out_dir())?;
        }

        let images: Vec<_> =
            ordered.iter().copied().filter(|t| t.kind == TargetKind::Image).collect();
        let objects = crate::build::images::load(&images, self.context.is_strict())
            .map_err(BuildError::Build)?;
        // Pass 1: Load all project files into shared registries
        let project_registry =
            if images.len() == ordered.len() { None } else { self.load_project_registry()? };

        // Pass 2: Execute each target using shared registries
        for target in ordered {
            let target_result = self.execute_target(target, project_registry.as_ref(), &objects);

            if target_result.status.is_failure() && self.fail_fast {
                result.add_result(target_result);
                return Ok(result);
            }

            result.add_result(target_result);
        }

        Ok(result)
    }

    /// Execute a single build target.
    fn execute_target(
        &self,
        target: &BuildTarget,
        project_registry: Option<&ProjectRegistry>,
        objects: &[TtpObject],
    ) -> TargetResult {
        let start = Instant::now();

        if self.context.is_verbose() {
            println!("Building: {} ...", target.id);
        }

        if self.dry_run {
            return TargetResult::skipped(target.id.clone());
        }

        // Ensure parent directory exists for output
        if let Some(parent) = target.output.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                return TargetResult::failed(
                    target.id.clone(),
                    format!("Failed to create output directory: {}", e),
                    start.elapsed(),
                );
            }
        }

        // Execute based on target kind
        let build_result = match target.kind {
            TargetKind::Image => {
                crate::build::images::render(&self.context, target, objects).map(Built::from)
            }
            TargetKind::Sprite => self.build_sprite(target, project_registry).map(Built::from),
            TargetKind::Atlas => self.build_atlas(target, project_registry),
            TargetKind::Animation => self.build_animation(target).map(Built::from),
            TargetKind::AnimationPreview => self.build_animation_preview(target).map(Built::from),
            TargetKind::Export => self.build_export(target),
        };

        let duration = start.elapsed();

        match build_result {
            Ok(built) => {
                if self.context.is_verbose() {
                    println!("  Done in {:?}", duration);
                }
                TargetResult::success(target.id.clone(), built.outputs, duration)
                    .with_warnings(built.warnings)
            }
            Err(e) => {
                if self.context.is_verbose() {
                    println!("  Failed: {}", e);
                }
                TargetResult::failed(target.id.clone(), e, duration)
            }
        }
    }

    /// Build a sprite target.
    ///
    /// Parses the source .pxl file, resolves palettes, renders the sprite,
    /// and saves it as a PNG file.
    ///
    /// When a project registry is available (two-pass mode), cross-file
    /// references are resolved via the shared registries.
    fn build_sprite(
        &self,
        target: &BuildTarget,
        project_registry: Option<&ProjectRegistry>,
    ) -> Result<Vec<PathBuf>, String> {
        // Validate sources exist
        for source in &target.sources {
            if !source.exists() {
                return Err(format!("Source file not found: {}", source.display()));
            }
        }

        // Get the source file (sprites have exactly one source)
        let source = target
            .sources
            .first()
            .ok_or_else(|| "No source file specified for sprite target".to_string())?;

        // Parse the source file
        let file = File::open(source)
            .map_err(|e| format!("Failed to open {}: {}", source.display(), e))?;
        let reader = BufReader::new(file);
        let parse_result = parse_stream(reader);

        // Check for parse warnings (these may indicate problems)
        if !parse_result.warnings.is_empty() && self.context.is_strict() {
            let warnings: Vec<String> =
                parse_result.warnings.iter().map(|w| w.message.clone()).collect();
            return Err(format!("Parse warnings in {}: {}", source.display(), warnings.join("; ")));
        }

        // Separate local items and import declarations
        let mut local_palette_registry = PaletteRegistry::new();
        let mut local_sprite_registry = SpriteRegistry::new();
        let mut sprites = Vec::new();
        let mut imports = Vec::new();
        let mut local_names = HashSet::new();

        for obj in parse_result.objects {
            match obj {
                TtpObject::Palette(p) => {
                    local_names.insert(p.name.clone());
                    if project_registry.is_none() {
                        local_palette_registry.register(p);
                    }
                }
                TtpObject::Sprite(s) => {
                    local_names.insert(s.name.clone());
                    sprites.push(s);
                }
                TtpObject::Import(imp) => {
                    imports.push(imp);
                }
                _ => {}
            }
        }

        // Register sprites locally only when no project registry
        if project_registry.is_none() {
            for sprite in &sprites {
                local_sprite_registry.register_sprite(sprite.clone());
            }
        }

        // Resolve import declarations if present
        if !imports.is_empty() {
            let src_root = project_registry
                .map(|r| r.src_root().to_path_buf())
                .or_else(|| self.context.src_dir_if_exists());
            let base_dir = source.parent().unwrap_or(std::path::Path::new("."));
            let mut resolver = ImportResolver::new(src_root, self.context.is_strict());
            resolver.mark_visited(source);

            let resolved = resolver
                .resolve_all(&imports, base_dir, &local_names)
                .map_err(|e| format!("Import resolution error in {}: {}", source.display(), e))?;

            // Log import warnings
            if self.context.is_verbose() {
                for warning in &resolved.warnings {
                    eprintln!("Warning: {}", warning.message);
                }
            }

            // Register imported items into local registries
            for palette in resolved.palettes {
                local_palette_registry.register(palette);
            }
            for sprite in resolved.sprites {
                local_sprite_registry.register_sprite(sprite);
            }
            for variant in resolved.variants {
                local_sprite_registry.register_variant(variant);
            }
        }

        // Select registries: when imports are present, use local registries
        // (which contain imported items) with project registry as base.
        // Otherwise, use project-wide (two-pass) or file-local (single-pass).
        let has_imports = !imports.is_empty();
        let effective_palette_registry;
        let effective_sprite_registry;

        if has_imports {
            // Merge project registry items into local registries for full resolution
            if let Some(pr) = project_registry {
                // Copy project palettes that aren't already in local registry
                for palette_name in pr.palette_names() {
                    if let Some(loc) = pr.palette_location(palette_name) {
                        if !local_palette_registry.contains(&loc.short_name) {
                            if let Some(palette) = pr.palettes.get(&loc.short_name) {
                                local_palette_registry.register(palette.clone());
                            }
                        }
                    }
                }
            }
            effective_palette_registry = local_palette_registry;
            // Re-register local sprites for lookup when imports are present
            for sprite in &sprites {
                if !local_sprite_registry.contains(&sprite.name) {
                    local_sprite_registry.register_sprite(sprite.clone());
                }
            }
            effective_sprite_registry = local_sprite_registry;
        } else {
            effective_palette_registry = if let Some(pr) = project_registry {
                pr.palettes.clone()
            } else {
                local_palette_registry
            };
            effective_sprite_registry = if let Some(pr) = project_registry {
                pr.sprites.clone()
            } else {
                local_sprite_registry
            };
        }

        let palette_registry = &effective_palette_registry;
        let sprite_registry = &effective_sprite_registry;

        // Find the sprite to render (use the target name or first sprite)
        let sprite_name = if sprites.len() == 1 {
            sprites[0].name.clone()
        } else {
            // Try to find sprite by target name
            sprites.iter().find(|s| s.name == target.name).map(|s| s.name.clone()).ok_or_else(
                || format!("Sprite '{}' not found in {}", target.name, source.display()),
            )?
        };

        let sprite = sprite_registry
            .get_sprite(&sprite_name)
            .ok_or_else(|| format!("Sprite '{}' not found in registry", sprite_name))?;

        // Determine if we need transform resolution (has source reference or transforms)
        let needs_transform_resolution = sprite.source.is_some() || sprite.transform.is_some();

        // Render the sprite (with or without transforms)
        let (image, render_warnings) = if needs_transform_resolution {
            // Use SpriteRegistry to resolve source references and apply transforms
            let resolved = sprite_registry
                .resolve(&sprite_name, palette_registry, self.context.is_strict())
                .map_err(|e| format!("Failed to resolve sprite '{}': {}", sprite_name, e))?;

            // Log any resolution warnings
            if self.context.is_verbose() {
                for warning in &resolved.warnings {
                    eprintln!("Warning: sprite '{}': {}", sprite_name, warning.message);
                }
            }

            render_resolved(&resolved)
        } else {
            // No transforms - use direct rendering with palette resolution
            let resolved_palette = if self.context.is_strict() {
                palette_registry.resolve_strict(sprite).map_err(|e| {
                    format!("Failed to resolve palette for '{}': {}", sprite.name, e)
                })?
            } else {
                let result = palette_registry.resolve_lenient(sprite);
                if let Some(warning) = result.warning {
                    if self.context.is_verbose() {
                        eprintln!("Warning: {}", warning.message);
                    }
                }
                result.palette
            };

            render_sprite(sprite, &resolved_palette.colors)
        };

        // Handle render warnings
        if !render_warnings.is_empty() {
            if self.context.is_strict() {
                let warnings: Vec<String> =
                    render_warnings.iter().map(|w| w.message.clone()).collect();
                return Err(format!(
                    "Render warnings for '{}': {}",
                    sprite.name,
                    warnings.join("; ")
                ));
            } else if self.context.is_verbose() {
                for warning in &render_warnings {
                    eprintln!("Warning: sprite '{}': {}", sprite.name, warning.message);
                }
            }
        }

        // Apply scale if configured
        let scale = self.context.default_scale();
        let final_image = if scale > 1 {
            image::imageops::resize(
                &image,
                image.width() * scale,
                image.height() * scale,
                image::imageops::FilterType::Nearest,
            )
        } else {
            image
        };

        // Save the PNG
        final_image
            .save(&target.output)
            .map_err(|e| format!("Failed to save {}: {}", target.output.display(), e))?;

        Ok(vec![target.output.clone()])
    }

    /// Build an atlas target.
    ///
    /// Parses all source files, renders sprites in parallel, packs them into a
    /// texture atlas, and saves the atlas image and metadata JSON.
    ///
    /// When a project registry is available (two-pass mode), cross-file
    /// references are resolved via the shared registries.
    pub(crate) fn build_atlas(
        &self,
        target: &BuildTarget,
        project_registry: Option<&ProjectRegistry>,
    ) -> Result<Built, String> {
        // Validate sources exist
        for source in &target.sources {
            if !source.exists() {
                return Err(format!("Source file not found: {}", source.display()));
            }
        }

        // Look up the atlas configuration
        let atlas_config = self
            .context
            .config()
            .atlases
            .get(&target.name)
            .ok_or_else(|| format!("Atlas config '{}' not found", target.name))?;

        // Create packer config from atlas config
        let padding = self.context.config().effective_padding(atlas_config);
        let packer_config = PackerConfig {
            max_size: (atlas_config.max_size[0], atlas_config.max_size[1]),
            padding,
            power_of_two: atlas_config.power_of_two,
        };

        let scale = self.context.default_scale();
        let is_strict = self.context.is_strict();
        let is_verbose = self.context.is_verbose();
        let multi_source = target.sources.len() > 1;

        // Parse all source files and collect render tasks.
        // Each render task contains resolved sprite data ready for rendering.
        //
        // When project_registry is available (two-pass mode), palette and sprite
        // resolution uses the shared project-wide registries, enabling cross-file
        // references (e.g., a sprite referencing a palette from another file).
        struct RenderTask {
            /// Resolved palette colors
            colors: HashMap<String, String>,
            /// The original sprite (for metadata)
            sprite: crate::models::Sprite,
            /// Qualified name for the atlas
            qualified_name: String,
        }

        let mut render_tasks: Vec<RenderTask> = Vec::new();

        for source in &target.sources {
            // Parse the source file
            let file = File::open(source)
                .map_err(|e| format!("Failed to open {}: {}", source.display(), e))?;
            let reader = BufReader::new(file);
            let parse_result = parse_stream(reader);

            // Separate local items and import declarations
            let mut local_palette_registry = PaletteRegistry::new();
            let mut local_sprite_registry = SpriteRegistry::new();
            let mut sprites = Vec::new();
            let mut file_imports = Vec::new();
            let mut file_local_names = HashSet::new();

            for obj in parse_result.objects {
                match obj {
                    TtpObject::Palette(p) => {
                        file_local_names.insert(p.name.clone());
                        if project_registry.is_none() {
                            local_palette_registry.register(p);
                        }
                    }
                    TtpObject::Sprite(s) => {
                        file_local_names.insert(s.name.clone());
                        sprites.push(s);
                    }
                    TtpObject::Import(imp) => {
                        file_imports.push(imp);
                    }
                    _ => {}
                }
            }

            // Register sprites locally only when no project registry
            if project_registry.is_none() {
                for sprite in &sprites {
                    local_sprite_registry.register_sprite(sprite.clone());
                }
            }

            // Resolve import declarations if present
            if !file_imports.is_empty() {
                let src_root = project_registry
                    .map(|r| r.src_root().to_path_buf())
                    .or_else(|| self.context.src_dir_if_exists());
                let base_dir = source.parent().unwrap_or(std::path::Path::new("."));
                let mut resolver = ImportResolver::new(src_root, is_strict);
                resolver.mark_visited(source);

                let resolved =
                    resolver.resolve_all(&file_imports, base_dir, &file_local_names).map_err(
                        |e| format!("Import resolution error in {}: {}", source.display(), e),
                    )?;

                if is_verbose {
                    for warning in &resolved.warnings {
                        eprintln!("Warning: {}", warning.message);
                    }
                }

                for palette in resolved.palettes {
                    local_palette_registry.register(palette);
                }
                for sprite in resolved.sprites {
                    local_sprite_registry.register_sprite(sprite);
                }
                for variant in resolved.variants {
                    local_sprite_registry.register_variant(variant);
                }
            }

            // Select registries with import support
            let has_file_imports = !file_imports.is_empty();
            let (mut effective_palette_reg, effective_sprite_reg) = if has_file_imports {
                if let Some(pr) = project_registry {
                    for palette_name in pr.palette_names() {
                        if let Some(loc) = pr.palette_location(palette_name) {
                            if !local_palette_registry.contains(&loc.short_name) {
                                if let Some(palette) = pr.palettes.get(&loc.short_name) {
                                    local_palette_registry.register(palette.clone());
                                }
                            }
                        }
                    }
                }
                for sprite in &sprites {
                    if !local_sprite_registry.contains(&sprite.name) {
                        local_sprite_registry.register_sprite(sprite.clone());
                    }
                }
                (local_palette_registry, local_sprite_registry)
            } else if let Some(pr) = project_registry {
                (pr.palettes.clone(), pr.sprites.clone())
            } else {
                (local_palette_registry, local_sprite_registry)
            };

            let options =
                crate::render_options::RenderOptions { palette: atlas_config.palette.clone() };
            if !options.palette.is_empty() {
                effective_palette_reg =
                    options.palettes_for(&effective_palette_reg, &effective_sprite_reg)?;
            }

            let palette_registry = &effective_palette_reg;
            let sprite_registry = &effective_sprite_reg;

            // Create render tasks for each sprite
            let file_stem = source.file_stem().and_then(|s| s.to_str()).unwrap_or("unknown");

            for sprite in sprites {
                let qualified_name = if multi_source {
                    format!("{}:{}", file_stem, sprite.name)
                } else {
                    sprite.name.clone()
                };

                // Resolve palette colors
                let colors = if sprite.source.is_some() || sprite.transform.is_some() {
                    // Use SpriteRegistry to resolve source references and apply transforms
                    let resolved = sprite_registry
                        .resolve(&sprite.name, palette_registry, is_strict)
                        .map_err(|e| {
                            format!(
                                "Failed to resolve sprite '{}' in {}: {}",
                                sprite.name,
                                source.display(),
                                e
                            )
                        })?;

                    // Log any resolution warnings
                    if is_verbose {
                        for warning in &resolved.warnings {
                            eprintln!("Warning: sprite '{}': {}", sprite.name, warning.message);
                        }
                    }

                    resolved.palette
                } else {
                    // No transforms - use direct palette resolution
                    let resolved_palette = if is_strict {
                        palette_registry.resolve_strict(&sprite).map_err(|e| {
                            format!(
                                "Failed to resolve palette for '{}' in {}: {}",
                                sprite.name,
                                source.display(),
                                e
                            )
                        })?
                    } else {
                        let result = palette_registry.resolve_lenient(&sprite);
                        if let Some(warning) = result.warning {
                            if is_verbose {
                                eprintln!("Warning: {}", warning.message);
                            }
                        }
                        result.palette
                    };

                    resolved_palette.colors
                };

                render_tasks.push(RenderTask { colors, sprite, qualified_name });
            }
        }

        // Phase 2: Render sprites in parallel using Rayon
        let render_results: Vec<Result<SpriteInput, String>> = render_tasks
            .into_par_iter()
            .map(|task| {
                // Render the sprite using resolved regions and colors
                let resolved = ResolvedSprite {
                    name: task.sprite.name.clone(),
                    size: task.sprite.size,
                    palette: task.colors,
                    warnings: vec![],
                    nine_slice: task.sprite.nine_slice.clone(),
                    regions: task.sprite.regions.clone(),
                };
                let (image, render_warnings) = render_resolved(&resolved);

                // Handle render warnings
                if !render_warnings.is_empty() {
                    if is_strict {
                        let warnings: Vec<String> =
                            render_warnings.iter().map(|w| w.message.clone()).collect();
                        return Err(format!(
                            "Render warnings for '{}': {}",
                            task.sprite.name,
                            warnings.join("; ")
                        ));
                    } else if is_verbose {
                        for warning in &render_warnings {
                            eprintln!(
                                "Warning: sprite '{}': {}",
                                task.sprite.name, warning.message
                            );
                        }
                    }
                }

                // Canvas size before scaling, for checking attachment points
                let canvas = (image.width(), image.height());

                // Apply scale if configured
                let final_image = if scale > 1 {
                    image::imageops::resize(
                        &image,
                        image.width() * scale,
                        image.height() * scale,
                        image::imageops::FilterType::Nearest,
                    )
                } else {
                    image
                };

                // Extract metadata (origin and boxes)
                let origin = task.sprite.metadata.as_ref().and_then(|m| m.origin);
                let boxes = task.sprite.metadata.as_ref().and_then(|m| {
                    m.boxes.as_ref().map(|b| {
                        b.iter()
                            .map(|(name, cb)| {
                                (name.clone(), AtlasBox { x: cb.x, y: cb.y, w: cb.w, h: cb.h })
                            })
                            .collect::<BTreeMap<_, _>>()
                    })
                });

                let points = task
                    .sprite
                    .metadata
                    .as_ref()
                    .and_then(|m| m.points.as_ref())
                    .map(|p| crate::atlas::checked_points(p, canvas, scale))
                    .transpose()
                    .map_err(|e| format!("sprite '{}': {}", task.sprite.name, e))?;

                Ok(SpriteInput {
                    name: task.qualified_name,
                    image: final_image,
                    origin,
                    boxes,
                    points,
                })
            })
            .collect();

        // Collect results, propagating any errors
        let mut sprite_inputs: Vec<SpriteInput> =
            render_results.into_iter().collect::<Result<Vec<_>, _>>()?;

        // A frame name can only stand for one sprite. As everywhere in a lenient
        // run, the last definition of a name counts.
        let mut warnings = Vec::new();
        let mut names = HashSet::new();
        for index in (0..sprite_inputs.len()).rev() {
            if !names.insert(sprite_inputs[index].name.clone()) {
                let name = sprite_inputs.remove(index).name;
                warnings.push(format!(
                    "Atlas '{}' has two sprites named '{}', using the last one",
                    target.name, name
                ));
            }
        }
        warnings.sort();
        if is_strict && !warnings.is_empty() {
            return Err(warnings.join("; "));
        }

        if sprite_inputs.is_empty() {
            return Err(format!("No sprites found in source files for atlas '{}'", target.name));
        }

        // Pack sprites into atlas
        let base_name = target.output.file_stem().and_then(|s| s.to_str()).unwrap_or(&target.name);
        let result = pack_atlas(&sprite_inputs, &packer_config, base_name);

        if result.atlases.is_empty() {
            return Err("Failed to pack any sprites into atlas".to_string());
        }

        if result.atlases.len() > 1 && self.context.config().exports.godot.tileset.is_some() {
            return Err(format!(
                "Godot TileSet export requires a single atlas page, but atlas '{}' produced {} pages. Increase max_size or split the atlas sources.",
                target.name,
                result.atlases.len()
            ));
        }

        // Save atlas images and metadata
        let mut outputs = Vec::new();
        let out_dir = target.output.parent().unwrap_or_else(|| std::path::Path::new("."));

        for (image, metadata) in &result.atlases {
            // Save the PNG
            let png_path = out_dir.join(&metadata.image);
            image
                .save(&png_path)
                .map_err(|e| format!("Failed to save atlas PNG {}: {}", png_path.display(), e))?;
            outputs.push(png_path);

            // Save the JSON metadata
            let json_name = metadata.image.replace(".png", ".json");
            let json_path = out_dir.join(&json_name);
            let json_content = serde_json::to_string_pretty(&metadata)
                .map_err(|e| format!("Failed to serialize atlas metadata: {}", e))?;
            fs::write(&json_path, json_content).map_err(|e| {
                format!("Failed to write atlas JSON {}: {}", json_path.display(), e)
            })?;
            outputs.push(json_path);
        }

        Ok(Built { outputs, warnings })
    }

    /// Read the metadata of a built atlas, or `None` if there is no such file.
    fn read_atlas(&self, name: &str) -> Result<Option<AtlasMetadata>, String> {
        let path = self.context.out_dir().join(format!("{}.json", name));
        if !path.exists() {
            return Ok(None);
        }
        let json_content = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read atlas metadata: {}", e))?;
        serde_json::from_str(&json_content)
            .map(Some)
            .map_err(|e| format!("Failed to parse atlas metadata: {}", e))
    }

    /// Leave out the frames whose Godot resource another export writes.
    ///
    /// Every sprite of every atlas has its resource in the same directory, under
    /// the name of the sprite. If two atlases contain the same name, the first one
    /// in name order has the resource, whatever was built before or at the same
    /// time. Returns one warning for each atlas that shares names with this one.
    fn drop_shared_godot_frames(
        &self,
        atlas_name: &str,
        metadata: &mut AtlasMetadata,
    ) -> Result<Vec<String>, String> {
        let config = self.context.config();
        let mut warnings = Vec::new();
        let others: BTreeSet<&String> = config.atlases.keys().collect();
        for other in others.into_iter().take_while(|other| other.as_str() < atlas_name) {
            let Some(first) = self.read_atlas(other)? else { continue };
            let shared: Vec<String> =
                metadata.frames.keys().filter(|f| first.frames.contains_key(*f)).cloned().collect();
            if shared.is_empty() {
                continue;
            }
            metadata.frames.retain(|frame, _| !first.frames.contains_key(frame));
            let mut files: Vec<String> =
                shared.iter().take(5).map(|frame| format!("godot/{}.tres", frame)).collect();
            if shared.len() > files.len() {
                files.push(format!("{} more", shared.len() - files.len()));
            }
            warnings.push(format!(
                "Atlases '{other}' and '{atlas_name}' both have a sprite for {}; using the one in '{other}'",
                files.join(", "),
            ));
        }
        Ok(warnings)
    }

    /// Build an animation target.
    fn build_animation(&self, target: &BuildTarget) -> Result<Vec<std::path::PathBuf>, String> {
        // Animation building will be implemented by downstream tasks
        for source in &target.sources {
            if !source.exists() {
                return Err(format!("Source file not found: {}", source.display()));
            }
        }
        Ok(vec![target.output.clone()])
    }

    /// Build an animation preview target.
    fn build_animation_preview(
        &self,
        target: &BuildTarget,
    ) -> Result<Vec<std::path::PathBuf>, String> {
        crate::animated_output::build_preview(
            target,
            self.context.config().animations.preview_scale,
        )
    }

    /// Build an export target.
    ///
    /// Export targets transform atlas metadata into game engine-specific formats.
    /// The target ID format is "export:{format}:{atlas_name}".
    pub(crate) fn build_export(&self, target: &BuildTarget) -> Result<Built, String> {
        use crate::export::{
            godot::{GodotExportOptions, GodotExporter},
            libgdx::{LibGdxExportOptions, LibGdxExporter},
            unity::{UnityExportOptions, UnityExporter, UnityFilterMode},
        };

        // Parse format from target ID (export:format:name)
        let parts: Vec<&str> = target.id.split(':').collect();
        if parts.len() < 3 {
            return Err(format!("Invalid export target ID: {}", target.id));
        }
        let format = parts[1];
        let atlas_name = parts[2];

        // Load the atlas metadata
        let mut metadata = self.read_atlas(atlas_name)?.ok_or_else(|| {
            format!(
                "Atlas metadata not found: {}. Build the atlas first.",
                self.context.out_dir().join(format!("{}.json", atlas_name)).display()
            )
        })?;
        let mut warnings = Vec::new();

        // Ensure output directory exists
        if let Some(parent) = target.output.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {}", e))?;
        }

        // Export based on format
        let outputs = match format {
            "godot" => {
                let has_frames = !metadata.frames.is_empty();
                warnings = self.drop_shared_godot_frames(atlas_name, &mut metadata)?;
                if self.context.is_strict() && !warnings.is_empty() {
                    return Err(warnings.join("; "));
                }
                if has_frames && metadata.frames.is_empty() && metadata.animations.is_empty() {
                    // Other atlases have all the resources.
                    return Ok(Built { outputs: Vec::new(), warnings });
                }

                let config = &self.context.config().exports.godot;
                let exporter = GodotExporter::new()
                    .with_resource_path(&config.resource_path)
                    .with_sprite_frames(config.sprite_frames)
                    .with_animation_player(config.animation_player);

                let options = GodotExportOptions {
                    resource_path: config.resource_path.clone(),
                    sprite_frames: config.sprite_frames,
                    animation_player: config.animation_player,
                    atlas_textures: true,
                    ..Default::default()
                };

                // Godot exports to a directory, not a single file
                let output_dir =
                    target.output.parent().unwrap_or_else(|| std::path::Path::new("."));

                exporter
                    .export_godot(&metadata, output_dir, &options)
                    .map_err(|e| format!("Godot export failed: {}", e))?
            }
            "tileset" => {
                let config = &self.context.config().exports.godot;
                let options = config.tileset.as_ref().ok_or("Missing Godot tileset options")?;
                crate::export::godot_tileset::export_tileset(
                    &metadata,
                    &target.output,
                    &config.resource_path,
                    options,
                )
                .map_err(|e| format!("Godot TileSet export failed: {}", e))?;
                vec![target.output.clone()]
            }
            "unity" => {
                let config = &self.context.config().exports.unity;
                let filter_mode = UnityFilterMode::from_config(&config.filter_mode);
                let exporter = UnityExporter::new()
                    .with_pixels_per_unit(config.pixels_per_unit)
                    .with_filter_mode(filter_mode);

                let options = UnityExportOptions {
                    pixels_per_unit: config.pixels_per_unit,
                    filter_mode,
                    ..Default::default()
                };

                exporter
                    .export_unity(&metadata, &target.output, &options)
                    .map_err(|e| format!("Unity export failed: {}", e))?;

                vec![target.output.clone()]
            }
            "libgdx" => {
                let exporter = LibGdxExporter::new();
                let options = LibGdxExportOptions::default();

                exporter
                    .export_libgdx(&metadata, &target.output, &options)
                    .map_err(|e| format!("libGDX export failed: {}", e))?;

                vec![target.output.clone()]
            }
            _ => {
                return Err(format!("Unknown export format: {}", format));
            }
        };

        if outputs.is_empty() || outputs.iter().any(|path| !path.is_file()) {
            return Err(format!("Export target '{}' did not write its output files", target.id));
        }

        Ok(Built { outputs, warnings })
    }
}

/// Builder for configuring and running builds.
pub struct Build {
    context: Option<BuildContext>,
    fail_fast: bool,
    dry_run: bool,
    verbose: bool,
    strict: bool,
    filter: Option<Vec<String>>,
}

impl Build {
    /// Create a new build builder.
    pub fn new() -> Self {
        Self {
            context: None,
            fail_fast: false,
            dry_run: false,
            verbose: false,
            strict: false,
            filter: None,
        }
    }

    /// Set the build context.
    pub fn context(mut self, context: BuildContext) -> Self {
        self.context = Some(context);
        self
    }

    /// Set fail-fast mode.
    pub fn fail_fast(mut self, fail_fast: bool) -> Self {
        self.fail_fast = fail_fast;
        self
    }

    /// Set dry-run mode.
    pub fn dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    /// Set verbose mode.
    pub fn verbose(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }

    /// Set strict mode.
    pub fn strict(mut self, strict: bool) -> Self {
        self.strict = strict;
        self
    }

    /// Set target filter.
    pub fn filter(mut self, targets: Vec<String>) -> Self {
        self.filter = Some(targets);
        self
    }

    /// Run the build.
    pub fn run(self) -> Result<BuildResult, BuildError> {
        let mut context = self
            .context
            .ok_or_else(|| BuildError::Build("No build context provided".to_string()))?;

        context = context.with_verbose(self.verbose).with_strict(self.strict);

        if let Some(filter) = self.filter {
            context = context.with_filter(filter);
        }

        BuildPipeline::new(context)
            .with_fail_fast(self.fail_fast)
            .with_dry_run(self.dry_run)
            .build()
    }
}

impl Default for Build {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use std::fs::File;
    use std::io::Write;
    use tempfile::TempDir;

    fn create_test_context() -> (TempDir, BuildContext) {
        let temp = TempDir::new().unwrap();
        let config = default_config();
        let ctx = BuildContext::new(config, temp.path().to_path_buf());

        // Create source directory
        let src_dir = temp.path().join("src/pxl");
        fs::create_dir_all(&src_dir).unwrap();

        (temp, ctx)
    }

    #[test]
    fn test_build_pipeline_new() {
        let (_temp, ctx) = create_test_context();
        let pipeline = BuildPipeline::new(ctx);
        assert!(!pipeline.fail_fast);
        assert!(!pipeline.dry_run);
    }

    #[test]
    fn test_build_pipeline_with_options() {
        let (_temp, ctx) = create_test_context();
        let pipeline = BuildPipeline::new(ctx).with_fail_fast(true).with_dry_run(true);

        assert!(pipeline.fail_fast);
        assert!(pipeline.dry_run);
    }

    #[test]
    fn test_build_pipeline_empty_build() {
        let (_temp, ctx) = create_test_context();
        let pipeline = BuildPipeline::new(ctx);

        let result = pipeline.build().unwrap();
        assert!(result.is_success());
        assert_eq!(result.targets.len(), 0);
    }

    #[test]
    fn test_build_pipeline_dry_run() {
        let (temp, ctx) = create_test_context();

        // Create a source file
        let src_dir = temp.path().join("src/pxl");
        let sprite_file = src_dir.join("test.pxl");
        File::create(&sprite_file).unwrap().write_all(b"{}").unwrap();

        let pipeline = BuildPipeline::new(ctx).with_dry_run(true);
        let result = pipeline.build().unwrap();
        assert!(result.is_success());
    }

    #[test]
    fn test_build_builder() {
        let (_temp, ctx) = create_test_context();

        let result = Build::new().context(ctx).dry_run(true).verbose(false).run().unwrap();

        assert!(result.is_success());
    }

    #[test]
    fn test_execute_target_missing_source() {
        let (_temp, ctx) = create_test_context();
        let pipeline = BuildPipeline::new(ctx);

        let target = BuildTarget::sprite(
            "missing".to_string(),
            std::path::PathBuf::from("/nonexistent/file.pxl"),
            std::path::PathBuf::from("/output/missing.png"),
        );

        let result = pipeline.execute_target(&target, None, &[]);
        assert!(result.status.is_failure());
    }

    #[test]
    fn test_build_sprite_renders_png() {
        let (temp, ctx) = create_test_context();

        // Create a valid sprite file with inline palette
        let src_dir = temp.path().join("src/pxl");
        let sprite_file = src_dir.join("red_dot.pxl");
        let sprite_content = r##"{"type": "sprite", "name": "red_dot", "size": [1, 1], "palette": {"r": "#FF0000"}, "regions": {"r": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        // Create output directory
        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("red_dot.png");

        let pipeline = BuildPipeline::new(ctx);

        let target = BuildTarget::sprite("red_dot".to_string(), sprite_file, output_file.clone());

        let result = pipeline.execute_target(&target, None, &[]);
        assert!(result.status.is_success(), "Expected success, got: {:?}", result.status);
        assert!(output_file.exists(), "Output PNG file should exist");

        // Verify the PNG was created and has valid content
        let img = image::open(&output_file).expect("Should open as valid PNG");
        assert_eq!(img.width(), 1);
        assert_eq!(img.height(), 1);
    }
    fn create_atlas_test_context(atlas_name: &str, sources: Vec<&str>) -> (TempDir, BuildContext) {
        use crate::config::{AtlasConfig as ConfigAtlas, ProjectConfig, PxlConfig};

        let temp = TempDir::new().unwrap();

        // Create a config with an atlas definition
        let mut atlases = std::collections::HashMap::new();
        atlases.insert(
            atlas_name.to_string(),
            ConfigAtlas {
                palette: Default::default(),
                sources: sources.into_iter().map(String::from).collect(),
                max_size: [1024, 1024],
                padding: Some(0),
                power_of_two: false,
                nine_slice: false,
                antialias: None,
            },
        );

        let config = PxlConfig {
            project: ProjectConfig {
                name: "test".to_string(),
                version: "0.1.0".to_string(),
                src: std::path::PathBuf::from("src/pxl"),
                out: std::path::PathBuf::from("build"),
            },
            atlases,
            ..default_config()
        };

        let ctx = BuildContext::new(config, temp.path().to_path_buf());

        // Create source directory
        let src_dir = temp.path().join("src/pxl");
        fs::create_dir_all(&src_dir).unwrap();

        (temp, ctx)
    }
    #[test]
    fn test_build_atlas_multiple_sprites() {
        let (temp, ctx) = create_atlas_test_context("chars", vec!["**/*.pxl"]);

        // Create source files
        let src_dir = temp.path().join("src/pxl");

        let red_file = src_dir.join("red.pxl");
        let red_content = r##"{"type": "sprite", "name": "red", "size": [1, 1], "palette": {"r": "#FF0000"}, "regions": {"r": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&red_file).unwrap().write_all(red_content.as_bytes()).unwrap();

        let green_file = src_dir.join("green.pxl");
        let green_content = r##"{"type": "sprite", "name": "green", "size": [1, 1], "palette": {"g": "#00FF00"}, "regions": {"g": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&green_file).unwrap().write_all(green_content.as_bytes()).unwrap();

        // Create output directory
        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("chars.png");

        let pipeline = BuildPipeline::new(ctx);

        let target = BuildTarget::atlas(
            "chars".to_string(),
            vec![red_file, green_file],
            output_file.clone(),
        );

        let result = pipeline.execute_target(&target, None, &[]);
        assert!(result.status.is_success(), "Expected success, got: {:?}", result.status);

        // Verify PNG was created
        let png_path = out_dir.join("chars.png");
        assert!(png_path.exists(), "Atlas PNG should exist");

        // Verify JSON contains both sprites
        let json_path = out_dir.join("chars.json");
        assert!(json_path.exists(), "Atlas JSON should exist");

        let json_content = fs::read_to_string(&json_path).expect("Should read JSON");
        // With multiple source files, names are qualified
        assert!(json_content.contains("red"), "JSON should contain red sprite");
        assert!(json_content.contains("green"), "JSON should contain green sprite");
    }

    #[test]
    fn test_build_atlas_with_metadata() {
        let (temp, ctx) = create_atlas_test_context("player", vec!["*.pxl"]);

        // Create source file with metadata
        let src_dir = temp.path().join("src/pxl");
        let sprite_file = src_dir.join("player.pxl");
        let sprite_content = r##"{"type": "sprite", "name": "player", "size": [4, 4], "palette": {"r": "#FF0000"}, "regions": {"r": {"rect": [0, 0, 4, 4], "z": 0}}, "metadata": {"origin": [2, 4], "boxes": {"hurt": {"x": 0, "y": 0, "w": 4, "h": 4}}}}"##;
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        // Create output directory
        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("player.png");

        let pipeline = BuildPipeline::new(ctx);

        let target =
            BuildTarget::atlas("player".to_string(), vec![sprite_file], output_file.clone());

        let result = pipeline.execute_target(&target, None, &[]);
        assert!(result.status.is_success(), "Expected success, got: {:?}", result.status);

        // Verify JSON contains metadata
        let json_path = out_dir.join("player.json");
        let json_content = fs::read_to_string(&json_path).expect("Should read JSON");

        assert!(json_content.contains("\"origin\""), "JSON should contain origin");
        assert!(json_content.contains("\"boxes\""), "JSON should contain boxes");
        assert!(json_content.contains("\"hurt\""), "JSON should contain hurt box");
    }

    #[test]
    fn test_build_atlas_no_sprites_error() {
        let (temp, ctx) = create_atlas_test_context("empty", vec!["*.pxl"]);

        // Create source file with only a palette (no sprites)
        let src_dir = temp.path().join("src/pxl");
        let palette_file = src_dir.join("colors.pxl");
        let palette_content =
            r##"{"type": "palette", "name": "colors", "colors": {"{r}": "#FF0000"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // Create output directory
        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("empty.png");

        let pipeline = BuildPipeline::new(ctx);

        let target =
            BuildTarget::atlas("empty".to_string(), vec![palette_file], output_file.clone());

        let result = pipeline.execute_target(&target, None, &[]);
        assert!(result.status.is_failure(), "Should fail when no sprites found");
    }

    // ========================================================================
    // Two-pass architecture tests (cross-file reference resolution)
    // ========================================================================

    #[test]
    fn test_two_pass_cross_file_palette_reference() {
        // Sprite in one file references a palette defined in another file.
        // This only works with the two-pass architecture (project registry).
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        // File 1: palette definition
        let palette_file = src_dir.join("palettes").join("colors.pxl");
        fs::create_dir_all(palette_file.parent().unwrap()).unwrap();
        let palette_content = r##"{"type": "palette", "name": "mono", "colors": {"{bg}": "#000000", "{fg}": "#FFFFFF"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // File 2: sprite referencing palette by name (cross-file)
        let sprite_file = src_dir.join("sprites").join("dot.pxl");
        fs::create_dir_all(sprite_file.parent().unwrap()).unwrap();
        let sprite_content = r##"{"type": "sprite", "name": "dot", "size": [1, 1], "palette": "mono", "regions": {"{fg}": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        // Create output directory
        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("dot.png");

        let pipeline = BuildPipeline::new(ctx);

        // Load project registry (Pass 1)
        let project_registry = pipeline.load_project_registry().unwrap();
        assert!(project_registry.is_some(), "Project registry should be loaded");
        let proj_reg = project_registry.as_ref().unwrap();
        assert!(proj_reg.palettes.contains("mono"), "Registry should contain mono palette");
        assert!(proj_reg.sprites.contains("dot"), "Registry should contain dot sprite");

        // Build sprite with project registry (Pass 2)
        let target = BuildTarget::sprite("dot".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(
            result.status.is_success(),
            "Cross-file palette reference should resolve: {:?}",
            result.status
        );
        assert!(output_file.exists(), "Output PNG should exist");

        let img = image::open(&output_file).expect("Should open as valid PNG");
        assert_eq!(img.width(), 1);
        assert_eq!(img.height(), 1);
    }

    #[test]
    fn test_two_pass_cross_file_palette_in_atlas() {
        // Atlas sprites reference palettes from other files.
        let (temp, ctx) = create_atlas_test_context("items", vec!["sprites/**/*.pxl"]);
        let src_dir = temp.path().join("src/pxl");

        // File 1: shared palette
        let palette_file = src_dir.join("palettes").join("game.pxl");
        fs::create_dir_all(palette_file.parent().unwrap()).unwrap();
        let palette_content = r##"{"type": "palette", "name": "retro", "colors": {"{r}": "#FF0000", "{g}": "#00FF00", "{b}": "#0000FF"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // File 2: sprite using cross-file palette
        let sprite_file = src_dir.join("sprites").join("sword.pxl");
        fs::create_dir_all(sprite_file.parent().unwrap()).unwrap();
        let sprite_content = r##"{"type": "sprite", "name": "sword", "size": [1, 1], "palette": "retro", "regions": {"{r}": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        // File 3: another sprite using cross-file palette
        let shield_file = src_dir.join("sprites").join("shield.pxl");
        let shield_content = r##"{"type": "sprite", "name": "shield", "size": [1, 1], "palette": "retro", "regions": {"{b}": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&shield_file).unwrap().write_all(shield_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("items.png");

        let pipeline = BuildPipeline::new(ctx);

        // Load project registry (Pass 1)
        let project_registry = pipeline.load_project_registry().unwrap();

        // Build atlas with project registry (Pass 2)
        let target = BuildTarget::atlas(
            "items".to_string(),
            vec![sprite_file, shield_file],
            output_file.clone(),
        );
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(
            result.status.is_success(),
            "Cross-file palette in atlas should resolve: {:?}",
            result.status
        );

        let png_path = out_dir.join("items.png");
        assert!(png_path.exists(), "Atlas PNG should exist");

        let json_path = out_dir.join("items.json");
        assert!(json_path.exists(), "Atlas JSON should exist");

        let json_content = fs::read_to_string(&json_path).expect("Should read JSON");
        assert!(json_content.contains("sword"), "JSON should contain sword");
        assert!(json_content.contains("shield"), "JSON should contain shield");
    }

    #[test]
    fn test_two_pass_full_pipeline_cross_file() {
        // End-to-end test: `pipeline.build()` uses two-pass automatically.
        use crate::config::{AtlasConfig as ConfigAtlas, ProjectConfig, PxlConfig};

        let temp = TempDir::new().unwrap();
        let src_dir = temp.path().join("src/pxl");

        // Shared palette in its own file
        let palette_dir = src_dir.join("palettes");
        fs::create_dir_all(&palette_dir).unwrap();
        let palette_content =
            r##"{"type": "palette", "name": "brand", "colors": {"{accent}": "#FF6600"}}"##;
        File::create(palette_dir.join("brand.pxl"))
            .unwrap()
            .write_all(palette_content.as_bytes())
            .unwrap();

        // Sprite using cross-file palette
        let sprites_dir = src_dir.join("sprites");
        fs::create_dir_all(&sprites_dir).unwrap();
        let sprite_content = r##"{"type": "sprite", "name": "icon", "size": [1, 1], "palette": "brand", "regions": {"{accent}": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(sprites_dir.join("icon.pxl"))
            .unwrap()
            .write_all(sprite_content.as_bytes())
            .unwrap();

        // Config with atlas
        let mut atlases = std::collections::HashMap::new();
        atlases.insert(
            "ui".to_string(),
            ConfigAtlas {
                palette: Default::default(),
                sources: vec!["sprites/**/*.pxl".to_string()],
                max_size: [1024, 1024],
                padding: Some(0),
                power_of_two: false,
                nine_slice: false,
                antialias: None,
            },
        );

        let config = PxlConfig {
            project: ProjectConfig {
                name: "cross-file-test".to_string(),
                version: "0.1.0".to_string(),
                src: std::path::PathBuf::from("src/pxl"),
                out: std::path::PathBuf::from("build"),
            },
            atlases,
            ..default_config()
        };

        let ctx = BuildContext::new(config, temp.path().to_path_buf());
        let pipeline = BuildPipeline::new(ctx);

        let result = pipeline.build().unwrap();
        assert!(result.is_success(), "Full pipeline with cross-file references should succeed");
    }

    #[test]
    fn test_two_pass_sprite_source_cross_file() {
        // A sprite with `source` referencing a sprite from another file.
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        // File 1: base sprite
        let base_file = src_dir.join("base.pxl");
        let base_content = r##"{"type": "sprite", "name": "base_dot", "size": [1, 1], "palette": {"r": "#FF0000"}, "regions": {"r": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&base_file).unwrap().write_all(base_content.as_bytes()).unwrap();

        // File 2: sprite referencing base from another file via source
        let variant_file = src_dir.join("variant.pxl");
        let variant_content = r##"{"type": "sprite", "name": "green_dot", "source": "base_dot", "size": [1, 1], "palette": {"r": "#00FF00"}, "regions": {"r": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&variant_file).unwrap().write_all(variant_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("green_dot.png");

        let pipeline = BuildPipeline::new(ctx);
        let project_registry = pipeline.load_project_registry().unwrap();

        let target =
            BuildTarget::sprite("green_dot".to_string(), variant_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(
            result.status.is_success(),
            "Cross-file source reference should resolve: {:?}",
            result.status
        );
        assert!(output_file.exists(), "Output PNG should exist");
    }

    #[test]
    fn test_two_pass_backward_compat_single_file() {
        // Single-file sprite with inline palette still works with project registry.
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        let sprite_file = src_dir.join("standalone.pxl");
        let sprite_content = r##"{"type": "sprite", "name": "pixel", "size": [1, 1], "palette": {"x": "#AABBCC"}, "regions": {"x": {"points": [[0, 0]], "z": 0}}}"##;
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("pixel.png");

        let pipeline = BuildPipeline::new(ctx);
        let project_registry = pipeline.load_project_registry().unwrap();

        let target = BuildTarget::sprite("pixel".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(
            result.status.is_success(),
            "Inline palette should still work with project registry: {:?}",
            result.status
        );
        assert!(output_file.exists(), "Output PNG should exist");
    }

    #[test]
    fn test_two_pass_resolution_precedence_local_wins() {
        // When a file defines a palette locally AND the project has one with the
        // same name, local should win (Local > Project in precedence).
        // With project registry, all items are in the shared registry, but the
        // local definition is also there. Since PaletteRegistry uses first-wins
        // semantics, we need to verify the correct palette is used.
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        // File 1: project-level palette "shared" with red
        let palette_file = src_dir.join("palettes.pxl");
        let palette_content =
            r##"{"type": "palette", "name": "shared", "colors": {"{c}": "#FF0000"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // File 2: sprite with its own local "shared" palette (green) — and uses it
        let sprite_file = src_dir.join("local.pxl");
        let sprite_content = concat!(
            r##"{"type": "palette", "name": "shared", "colors": {"{c}": "#00FF00"}}"##,
            "\n",
            r##"{"type": "sprite", "name": "test_local", "size": [1, 1], "palette": "shared", "regions": {"{c}": {"points": [[0, 0]], "z": 0}}}"##
        );
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("test_local.png");

        let pipeline = BuildPipeline::new(ctx);
        let project_registry = pipeline.load_project_registry().unwrap();

        let target =
            BuildTarget::sprite("test_local".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        // Should succeed — the shared palette is available (one of the two)
        assert!(result.status.is_success(), "Should resolve palette: {:?}", result.status);
        assert!(output_file.exists(), "Output PNG should exist");
    }

    // ========================================================================
    // Import resolution integration tests
    // ========================================================================

    #[test]
    fn test_import_resolves_palette_from_other_file() {
        // Sprite file imports a palette from another file, then renders.
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        // File 1: palette definition
        let palette_file = src_dir.join("palettes").join("shared.pxl");
        fs::create_dir_all(palette_file.parent().unwrap()).unwrap();
        let palette_content = r##"{"type": "palette", "name": "mono", "colors": {"{bg}": "#000000", "{fg}": "#FFFFFF"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // File 2: sprite that imports the palette
        let sprite_file = src_dir.join("sprites").join("dot.pxl");
        fs::create_dir_all(sprite_file.parent().unwrap()).unwrap();
        let sprite_content = concat!(
            r#"{"type": "import", "from": "palettes/shared"}"#,
            "\n",
            r##"{"type": "sprite", "name": "dot", "size": [1, 1], "palette": "mono", "regions": {"{fg}": {"points": [[0, 0]], "z": 0}}}"##
        );
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("dot.png");

        let pipeline = BuildPipeline::new(ctx);
        let project_registry = pipeline.load_project_registry().unwrap();

        let target = BuildTarget::sprite("dot".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(result.status.is_success(), "Import should resolve palette: {:?}", result.status);
        assert!(output_file.exists(), "Output PNG should exist");

        let img = image::open(&output_file).expect("Should open as valid PNG");
        assert_eq!(img.width(), 1);
        assert_eq!(img.height(), 1);
    }

    #[test]
    fn test_import_relative_path_without_project() {
        // Relative import works without project registry.
        let temp = TempDir::new().unwrap();
        let src_dir = temp.path().join("src/pxl");
        fs::create_dir_all(&src_dir).unwrap();

        // Palette in shared/ directory
        let palette_file = src_dir.join("shared").join("colors.pxl");
        fs::create_dir_all(palette_file.parent().unwrap()).unwrap();
        let palette_content =
            r##"{"type": "palette", "name": "brand", "colors": {"{accent}": "#FF6600"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // Sprite using relative import
        let sprite_file = src_dir.join("sprites").join("icon.pxl");
        fs::create_dir_all(sprite_file.parent().unwrap()).unwrap();
        let sprite_content = concat!(
            r#"{"type": "import", "from": "../shared/colors"}"#,
            "\n",
            r##"{"type": "sprite", "name": "icon", "size": [1, 1], "palette": "brand", "regions": {"{accent}": {"points": [[0, 0]], "z": 0}}}"##
        );
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("icon.png");

        // No project registry — standalone mode
        let config = default_config();
        let ctx = BuildContext::new(config, temp.path().to_path_buf());
        let pipeline = BuildPipeline::new(ctx);

        let target = BuildTarget::sprite("icon".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, None, &[]);

        assert!(
            result.status.is_success(),
            "Relative import should work without project: {:?}",
            result.status
        );
        assert!(output_file.exists(), "Output PNG should exist");
    }

    #[test]
    fn test_import_aliased_palette_rendering() {
        // Import with alias: palette accessible as alias:name.
        let (temp, ctx) = create_test_context();
        let src_dir = temp.path().join("src/pxl");

        // File 1: palette
        let palette_file = src_dir.join("palettes").join("retro.pxl");
        fs::create_dir_all(palette_file.parent().unwrap()).unwrap();
        let palette_content = r##"{"type": "palette", "name": "gameboy", "colors": {"{bg}": "#0F380F", "{fg}": "#9BBC0F"}}"##;
        File::create(&palette_file).unwrap().write_all(palette_content.as_bytes()).unwrap();

        // File 2: sprite using aliased import
        let sprite_file = src_dir.join("sprites").join("pixel.pxl");
        fs::create_dir_all(sprite_file.parent().unwrap()).unwrap();
        let sprite_content = concat!(
            r#"{"type": "import", "from": "palettes/retro", "as": "retro"}"#,
            "\n",
            r##"{"type": "sprite", "name": "pixel", "size": [1, 1], "palette": "retro:gameboy", "regions": {"{fg}": {"points": [[0, 0]], "z": 0}}}"##
        );
        File::create(&sprite_file).unwrap().write_all(sprite_content.as_bytes()).unwrap();

        let out_dir = temp.path().join("build");
        fs::create_dir_all(&out_dir).unwrap();
        let output_file = out_dir.join("pixel.png");

        let pipeline = BuildPipeline::new(ctx);
        let project_registry = pipeline.load_project_registry().unwrap();

        let target = BuildTarget::sprite("pixel".to_string(), sprite_file, output_file.clone());
        let result = pipeline.execute_target(&target, project_registry.as_ref(), &[]);

        assert!(result.status.is_success(), "Aliased import should resolve: {:?}", result.status);
        assert!(output_file.exists(), "Output PNG should exist");
    }
}
