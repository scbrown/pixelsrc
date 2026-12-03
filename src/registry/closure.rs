//! Dependency closure and source-preserving extraction for named objects.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::include::parse_include_ref;
use crate::models::{PaletteRef, TtpObject};
use crate::parser::{parse_stream, ObjectSource};

/// An object in dependency/load order. JSON output intentionally exposes only name and kind.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ClosureObject {
    /// Object name.
    pub name: String,
    /// Pixelsrc object kind.
    pub kind: String,
    #[serde(skip)]
    source: ObjectSource,
}

/// Concatenate a dependency closure into a standalone Pixelsrc document.
pub fn closure_text(objects: &[ClosureObject]) -> String {
    objects.iter().map(|o| format!("{}{}\n", o.source.comments, o.source.text)).collect()
}

#[derive(Debug, Clone)]
struct Entry {
    object: TtpObject,
    source: ObjectSource,
    path: PathBuf,
}

/// Named source objects sharing the parser and model types used by rendering registries.
#[derive(Debug, Clone, Default)]
pub struct ObjectRegistry {
    entries: Vec<Entry>,
    files: HashMap<PathBuf, String>,
    virtual_only: bool,
    included: HashMap<(PathBuf, Option<String>), usize>,
}

fn identity(object: &TtpObject) -> Option<(&str, &str)> {
    Some(match object {
        TtpObject::Palette(o) => ("palette", &o.name),
        TtpObject::Sprite(o) => ("sprite", &o.name),
        TtpObject::Variant(o) => ("variant", &o.name),
        TtpObject::Composition(o) => ("composition", &o.name),
        TtpObject::Animation(o) => ("animation", &o.name),
        TtpObject::Particle(o) => ("particle", &o.name),
        TtpObject::Transform(o) => ("transform", &o.name),
        TtpObject::Import(_) | TtpObject::StateRules(_) => return None,
    })
}

fn normalize_virtual(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push("..");
                }
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

impl ObjectRegistry {
    /// Create an empty source registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load a document, retaining its source path for relative palette includes.
    /// Parse warnings are errors: extraction must never silently omit an object.
    pub fn load(&mut self, text: &str, path: &Path) -> Result<(), String> {
        let parsed = parse_stream(text.as_bytes());
        if !parsed.warnings.is_empty() {
            return Err(parsed
                .warnings
                .iter()
                .map(|w| format!("line {}: {}", w.line, w.message))
                .collect::<Vec<_>>()
                .join("; "));
        }
        for (object, source) in parsed.objects.into_iter().zip(parsed.sources) {
            if let Some((kind, name)) = identity(&object) {
                // Match the existing registries' last-definition-wins behavior.
                if let Some(index) =
                    self.entries.iter().position(|e| identity(&e.object) == Some((kind, name)))
                {
                    self.entries[index] = Entry { object, source, path: path.into() };
                } else {
                    self.entries.push(Entry { object, source, path: path.into() });
                }
            }
        }
        Ok(())
    }

    /// Supply browser/JS files for include resolution, disabling filesystem access.
    pub fn supply_files(&mut self, files: impl IntoIterator<Item = (PathBuf, String)>) {
        self.files.extend(files.into_iter().map(|(path, text)| (normalize_virtual(&path), text)));
        self.virtual_only = true;
    }

    /// Return an object's transitive dependencies, once each, before their dependents.
    /// Missing references, ambiguous names and dependency cycles are errors.
    pub fn closure(&self, name: &str) -> Result<Vec<ClosureObject>, String> {
        let mut registry = self.clone();
        let root = registry.find(name, &[])?;
        let mut result = Vec::new();
        registry.visit(root, &mut HashSet::new(), &mut HashSet::new(), &mut result)?;
        Ok(result)
    }

