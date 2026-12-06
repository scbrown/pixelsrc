//! Godot 4 TileSet resources for uniformly sized, grid-aligned atlas frames.

use crate::atlas::AtlasMetadata;
use crate::export::{ExportError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

/// Options for a Godot TileSet atlas source.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TileSetOptions {
    /// Tile dimensions in pixels; frames must have this size and align to this grid.
    pub tile_size: [u32; 2],
}

/// Generate a Godot 4 TileSet with atlas source ID 0 and alternative ID 0.
///
/// Rejects frames that cannot be represented by a uniform atlas grid.
pub fn generate_tileset(
    metadata: &AtlasMetadata,
    resource_path: &str,
    options: &TileSetOptions,
) -> Result<String> {
    let [w, h] = options.tile_size;
    if w == 0 || h == 0 || w > i32::MAX as u32 || h > i32::MAX as u32 {
        return Err(ExportError::Config("Tile size must be positive Godot integers".into()));
    }
    let texture = format!("{}/{}", resource_path.trim_end_matches('/'), metadata.image);
    if !texture.starts_with("res://") || texture.chars().any(|c| c.is_control()) {
        return Err(ExportError::Config("TileSet texture must use a res:// resource path".into()));
    }
    // JSON string escaping is compatible with Godot's quoted resource paths.
    let texture = serde_json::to_string(&texture)?;
    let mut cells = BTreeSet::new();
    for (name, frame) in &metadata.frames {
        if frame.w != w || frame.h != h || frame.x % w != 0 || frame.y % h != 0 {
            return Err(ExportError::Config(format!(
                "Tile '{name}' must match tile_size and align to its grid; use atlas padding = 0"
            )));
        }
        if frame.x.checked_add(w).is_none_or(|x| x > metadata.size[0])
            || frame.y.checked_add(h).is_none_or(|y| y > metadata.size[1])
        {
            return Err(ExportError::Config(format!("Tile '{name}' is outside the atlas")));
        }
        if !cells.insert((frame.x / w, frame.y / h)) {
            return Err(ExportError::Config(format!("Tile '{name}' overlaps another tile")));
        }
    }
    let mut content = format!(
        "[gd_resource type=\"TileSet\" load_steps=3 format=3]\n\n\
         [ext_resource type=\"Texture2D\" path={texture} id=\"1\"]\n\n\
         [sub_resource type=\"TileSetAtlasSource\" id=\"TileSetAtlasSource_0\"]\n\
         texture = ExtResource(\"1\")\n\
         texture_region_size = Vector2i({w}, {h})\n"
    );
    for (x, y) in cells {
        content.push_str(&format!("{x}:{y}/0 = 0\n"));
    }
    content.push_str(&format!(
        "\n[resource]\ntile_size = Vector2i({w}, {h})\nsources/0 = SubResource(\"TileSetAtlasSource_0\")\n"
    ));
    Ok(content)
}

/// Write a TileSet resource referencing the atlas PNG at the given resource prefix.
pub fn export_tileset(
    metadata: &AtlasMetadata,
    output: &Path,
    resource_path: &str,
    options: &TileSetOptions,
) -> Result<()> {
    let content = generate_tileset(metadata, resource_path, options)?;
    std::fs::write(output, content)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata() -> AtlasMetadata {
        serde_json::from_str(include_str!("../../tests/fixtures/godot_tileset/atlas.json")).unwrap()
    }

    #[test]
    fn tileset_resource_matches_fixture() {
        let text =
            generate_tileset(&metadata(), "res://build", &TileSetOptions { tile_size: [32, 32] })
                .unwrap();
        assert_eq!(text, include_str!("../../tests/fixtures/godot_tileset/tileset.tres"));
    }

    #[test]
    fn tileset_rejects_invalid_grid() {
        for tile_size in [[0, 32], [32, 0], [16, 32], [u32::MAX, 32]] {
            assert!(generate_tileset(&metadata(), "res://build", &TileSetOptions { tile_size })
                .is_err());
        }
        let options = TileSetOptions { tile_size: [32, 32] };
        let mut atlas = metadata();
        atlas.frames.get_mut("grass").unwrap().x = 1;
        assert!(generate_tileset(&atlas, "res://build", &options).is_err());
        atlas.frames.get_mut("grass").unwrap().x = 64;
        assert!(generate_tileset(&atlas, "res://build", &options).is_err());
        atlas.frames.get_mut("grass").unwrap().x = 32;
        assert!(generate_tileset(&atlas, "res://build", &options).is_err());
        assert!(generate_tileset(&metadata(), "bad\npath", &options).is_err());
    }
}
