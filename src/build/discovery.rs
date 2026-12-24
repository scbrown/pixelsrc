//! Source file discovery for the build system.
//!
//! Discovers `.pxl` and `.jsonl` source files based on glob patterns
//! from the configuration.

use crate::animated_output::AnimationFormat;
use crate::build::{BuildContext, BuildPlan, BuildTarget};
use crate::config::{AnimationsConfig, AtlasConfig};
use glob::glob;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Error during source discovery.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DiscoveryError {
    /// Invalid glob pattern
    #[error("Invalid glob pattern '{0}': {1}")]
    InvalidPattern(String, glob::PatternError),
    /// IO error during file enumeration
    #[error("IO error during discovery: {0}")]
    Io(#[from] std::io::Error),
}

/// Discover source files matching a glob pattern.
///
/// # Arguments
/// - `base_dir` - Base directory to resolve patterns from
/// - `pattern` - Glob pattern to match. A trailing `**` matches every file below
///   that directory.
///
/// # Returns
/// List of matching file paths.
pub fn discover_files(base_dir: &Path, pattern: &str) -> Result<Vec<PathBuf>, DiscoveryError> {
    let mut full_pattern = base_dir.join(pattern);
    if full_pattern.ends_with("**") {
        // On its own, a trailing `**` matches directories but no files.
        full_pattern.push("*");
    }
    let pattern_str = full_pattern.to_string_lossy();

    let paths =
        glob(&pattern_str).map_err(|e| DiscoveryError::InvalidPattern(pattern.to_string(), e))?;

    let mut files = Vec::new();
    for entry in paths {
        match entry {
            Ok(path) => {
                if path.is_file() && is_pxl_file(&path) {
                    files.push(path);
                }
            }
            Err(e) => {
                // Log but continue on glob errors
                eprintln!("Warning: error reading path: {}", e);
            }
        }
    }

    files.sort();
    Ok(files)
}

/// Check if a path is a pixelsrc source file.
fn is_pxl_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("pxl") | Some("jsonl") => true,
        _ => false,
    }
}

/// Discover all source files from config patterns.
///
/// Returns a deduplicated list of all source files found.
pub fn discover_all_sources(ctx: &BuildContext) -> Result<Vec<PathBuf>, DiscoveryError> {
    let mut all_files = HashSet::new();
    let src_dir = ctx.src_dir();

    // Discover files from atlas configs
    for atlas_config in ctx.config().atlases.values() {
        for pattern in &atlas_config.sources {
            let files = discover_files(&src_dir, pattern)?;
            all_files.extend(files);
        }
    }

    // Discover files from animation config
    for pattern in &ctx.config().animations.sources {
        let files = discover_files(&src_dir, pattern)?;
        all_files.extend(files);
    }

    // If no patterns defined, discover all pxl files in src
    if all_files.is_empty() {
        let files = discover_files(&src_dir, "**/*.pxl")?;
        all_files.extend(files);
        let files = discover_files(&src_dir, "**/*.jsonl")?;
        all_files.extend(files);
    }

    let mut result: Vec<_> = all_files.into_iter().collect();
    result.sort();
    Ok(result)
}

