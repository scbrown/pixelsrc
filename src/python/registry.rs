//! Stateful registry for the Python API.
//!
//! Provides `PyRegistry`, a `#[pyclass]` wrapping owned `PaletteRegistry` and
//! `SpriteRegistry`. Supports incremental loading and rendering of sprites, compositions and animations.

use std::io::Cursor;

use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict};

use crate::models::TtpObject;
use crate::parser::parse_stream;
use crate::registry::{closure_text, ObjectRegistry, PaletteRegistry, SpriteRegistry};

use super::types::RenderResult;

/// A stateful registry that accumulates renderable objects from PXL content.
///
/// Unlike the stateless `render_to_png` / `render_to_rgba` functions, `Registry`
/// lets you load multiple PXL strings or files and then render any sprite by name.
///
/// Example (Python):
/// ```python
/// from pixelsrc import Registry
///
/// reg = Registry()
/// reg.load_file("assets/palettes.pxl")
/// reg.load_file("assets/sprites.pxl")
///
/// print(reg.sprites())   # ['hero', 'enemy', ...]
/// print(reg.palettes())  # ['warm', 'cool', ...]
///
/// result = reg.render("hero")
/// png = reg.render_to_png("hero")
/// all_pngs = reg.render_all()
/// ```
#[pyclass(name = "Registry")]
pub struct PyRegistry {
    palette_registry: PaletteRegistry,
    sprite_registry: SpriteRegistry,
    objects: ObjectRegistry,
    closure_errors: Vec<String>,
    render_objects: Vec<TtpObject>,
}

#[pymethods]
impl PyRegistry {
    /// Create a new empty registry.
    #[new]
    fn new() -> Self {
        Self {
            palette_registry: PaletteRegistry::new(),
            sprite_registry: SpriteRegistry::new(),
            objects: ObjectRegistry::new(),
            closure_errors: Vec::new(),
            render_objects: Vec::new(),
        }
    }

    /// Load PXL/JSONL content from a string into the registry.
    ///
    /// Palettes and sprites are accumulated — calling `load` multiple times
    /// adds to the existing registry contents.
    fn load(&mut self, pxl: &str) {
        if let Err(error) = self.objects.load(pxl, std::path::Path::new("memory.pxl")) {
            self.closure_errors.push(error);
        }
        self.load_renderables(pxl);
    }

