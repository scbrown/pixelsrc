//! The metadata files of a built atlas.
//!
//! Each page of an atlas has its own image and metadata: `items.json`, `items_1.json`
//! and so on. The first file of an atlas with several pages lists all of them, so that
//! files left behind by an earlier, larger build are never taken for a page.

use crate::atlas::AtlasMetadata;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct PageFile {
    #[serde(flatten)]
    metadata: AtlasMetadata,
    /// The metadata files of all pages. Only the first file of several has it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pages: Vec<String>,
}

fn file_name(page: &AtlasMetadata) -> String {
    page.image.replace(".png", ".json")
}

/// Write the metadata file of each page and return their paths.
pub(crate) fn write(out_dir: &Path, pages: &[AtlasMetadata]) -> Result<Vec<PathBuf>, String> {
    let mut list = if pages.len() > 1 { pages.iter().map(file_name).collect() } else { Vec::new() };
    let mut written = Vec::new();
    for page in pages {
        let path = out_dir.join(file_name(page));
        let file = PageFile { metadata: page.clone(), pages: std::mem::take(&mut list) };
        let content = serde_json::to_string_pretty(&file)
            .map_err(|e| format!("Failed to serialize atlas metadata: {}", e))?;
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write atlas JSON {}: {}", path.display(), e))?;
        written.push(path);
    }
    Ok(written)
}

fn read_file(path: &Path) -> Result<PageFile, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read atlas metadata {}: {}", path.display(), e))?;
    serde_json::from_str(&content)
        .map_err(|e| format!("Failed to parse atlas metadata {}: {}", path.display(), e))
}

/// Read all pages of a built atlas, or `None` if it has not been built.
pub(crate) fn read(out_dir: &Path, atlas: &str) -> Result<Option<Vec<AtlasMetadata>>, String> {
    let path = out_dir.join(format!("{}.json", atlas));
    if !path.exists() {
        return Ok(None);
    }
    let first = read_file(&path)?;
    let mut pages = vec![first.metadata];
    for name in first.pages.iter().skip(1) {
        pages.push(read_file(&out_dir.join(name))?.metadata);
    }
    Ok(Some(pages))
}