    fn find(&self, name: &str, kinds: &[&str]) -> Result<usize, String> {
        let matches: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let (kind, candidate) = identity(&e.object)?;
                (candidate == name && (kinds.is_empty() || kinds.contains(&kind))).then_some(i)
            })
            .collect();
        match matches.as_slice() {
            [index] => Ok(*index),
            [] => Err(format!("Missing dependency '{}'", name)),
            _ => Err(format!("Ambiguous dependency '{}'", name)),
        }
    }

    fn include(&mut self, reference: &str, path: &Path) -> Result<usize, String> {
        let (include, selected) = parse_include_ref(reference)
            .ok_or_else(|| format!("Invalid include '{}'", reference))?;
        let full = path.parent().unwrap_or(Path::new(".")).join(include);
        let full = if self.virtual_only { normalize_virtual(&full) } else { full };
        let candidates = [full.clone(), full.with_extension("pxl"), full.with_extension("jsonl")];
        let (included, text) = candidates
            .iter()
            .find_map(|p| {
                self.files
                    .get(p)
                    .cloned()
                    .or_else(|| {
                        (!self.virtual_only).then(|| std::fs::read_to_string(p).ok()).flatten()
                    })
                    .map(|text| (p.clone(), text))
            })
            .ok_or_else(|| format!("Missing dependency '{}'", reference))?;
        let key = (included.clone(), selected.map(str::to_owned));
        if let Some(index) = self.included.get(&key) {
            return Ok(*index);
        }
        let parsed = parse_stream(text.as_bytes());
        if !parsed.warnings.is_empty() {
            return Err(format!(
                "Invalid dependency '{}': {}",
                reference, parsed.warnings[0].message
            ));
        }
        let (mut palette, source) = parsed
            .objects
            .into_iter()
            .zip(parsed.sources)
            .find_map(|(o, s)| match o {
                TtpObject::Palette(p) if selected.is_none_or(|n| n == p.name) => Some((p, s)),
                _ => None,
            })
            .ok_or_else(|| format!("Missing dependency '{}'", reference))?;
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.path == included && e.object == TtpObject::Palette(palette.clone()))
        {
            return Ok(i);
        }
        let mut source = source;
        if self.find(&palette.name, &["palette"]).is_ok() {
            let mut suffix = self.entries.len();
            loop {
                let name = format!("__extract_palette_{}", suffix);
                if self.find(&name, &["palette"]).is_err() {
                    palette.name = name;
                    break;
                }
                suffix += 1;
            }
            source.text = serde_json::to_string(&TtpObject::Palette(palette.clone()))
                .map_err(|e| e.to_string())?;
        }
        let index = self.entries.len();
        self.entries.push(Entry { object: TtpObject::Palette(palette), source, path: included });
        self.included.insert(key, index);
        Ok(index)
    }

    fn visit(
        &mut self,
        index: usize,
        active: &mut HashSet<usize>,
        done: &mut HashSet<usize>,
        output: &mut Vec<ClosureObject>,
    ) -> Result<(), String> {
        if done.contains(&index) {
            return Ok(());
        }
        let mut entry = self.entries[index].clone();
        let (_, name) = identity(&entry.object).ok_or("Unnamed object")?;
        if !active.insert(index) {
            return Err(format!("Dependency cycle involving '{}'", name));
        }
        if let TtpObject::Sprite(sprite) = &mut entry.object {
            if let PaletteRef::Named(reference) = &sprite.palette {
                if parse_include_ref(reference).is_some() {
                    let included = self.include(reference, &entry.path)?;
                    self.visit(included, active, done, output)?;
                    let (_, name) =
                        identity(&self.entries[included].object).ok_or("Unnamed palette")?;
                    sprite.palette = PaletteRef::Named(name.into());
                    entry.source.text =
                        serde_json::to_string(&entry.object).map_err(|e| e.to_string())?;
                }
            }
        }
        for (name, kinds) in dependencies(&entry.object) {
            let dependency = self.find(&name, &kinds)?;
            self.visit(dependency, active, done, output)?;
        }
        let (kind, name) = identity(&entry.object).ok_or("Unnamed object")?;
        output.push(ClosureObject { name: name.into(), kind: kind.into(), source: entry.source });
        active.remove(&index);
        done.insert(index);
        Ok(())
    }
}

fn dependencies(object: &TtpObject) -> Vec<(String, Vec<&'static str>)> {
    let mut refs = Vec::new();
    let renderables = vec!["sprite", "variant", "composition"];
    match object {
        TtpObject::Sprite(o) => {
            for name in [&o.source, &o.extends].into_iter().flatten() {
                refs.push((name.clone(), vec!["sprite", "variant"]));
            }
            if let PaletteRef::Named(name) = &o.palette {
                if !name.is_empty() {
                    if let Some(builtin) = name.strip_prefix('@') {
                        // Built-ins are supplied by every Pixelsrc runtime, but still validate them.
                        if crate::palettes::get_builtin(builtin).is_none() {
                            refs.push((name.clone(), vec!["palette"]));
                        }
                    } else {
                        refs.push((name.clone(), vec!["palette"]));
                    }
                }
            }
        }
        TtpObject::Variant(o) => refs.push((o.base.clone(), vec!["sprite", "variant"])),
        TtpObject::Composition(o) => {
            if let Some(base) = &o.base {
                refs.push((base.clone(), renderables.clone()));
            }
            // HashMap order is randomized; sort map keys for reproducible output.
            let mut map: Vec<_> = o.sprites.iter().collect();
            map.sort_by_key(|(key, _)| *key);
            for (_, name) in map {
                if let Some(name) = name {
                    refs.push((name.clone(), renderables.clone()));
                }
            }
            for layer in &o.layers {
                if let Some(name) = &layer.sprite {
                    refs.push((name.clone(), renderables.clone()));
                }
            }
        }
        TtpObject::Animation(o) => {
            if let Some(name) = &o.source {
                refs.push((name.clone(), vec!["animation"]));
            }
            for name in &o.frames {
                refs.push((name.clone(), renderables.clone()));
            }
            if let Some(attachments) = &o.attachments {
                for attachment in attachments {
                    for name in &attachment.chain {
                        refs.push((name.clone(), renderables.clone()));
                    }
                }
            }
            if let Some(keyframes) = &o.keyframes {
                let mut frames: Vec<_> = keyframes.iter().collect();
                frames.sort_by_key(|(key, _)| *key);
                for (_, frame) in frames {
                    if let Some(name) = &frame.sprite {
                        refs.push((name.clone(), renderables.clone()));
                    }
                }
            }
        }
        TtpObject::Particle(o) => refs.push((o.sprite.clone(), vec!["sprite", "variant"])),
        _ => {}
    }
    refs
}