    /// Load PXL/JSONL content from a file path into the registry.
    ///
    /// Raises `OSError` if the file cannot be read.
    fn load_file(&mut self, path: &str) -> PyResult<()> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| pyo3::exceptions::PyOSError::new_err(format!("{}", e)))?;
        self.objects
            .load(&content, std::path::Path::new(path))
            .map_err(pyo3::exceptions::PyValueError::new_err)?;
        self.load_renderables(&content);
        Ok(())
    }

    /// Extract a named object and all dependencies as standalone PXL text.
    /// Raises ValueError for malformed input, missing dependencies or cycles.
    fn closure(&self, name: &str) -> PyResult<String> {
        if !self.closure_errors.is_empty() {
            return Err(pyo3::exceptions::PyValueError::new_err(self.closure_errors.join("; ")));
        }
        self.objects
            .closure(name)
            .map(|objects| closure_text(&objects))
            .map_err(pyo3::exceptions::PyValueError::new_err)
    }

    /// Return a sorted list of sprite names in the registry.
    fn sprites(&self) -> Vec<String> {
        let mut names: Vec<String> = self.sprite_registry.names().cloned().collect();
        names.sort();
        names
    }

    /// Return a sorted list of palette names in the registry.
    fn palettes(&self) -> Vec<String> {
        let mut names: Vec<String> = self.palette_registry.names().cloned().collect();
        names.sort();
        names
    }

    /// Render a sprite, variant or composition by name with optional scaling.
    ///
    /// The sprite is resolved against the current palette and sprite registries,
    /// handling named palettes, variants, and source references.
    ///
    /// Raises `ValueError` if no sprite, variant or composition matches.
    #[pyo3(signature = (name, scale=1, *, palette=None))]
    fn render(
        &self,
        name: &str,
        scale: u8,
        palette: Option<std::collections::BTreeMap<String, String>>,
    ) -> PyResult<RenderResult> {
        super::render::check_scale(scale)?;
        let mut objects = self.render_objects.clone();
        let options = crate::render_options::RenderOptions { palette: palette.unwrap_or_default() };
        options.apply(&mut objects).map_err(pyo3::exceptions::PyValueError::new_err)?;
        let scene = crate::scene::prepare_scene(objects, Vec::new());
        let mut warnings = scene.warnings.clone();
        let image = crate::scene::render_named(&scene, name, &mut warnings)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err(warnings.join("; ")))?;
        Ok(super::render::result(crate::output::scale_image(image, scale), warnings))
    }

    /// Load files in order, accumulating their definitions.
    fn load_files(&mut self, paths: Vec<String>) -> PyResult<()> {
        for path in paths {
            self.load_file(&path)?;
        }
        Ok(())
    }

    /// Return sorted composition names.
    fn compositions(&self) -> Vec<String> {
        self.names_of_kind(false)
    }

    /// Return sorted animation names.
    fn animations(&self) -> Vec<String> {
        self.names_of_kind(true)
    }

    /// Render a frame-array animation and its millisecond delays.
    #[pyo3(signature = (name, scale=1))]
    fn render_frames(&self, name: &str, scale: u8) -> PyResult<Vec<(RenderResult, u32)>> {
        super::render::check_scale(scale)?;
        let (frames, durations, _) =
            crate::animated_output::render_objects_frames(self.render_objects.clone(), name, scale)
                .map_err(pyo3::exceptions::PyValueError::new_err)?;
        Ok(frames
            .into_iter()
            .zip(durations)
            .map(|(image, ms)| (super::render::result(image, Vec::new()), ms))
            .collect())
    }

    /// Encode an animation using the CLI GIF encoder.
    #[pyo3(signature = (name, scale=1))]
    fn render_gif<'py>(
        &self,
        py: Python<'py>,
        name: &str,
        scale: u8,
    ) -> PyResult<Bound<'py, PyBytes>> {
        super::render::check_scale(scale)?;
        let (frames, durations, loops) =
            crate::animated_output::render_objects_frames(self.render_objects.clone(), name, scale)
                .map_err(pyo3::exceptions::PyValueError::new_err)?;
        let explicit = self
            .render_objects
            .iter()
            .rev()
            .find_map(|obj| match obj {
                TtpObject::Animation(a) if a.name == name => Some(a.frame_durations.is_some()),
                _ => None,
            })
            .unwrap_or(false);
        let bytes = crate::gif::render_gif_bytes(&frames, &durations, loops, explicit)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Render a sprite by name and return PNG image bytes.
    ///
    /// Raises `ValueError` if no sprite, variant or composition matches.
    fn render_to_png<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyBytes>> {
        let rendered = self.render(name, 1, None)?;
        let image = image::RgbaImage::from_raw(rendered.width, rendered.height, rendered.pixels)
            .ok_or_else(|| pyo3::exceptions::PyRuntimeError::new_err("Invalid RGBA dimensions"))?;

        let mut png_data = Vec::new();
        {
            use image::ImageEncoder;
            let encoder = image::codecs::png::PngEncoder::new(&mut png_data);
            encoder
                .write_image(image.as_raw(), image.width(), image.height(), image::ColorType::Rgba8)
                .map_err(|e| {
                    pyo3::exceptions::PyRuntimeError::new_err(format!("PNG encoding failed: {}", e))
                })?;
        }

        Ok(PyBytes::new(py, &png_data))
    }

    /// Render all sprites and return a dict mapping sprite name to PNG bytes.
    fn render_all<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let dict = PyDict::new(py);
        let names: Vec<String> = self.sprite_registry.names().cloned().collect();

        for name in &names {
            let resolved = self
                .sprite_registry
                .resolve(name, &self.palette_registry, false)
                .map_err(|e| pyo3::exceptions::PyValueError::new_err(format!("{}", e)))?;

            let (image, _) = crate::renderer::render_resolved(&resolved);

            let mut png_data = Vec::new();
            {
                use image::ImageEncoder;
                let encoder = image::codecs::png::PngEncoder::new(&mut png_data);
                encoder
                    .write_image(
                        image.as_raw(),
                        image.width(),
                        image.height(),
                        image::ColorType::Rgba8,
                    )
                    .map_err(|e| {
                        pyo3::exceptions::PyRuntimeError::new_err(format!(
                            "PNG encoding failed for '{}': {}",
                            name, e
                        ))
                    })?;
            }

            dict.set_item(name, PyBytes::new(py, &png_data))?;
        }

        Ok(dict)
    }
}

