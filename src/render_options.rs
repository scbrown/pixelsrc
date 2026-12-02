//! Reusable options applied before resolving sprites, variants and compositions.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::models::{PaletteRef, TtpObject};
use crate::registry::{PaletteRegistry, SpriteRegistry};

/// Options shared by command-line and embedded renderers.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RenderOptions {
    /// Simultaneous named palette replacements, from original name to replacement name.
    #[serde(default)]
    pub palette: BTreeMap<String, String>,
}

impl RenderOptions {
    /// Parse repeatable `FROM=TO` command-line arguments.
    pub fn from_palette_args(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            let (from, to) = arg
                .split_once('=')
                .filter(|(a, b)| !a.is_empty() && !b.is_empty())
                .ok_or_else(|| format!("Invalid palette swap '{arg}': expected FROM=TO"))?;
            options.palette.insert(from.to_string(), to.to_string());
        }
        Ok(options)
    }

    /// Apply options to an existing registry pair, preserving the caller's registries.
    pub fn palettes_for(
        &self,
        palettes: &PaletteRegistry,
        sprites: &SpriteRegistry,
    ) -> Result<PaletteRegistry, String> {
        let mut objects: Vec<_> = palettes
            .names()
            .filter_map(|name| palettes.get(name).cloned())
            .map(TtpObject::Palette)
            .collect();
        objects.extend(sprites.sprites().map(|(_, sprite)| TtpObject::Sprite(sprite.clone())));
        objects.extend(sprites.variants().map(|(_, variant)| TtpObject::Variant(variant.clone())));
        self.apply(&mut objects)?;
        let mut result = PaletteRegistry::new();
        for object in objects {
            if let TtpObject::Palette(p) = object {
                result.register(p);
            }
        }
        Ok(result)
    }

    /// Apply swaps atomically and reject unknown names or missing used tokens.
    /// Unused tokens in the original palette need not exist in the replacement.
    pub fn apply(&self, objects: &mut [TtpObject]) -> Result<(), String> {
        if self.palette.is_empty() {
            return Ok(());
        }
        let mut palettes = PaletteRegistry::new();
        for object in objects.iter() {
            if let TtpObject::Palette(p) = object {
                palettes.register(p.clone());
            }
        }
        for (from, to) in &self.palette {
            for name in [from, to] {
                if !palettes.contains(name) {
                    return Err(format!("Unknown palette '{name}'"));
                }
            }
        }
        let mut swapped = palettes.clone();
        for (from, to) in &self.palette {
            let mut replacement =
                palettes.get(to).ok_or_else(|| format!("Unknown palette '{to}'"))?.clone();
            replacement.name = from.clone();
            swapped.register(replacement);
        }
        let mut registry = SpriteRegistry::new();
        let mut parents = BTreeMap::new();
        let mut roots = BTreeSet::new();
        for object in objects.iter() {
            match object {
                TtpObject::Sprite(s) => {
                    registry.register_sprite(s.clone());
                    if let PaletteRef::Named(name) = &s.palette {
                        if self.palette.contains_key(name) {
                            roots.insert(s.name.clone());
                        }
                    }
                    if let Some(parent) = s.source.as_ref().or(s.extends.as_ref()) {
                        parents.insert(s.name.clone(), parent.clone());
                    }
                }
                TtpObject::Variant(v) => {
                    registry.register_variant(v.clone());
                    parents.insert(v.name.clone(), v.base.clone());
                }
                _ => {}
            }
        }
        let names: BTreeSet<_> = roots.iter().chain(parents.keys()).cloned().collect();
        let mut errors = Vec::new();
        for name in names {
            let mut cursor = &name;
            let mut visited = HashSet::new();
            while !roots.contains(cursor) && visited.insert(cursor) {
                match parents.get(cursor) {
                    Some(parent) => cursor = parent,
                    None => break,
                }
            }
            if !roots.contains(cursor) {
                continue;
            }
            let resolved = registry.resolve(&name, &swapped, false).map_err(|e| e.to_string())?;
            let missing: BTreeSet<_> = resolved
                .regions
                .iter()
                .flat_map(|r| r.keys())
                .filter(|token| {
                    token.as_str() != "_"
                        && token.as_str() != "{_}"
                        && !resolved.palette.contains_key(*token)
                })
                .cloned()
                .collect();
            if !missing.is_empty() {
                errors.push(format!(
                    "Palette swap for '{name}' is missing tokens: {}",
                    missing.into_iter().collect::<Vec<_>>().join(", ")
                ));
            }
        }
        if !errors.is_empty() {
            return Err(errors.join("\n"));
        }
        for object in objects {
            if let TtpObject::Palette(p) = object {
                if self.palette.contains_key(&p.name) {
                    *p = swapped
                        .get(&p.name)
                        .ok_or_else(|| format!("Unknown palette '{}'", p.name))?
                        .clone();
                }
            }
        }
        Ok(())
    }
}
