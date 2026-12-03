//! Stateless rendering functions for the Python API.
//!
//! Mirrors the WASM API in `src/wasm.rs`, providing `render_to_png` and
//! `render_to_rgba` as top-level Python-callable functions.

use std::io::Cursor;

use pyo3::prelude::*;
use pyo3::types::PyBytes;

use crate::models::TtpObject;
use crate::parser::parse_stream;
use crate::registry::PaletteRegistry;
use crate::renderer::render_sprite;

use super::types::RenderResult;

pub(super) fn check_scale(scale: u8) -> PyResult<()> {
    if scale == 0 {
        return Err(pyo3::exceptions::PyValueError::new_err("scale must be 1..=255"));
    }
    Ok(())
}

pub(super) fn result(image: image::RgbaImage, warnings: Vec<String>) -> RenderResult {
    RenderResult {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
        warnings,
    }
}

/// Parse PXL/JSONL text and build a palette registry + sprite list.
fn parse_and_prepare(pxl: &str) -> (PaletteRegistry, Vec<crate::models::Sprite>, Vec<String>) {
    let parse_result = parse_stream(Cursor::new(pxl));
    let mut registry = PaletteRegistry::new();
    let mut sprites = Vec::new();
    let warnings: Vec<String> =
        parse_result.warnings.iter().map(|w| format!("line {}: {}", w.line, w.message)).collect();

    for obj in parse_result.objects {
        match obj {
            TtpObject::Palette(p) => {
                registry.register(p);
            }
            TtpObject::Sprite(s) => {
                sprites.push(s);
            }
            _ => {}
        }
    }

    (registry, sprites, warnings)
}

/// Render the first sprite in a PXL string to PNG bytes.
///
/// Returns the PNG image data, or empty bytes if no sprites are found.
#[pyfunction]
#[pyo3(signature = (pxl, scale=1))]
pub fn render_to_png<'py>(py: Python<'py>, pxl: &str, scale: u8) -> PyResult<Bound<'py, PyBytes>> {
    check_scale(scale)?;
    let (registry, sprites, _warnings) = parse_and_prepare(pxl);

    if sprites.is_empty() {
        return Ok(PyBytes::new(py, &[]));
    }

    let sprite = &sprites[0];
    let resolved = registry.resolve_lenient(sprite);
    let (image, _render_warnings) = render_sprite(sprite, &resolved.palette.colors);
    let image = crate::output::scale_image(image, scale);

    let mut png_data = Vec::new();
    {
        use image::ImageEncoder;
        let encoder = image::codecs::png::PngEncoder::new(&mut png_data);
        encoder
            .write_image(image.as_raw(), image.width(), image.height(), image::ColorType::Rgba8)
            .ok();
    }

    Ok(PyBytes::new(py, &png_data))
}

/// Render the first sprite in a PXL string to RGBA pixel data.
///
/// Returns a `RenderResult` with width, height, raw RGBA pixels, and warnings.
#[pyfunction]
#[pyo3(signature = (pxl, scale=1))]
pub fn render_to_rgba(pxl: &str, scale: u8) -> PyResult<RenderResult> {
    check_scale(scale)?;
    let (registry, sprites, mut warnings) = parse_and_prepare(pxl);

    if sprites.is_empty() {
        warnings.push("No sprites found in input".to_string());
        return Ok(RenderResult { width: 0, height: 0, pixels: Vec::new(), warnings });
    }

    let sprite = &sprites[0];
    let resolved = registry.resolve_lenient(sprite);

    if let Some(w) = &resolved.warning {
        warnings.push(w.message.clone());
    }

    let (image, render_warnings) = render_sprite(sprite, &resolved.palette.colors);

    for w in render_warnings {
        warnings.push(w.message);
    }

    Ok(result(crate::output::scale_image(image, scale), warnings))
}

/// Render a sprite, variant or composition by name with optional palette replacements.
#[pyfunction]
#[pyo3(signature = (pxl, name, *, palette=None))]
pub fn render(
    pxl: &str,
    name: &str,
    palette: Option<std::collections::BTreeMap<String, String>>,
) -> PyResult<RenderResult> {
    let mut parsed = parse_stream(Cursor::new(pxl));
    let options = crate::render_options::RenderOptions { palette: palette.unwrap_or_default() };
    options.apply(&mut parsed.objects).map_err(pyo3::exceptions::PyValueError::new_err)?;
    let warnings = parsed.warnings.iter().map(|w| w.message.clone()).collect();
    let scene = crate::scene::prepare_scene(parsed.objects, warnings);
    let mut warnings = scene.warnings.clone();
    let image = crate::scene::render_named(&scene, name, &mut warnings)
        .ok_or_else(|| pyo3::exceptions::PyValueError::new_err(warnings.join("; ")))?;
    Ok(RenderResult {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_DOT: &str = r##"{"type": "sprite", "name": "dot", "size": [1, 1], "palette": {"_": "#00000000", "x": "#FF0000"}, "regions": {"x": {"points": [[0, 0]], "z": 0}}}"##;

    #[test]
    fn test_parse_and_prepare_basic() {
        let (registry, sprites, warnings) = parse_and_prepare(MINIMAL_DOT);
        assert_eq!(sprites.len(), 1);
        assert_eq!(sprites[0].name, "dot");
        assert!(warnings.is_empty());
        // Registry should have no named palettes (inline palette)
        assert_eq!(registry.names().count(), 0);
    }

    #[test]
    fn test_parse_and_prepare_empty() {
        let (_, sprites, _) = parse_and_prepare("");
        assert!(sprites.is_empty());
    }

    #[test]
    fn test_parse_and_prepare_with_palette() {
        let input = r##"{"type": "palette", "name": "reds", "colors": {"_": "#00000000", "r": "#FF0000"}}
{"type": "sprite", "name": "dot", "size": [1, 1], "palette": "reds", "regions": {"r": {"points": [[0, 0]], "z": 0}}}"##;
        let (registry, sprites, warnings) = parse_and_prepare(input);
        assert_eq!(sprites.len(), 1);
        assert!(warnings.is_empty());
        assert_eq!(registry.names().count(), 1);
    }
}

/// Render a named frame-array animation as lossless APNG bytes.
#[pyfunction]
pub fn render_to_apng<'py>(
    py: Python<'py>,
    source: &str,
    animation: &str,
) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = crate::animated_output::render_source(
        source,
        animation,
        crate::animated_output::AnimationFormat::Apng,
        1,
    )
    .map_err(pyo3::exceptions::PyValueError::new_err)?;
    Ok(PyBytes::new(py, &bytes))
}

/// Render a named frame-array animation as lossless animated WebP bytes.
#[pyfunction]
pub fn render_to_webp<'py>(
    py: Python<'py>,
    source: &str,
    animation: &str,
) -> PyResult<Bound<'py, PyBytes>> {
    let bytes = crate::animated_output::render_source(
        source,
        animation,
        crate::animated_output::AnimationFormat::Webp,
        1,
    )
    .map_err(pyo3::exceptions::PyValueError::new_err)?;
    Ok(PyBytes::new(py, &bytes))
}