impl PyRegistry {
    fn names_of_kind(&self, animation: bool) -> Vec<String> {
        let mut names: Vec<_> = self
            .render_objects
            .iter()
            .filter_map(|obj| match obj {
                TtpObject::Animation(a) if animation => Some(a.name.clone()),
                TtpObject::Composition(c) if !animation => Some(c.name.clone()),
                _ => None,
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn load_renderables(&mut self, pxl: &str) {
        let parse_result = parse_stream(Cursor::new(pxl));
        self.render_objects.extend(parse_result.objects.clone());
        for obj in parse_result.objects {
            match obj {
                TtpObject::Palette(p) => {
                    self.palette_registry.register(p);
                }
                TtpObject::Sprite(s) => {
                    self.sprite_registry.register_sprite(s);
                }
                TtpObject::Variant(v) => {
                    self.sprite_registry.register_variant(v);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_DOT: &str = r##"{"type": "sprite", "name": "dot", "size": [1, 1], "palette": {"_": "#00000000", "x": "#FF0000"}, "regions": {"x": {"points": [[0, 0]], "z": 0}}}"##;

    const PALETTE_AND_SPRITE: &str = r##"{"type": "palette", "name": "mono", "colors": {"_": "#00000000", "on": "#FFFFFF", "off": "#000000"}}
{"type": "sprite", "name": "checker", "size": [4, 4], "palette": "mono", "regions": {"on": {"points": [[0, 0], [2, 0], [1, 1], [3, 1], [0, 2], [2, 2], [1, 3], [3, 3]], "z": 0}, "off": {"points": [[1, 0], [3, 0], [0, 1], [2, 1], [1, 2], [3, 2], [0, 3], [2, 3]], "z": 0}}}"##;

    #[test]
    fn test_new_registry_empty() {
        let reg = PyRegistry::new();
        assert!(reg.sprites().is_empty());
        assert!(reg.palettes().is_empty());
    }

    #[test]
    fn test_load_sprite() {
        let mut reg = PyRegistry::new();
        reg.load(MINIMAL_DOT);
        assert_eq!(reg.sprites(), vec!["dot"]);
        assert!(reg.palettes().is_empty());
    }

    #[test]
    fn test_load_palette_and_sprite() {
        let mut reg = PyRegistry::new();
        reg.load(PALETTE_AND_SPRITE);
        assert_eq!(reg.sprites(), vec!["checker"]);
        assert_eq!(reg.palettes(), vec!["mono"]);
    }

    #[test]
    fn test_incremental_load() {
        let mut reg = PyRegistry::new();
        reg.load(r##"{"type": "palette", "name": "pal", "colors": {"x": "#FF0000"}}"##);
        assert_eq!(reg.palettes(), vec!["pal"]);
        assert!(reg.sprites().is_empty());

        reg.load(MINIMAL_DOT);
        assert_eq!(reg.sprites(), vec!["dot"]);
        assert_eq!(reg.palettes(), vec!["pal"]);
    }

    #[test]
    fn test_load_file_not_found() {
        let mut reg = PyRegistry::new();
        let result = reg.load_file("/nonexistent/path.pxl");
        // Can't test PyResult without Python, but verify it doesn't panic
        assert!(result.is_err());
    }

    #[test]
    fn test_sprites_sorted() {
        let mut reg = PyRegistry::new();
        reg.load(r##"{"type": "sprite", "name": "zeta", "size": [1, 1], "palette": {"x": "#FF0000"}, "regions": {"x": {"points": [[0, 0]], "z": 0}}}
{"type": "sprite", "name": "alpha", "size": [1, 1], "palette": {"x": "#00FF00"}, "regions": {"x": {"points": [[0, 0]], "z": 0}}}"##);
        assert_eq!(reg.sprites(), vec!["alpha", "zeta"]);
    }

    #[test]
    fn test_palettes_sorted() {
        let mut reg = PyRegistry::new();
        reg.load(
            r##"{"type": "palette", "name": "warm", "colors": {"x": "#FF0000"}}
{"type": "palette", "name": "cool", "colors": {"x": "#0000FF"}}"##,
        );
        assert_eq!(reg.palettes(), vec!["cool", "warm"]);
    }
}
