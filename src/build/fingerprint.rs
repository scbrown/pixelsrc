//! What a target depends on besides its own source files.
//!
//! The manifest stores the fingerprint of each target. When a setting changes that has
//! an effect on the target, or another file that it may use, the fingerprint changes
//! and the target is built again. A new setting that affects an output belongs here.

use crate::build::{atlas_pages, discover_files, BuildContext, BuildTarget, TargetKind};
use serde_json::json;

/// A hash of every source file of the project and its installed dependencies.
///
/// Sprites, palettes and animations may refer to definitions in any of them.
pub(crate) fn project_files(ctx: &BuildContext) -> String {
    let mut directories = vec![ctx.src_dir()];
    // Each one by its own path: they can be links, which a recursive search skips.
    let mut dependencies: Vec<_> = ctx.config().dependencies.keys().collect();
    dependencies.sort();
    let installed = ctx.project_root().join(".pxl").join("deps");
    directories.extend(dependencies.into_iter().map(|name| installed.join(name)));
    let mut state = Vec::new();
    for directory in directories {
        for file in discover_files(&directory, "**").unwrap_or_default() {
            let hash = crate::build::manifest::hash_file(&file).unwrap_or_default();
            state.extend(format!("{}\0{}\0", file.display(), hash).into_bytes());
        }
    }
    format!("{:016x}", crate::build::manifest::fnv1a_hash(&state))
}

/// The settings and other inputs that decide what `target` looks like.
pub(crate) fn of(ctx: &BuildContext, target: &BuildTarget, project_files: &str) -> String {
    let config = ctx.config();
    let inputs = match target.kind {
        TargetKind::Image => return crate::build::images::options(ctx, target),
        TargetKind::Sprite => json!([config.defaults.scale, project_files]),
        TargetKind::Atlas => {
            let atlas = config.atlases.get(&target.name);
            // The other settings decide which warnings a build of the atlas gives.
            json!([
                config.defaults,
                atlas,
                config.exports.generic,
                config.exports.godot,
                config.exports.unity,
                project_files
            ])
        }
        TargetKind::Animation => {
            json!([config.defaults, config.animations.sheet_layout, project_files])
        }
        TargetKind::AnimationPreview => json!([config.animations.preview_scale, project_files]),
        TargetKind::Export => {
            // The manifest compares the first page of an atlas, not the others.
            let pages = |name: &str| atlas_pages::read(&ctx.out_dir(), name).ok().flatten();
            let earlier: Vec<_> = target
                .dependencies
                .iter()
                .filter_map(|dependency| dependency.strip_prefix("atlas:"))
                .map(|name| (name, pages(name)))
                .collect();
            json!([config.exports, earlier])
        }
    };
    let inputs = json!([target.output, inputs]).to_string();
    format!("{:016x}", crate::build::manifest::fnv1a_hash(inputs.as_bytes()))
}