/// Create a build plan from the configuration and discovered sources.
///
/// Analyzes the configuration to create build targets for:
/// - Atlases defined in `[atlases.*]`
/// - Animations matching animation patterns
/// - Exports for enabled export targets
pub fn create_build_plan(ctx: &BuildContext) -> Result<BuildPlan, DiscoveryError> {
    let mut plan = BuildPlan::new();
    let src_dir = ctx.src_dir();
    let out_dir = ctx.out_dir();

    if !ctx.config().images.is_empty() {
        let sources = discover_files(&src_dir, "**/*")?;
        for (index, image) in ctx.config().images.iter().enumerate() {
            plan.add_target(BuildTarget {
                id: format!("image:{index}"),
                kind: crate::build::TargetKind::Image,
                name: index.to_string(),
                sources: sources.clone(),
                output: ctx.project_root().join(&image.out),
                dependencies: vec![],
            });
        }
    }

    // Create atlas targets in name order: which atlas has a Godot resource that
    // two of them could write must not depend on the order of a hash map.
    let atlases: BTreeMap<_, _> = ctx.config().atlases.iter().collect();
    for (name, atlas_config) in &atlases {
        let sources = discover_atlas_sources(&src_dir, atlas_config)?;
        let output = out_dir.join(format!("{}.png", name));
        plan.add_target(BuildTarget::atlas(name.to_string(), sources, output));

        // Keep empty declared targets so execution reports the missing sprites.
        let earlier: Vec<&str> =
            atlases.keys().map(|other| other.as_str()).take_while(|other| other != name).collect();
        add_export_targets(&mut plan, ctx, name, &earlier);
    }

    // Create animation targets
    let animations = &ctx.config().animations;
    let preview_extension = match animations.preview_format {
        AnimationFormat::Gif => "gif",
        AnimationFormat::Apng => "png",
        AnimationFormat::Webp => "webp",
    };
    // An APNG preview has the name that the sheet has otherwise.
    let sheet_suffix = if animations.preview && preview_extension == "png" { "_sheet" } else { "" };

    // Files with the same name in different directories share one target.
    let mut anim_sources: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for source in discover_animation_sources(ctx)? {
        let name = source.file_stem().and_then(|s| s.to_str()).unwrap_or("unnamed").to_string();
        anim_sources.entry(name).or_default().push(source);
    }
    // Keep a declared target without files, so that execution reports it.
    if anim_sources.is_empty() && animations.sources != AnimationsConfig::default().sources {
        anim_sources.insert("none".to_string(), Vec::new());
    }
    for (name, sources) in anim_sources {
        let directory = out_dir.join("animations");
        let sheet = directory.join(format!("{name}{sheet_suffix}.png"));
        let mut target = BuildTarget::animation(name.clone(), PathBuf::new(), sheet);
        target.sources = sources.clone();
        plan.add_target(target);

        if animations.preview {
            let preview = directory.join(format!("{name}.{preview_extension}"));
            let mut target = BuildTarget::animation_preview(name, PathBuf::new(), preview);
            target.sources = sources;
            plan.add_target(target);
        }
    }

    Ok(plan)
}

/// Discover sources for an atlas configuration.
fn discover_atlas_sources(
    src_dir: &Path,
    config: &AtlasConfig,
) -> Result<Vec<PathBuf>, DiscoveryError> {
    let mut all_files = HashSet::new();

    for pattern in &config.sources {
        let files = discover_files(src_dir, pattern)?;
        all_files.extend(files);
    }

    let mut result: Vec<_> = all_files.into_iter().collect();
    result.sort();
    Ok(result)
}

/// Discover animation source files.
fn discover_animation_sources(ctx: &BuildContext) -> Result<Vec<PathBuf>, DiscoveryError> {
    let src_dir = ctx.src_dir();
    let mut all_files = HashSet::new();

    for pattern in &ctx.config().animations.sources {
        let files = discover_files(&src_dir, pattern)?;
        all_files.extend(files);
    }

    let mut result: Vec<_> = all_files.into_iter().collect();
    result.sort();
    Ok(result)
}

/// Add export targets for an atlas.
///
/// Note: Generic JSON export is NOT added here because `build_atlas` already
/// produces JSON alongside PNG as the native atlas format. The exports here
/// are for engine-specific formats that transform the atlas metadata.
///
/// `earlier` names the atlases before this one. The Godot export leaves out the
/// resources that they write, so it depends on them as well.
fn add_export_targets(
    plan: &mut BuildPlan,
    ctx: &BuildContext,
    atlas_name: &str,
    earlier: &[&str],
) {
    let out_dir = ctx.out_dir();
    let exports = &ctx.config().exports;

    // Godot export
    if exports.godot.enabled {
        let output = out_dir.join("godot").join(format!("{}.tres", atlas_name));
        let mut target = BuildTarget::export(atlas_name.to_string(), "godot".to_string(), output);
        for name in earlier.iter().chain([&atlas_name]) {
            target.dependencies.push(format!("atlas:{}", name));
            target.sources.push(out_dir.join(format!("{}.json", name)));
        }
        plan.add_target(target);
    }

    if exports.godot.tileset.is_some() {
        let output = out_dir.join("godot").join(format!("{}_tileset.tres", atlas_name));
        let target = BuildTarget::export(atlas_name.to_string(), "tileset".to_string(), output)
            .with_dependency(format!("atlas:{}", atlas_name));
        plan.add_target(target);
    }

    // Unity export
    if exports.unity.enabled {
        let output = out_dir.join("unity").join(format!("{}.asset", atlas_name));
        let mut target = BuildTarget::export(atlas_name.to_string(), "unity".to_string(), output)
            .with_dependency(format!("atlas:{}", atlas_name));
        target.sources.push(out_dir.join(format!("{}.json", atlas_name)));
        plan.add_target(target);
    }

    // libGDX export
    if exports.libgdx.enabled {
        let output = out_dir.join("libgdx").join(format!("{}.atlas", atlas_name));
        let mut target = BuildTarget::export(atlas_name.to_string(), "libgdx".to_string(), output)
            .with_dependency(format!("atlas:{}", atlas_name));
        target.sources.push(out_dir.join(format!("{}.json", atlas_name)));
        plan.add_target(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use tempfile::TempDir;

    fn create_test_file(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        File::create(&path).unwrap().write_all(b"{}").unwrap();
        path
    }

    #[test]
    fn test_discover_files_simple() {
        let temp = TempDir::new().unwrap();
        create_test_file(temp.path(), "sprite.pxl");
        create_test_file(temp.path(), "other.txt");

        let files = discover_files(temp.path(), "*.pxl").unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].ends_with("sprite.pxl"));
    }

    #[test]
    fn test_discover_files_recursive() {
        let temp = TempDir::new().unwrap();
        create_test_file(temp.path(), "a.pxl");
        create_test_file(temp.path(), "sub/b.pxl");
        create_test_file(temp.path(), "sub/deep/c.pxl");

        let files = discover_files(temp.path(), "**/*.pxl").unwrap();
        assert_eq!(files.len(), 3);
    }

    #[test]
    fn test_discover_files_below_a_directory() {
        let temp = TempDir::new().unwrap();
        create_test_file(temp.path(), "a.pxl");
        create_test_file(temp.path(), "sub/b.pxl");
        create_test_file(temp.path(), "sub/deep/c.pxl");

        assert_eq!(discover_files(temp.path(), "sub/**").unwrap().len(), 2);
        assert_eq!(discover_files(temp.path(), "**").unwrap().len(), 3);
    }

    #[test]
    fn test_discover_files_jsonl() {
        let temp = TempDir::new().unwrap();
        create_test_file(temp.path(), "sprite.jsonl");

        let files = discover_files(temp.path(), "*.jsonl").unwrap();
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn test_discover_files_no_match() {
        let temp = TempDir::new().unwrap();
        create_test_file(temp.path(), "sprite.png");

        let files = discover_files(temp.path(), "*.pxl").unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn test_is_pxl_file() {
        assert!(is_pxl_file(Path::new("sprite.pxl")));
        assert!(is_pxl_file(Path::new("sprite.jsonl")));
        assert!(!is_pxl_file(Path::new("sprite.png")));
        assert!(!is_pxl_file(Path::new("sprite.json")));
    }

    #[test]
    fn test_build_plan_creation() {
        use crate::config::default_config;

        let temp = TempDir::new().unwrap();
        let config = default_config();
        let ctx = BuildContext::new(config, temp.path().to_path_buf());

        // Create source directory
        let src_dir = temp.path().join("src/pxl");
        fs::create_dir_all(&src_dir).unwrap();

        let plan = create_build_plan(&ctx).unwrap();
        // With default config and no sources, plan should be empty
        assert!(plan.is_empty());
    }
}
