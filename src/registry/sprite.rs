//! Sprite and variant registry.

use std::collections::HashMap;
use thiserror::Error;

use crate::models::{RegionDef, Sprite, Variant};

use super::palette::PaletteRegistry;
use super::traits::Registry;

/// Error when resolving a sprite or variant.
#[derive(Debug, Clone, PartialEq, Error)]
#[non_exhaustive]
pub enum SpriteError {
    /// Referenced sprite/variant was not found
    #[error("Sprite or variant '{0}' not found")]
    NotFound(String),
    /// Variant references a base sprite that doesn't exist
    #[error("Variant '{variant}' references unknown base sprite '{base}'")]
    BaseNotFound { variant: String, base: String },
    /// Sprite references a source sprite that doesn't exist
    #[error("Sprite '{sprite}' references unknown source sprite '{source_name}'")]
    SourceNotFound { sprite: String, source_name: String },
    /// Sprite extends a base sprite that doesn't exist
    #[error("Sprite '{sprite}' extends unknown base sprite '{base}'")]
    ExtendsNotFound { sprite: String, base: String },
    /// Circular reference detected during source resolution
    #[error("Circular reference detected for sprite '{sprite}': {}", chain.join(" -> "))]
    CircularReference { sprite: String, chain: Vec<String> },
    /// Error applying transform
    #[error("Transform error for sprite '{sprite}': {message}")]
    TransformError { sprite: String, message: String },
}

/// Warning when resolving a sprite or variant in lenient mode.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteWarning {
    pub message: String,
}

impl SpriteWarning {
    pub fn not_found(name: &str) -> Self {
        Self { message: format!("Sprite or variant '{}' not found", name) }
    }

    pub fn base_not_found(variant: &str, base: &str) -> Self {
        Self { message: format!("Variant '{}' references unknown base sprite '{}'", variant, base) }
    }

    pub fn source_not_found(sprite: &str, source: &str) -> Self {
        Self {
            message: format!("Sprite '{}' references unknown source sprite '{}'", sprite, source),
        }
    }

    pub fn extends_not_found(sprite: &str, base: &str) -> Self {
        Self { message: format!("Sprite '{}' extends unknown base sprite '{}'", sprite, base) }
    }

    pub fn remove_missing(sprite: &str, region: &str) -> Self {
        Self {
            message: format!(
                "Sprite '{}' removes region '{}' that the base sprite does not define",
                sprite, region
            ),
        }
    }

    pub fn transform_error(sprite: &str, message: &str) -> Self {
        Self { message: format!("Transform error for sprite '{}': {}", sprite, message) }
    }
}

/// A resolved sprite ready for rendering.
///
/// This can be either a direct sprite or a variant expanded to sprite form.
#[derive(Debug, Clone)]
pub struct ResolvedSprite {
    /// The effective name (sprite name or variant name)
    pub name: String,
    /// The size from the base sprite (if any)
    pub size: Option<[u32; 2]>,
    /// The merged palette for rendering (base palette + variant overrides)
    pub palette: HashMap<String, String>,
    /// Any warnings generated during resolution
    pub warnings: Vec<SpriteWarning>,
    /// Nine-slice region definition (from base sprite)
    pub nine_slice: Option<crate::models::NineSlice>,
    /// Structured regions for rendering
    pub regions: Option<indexmap::IndexMap<String, RegionDef>>,
}

/// Resolve remaps simultaneously so swaps do not depend on map iteration order.
fn remap_tokens(
    palette: &mut HashMap<String, String>,
    tokens: &HashMap<String, String>,
    strict: bool,
    warnings: &mut Vec<SpriteWarning>,
) -> Result<(), SpriteError> {
    let original = palette.clone();
    let mut mappings: Vec<_> = tokens.iter().collect();
    mappings.sort();
    for (source, target) in mappings {
        if let Some(color) = original.get(target) {
            palette.insert(source.clone(), color.clone());
        } else {
            let message =
                format!("Token remap '{}' references unknown palette token '{}'", source, target);
            if strict {
                return Err(SpriteError::NotFound(message));
            }
            warnings.push(SpriteWarning { message });
        }
    }
    Ok(())
}

/// Registry for sprites and variants.
///
/// Handles resolution of sprite names to renderable sprites, including
/// expanding variants to their effective sprite representation.
#[derive(Debug, Clone, Default)]
pub struct SpriteRegistry {
    sprites: HashMap<String, Sprite>,
    variants: HashMap<String, Variant>,
}

impl SpriteRegistry {
    /// Create a new empty sprite registry.
    pub fn new() -> Self {
        Self { sprites: HashMap::new(), variants: HashMap::new() }
    }

    /// Register a sprite.
    pub fn register_sprite(&mut self, sprite: Sprite) {
        self.sprites.insert(sprite.name.clone(), sprite);
    }

    /// Register a variant.
    pub fn register_variant(&mut self, variant: Variant) {
        self.variants.insert(variant.name.clone(), variant);
    }

    /// Register a sprite in place of any sprite or variant with its name.
    pub(crate) fn define_sprite(&mut self, sprite: Sprite) {
        self.variants.remove(&sprite.name);
        self.register_sprite(sprite);
    }

    /// Register a variant in place of any sprite or variant with its name.
    pub(crate) fn define_variant(&mut self, variant: Variant) {
        self.sprites.remove(&variant.name);
        self.register_variant(variant);
    }

    /// Get a sprite by name (does not resolve variants).
    pub fn get_sprite(&self, name: &str) -> Option<&Sprite> {
        self.sprites.get(name)
    }

    /// Get a variant by name.
    pub fn get_variant(&self, name: &str) -> Option<&Variant> {
        self.variants.get(name)
    }

    /// Check if a name refers to a sprite or variant.
    pub fn contains(&self, name: &str) -> bool {
        self.sprites.contains_key(name) || self.variants.contains_key(name)
    }

    /// Resolve a name to a sprite-like structure, expanding variants.
    ///
    /// In strict mode, returns an error if the name or base is not found.
    /// In lenient mode, returns a fallback result with warnings.
    ///
    /// The returned ResolvedSprite contains the effective grid and merged palette.
    pub fn resolve(
        &self,
        name: &str,
        palette_registry: &PaletteRegistry,
        strict: bool,
    ) -> Result<ResolvedSprite, SpriteError> {
        // First, check if it's a direct sprite
        if let Some(sprite) = self.sprites.get(name) {
            return self.resolve_sprite(sprite, palette_registry, strict);
        }

        // Check if it's a variant
        if let Some(variant) = self.variants.get(name) {
            return self.resolve_variant(variant, palette_registry, strict, &mut Vec::new());
        }

        // Not found
        if strict {
            Err(SpriteError::NotFound(name.to_string()))
        } else {
            Ok(ResolvedSprite {
                name: name.to_string(),
                size: None,
                palette: HashMap::new(),
                warnings: vec![SpriteWarning::not_found(name)],
                nine_slice: None,
                regions: None,
            })
        }
    }

    /// Resolve a direct sprite to a ResolvedSprite.
    fn resolve_sprite(
        &self,
        sprite: &Sprite,
        palette_registry: &PaletteRegistry,
        strict: bool,
    ) -> Result<ResolvedSprite, SpriteError> {
        // Use the internal resolver with cycle detection
        self.resolve_sprite_internal(sprite, palette_registry, strict, &mut Vec::new())
    }

    /// Resolve either kind of source while retaining the current cycle chain.
    fn resolve_reference_internal(
        &self,
        name: &str,
        palette_registry: &PaletteRegistry,
        strict: bool,
        visited: &mut Vec<String>,
    ) -> Result<ResolvedSprite, SpriteError> {
        if let Some(sprite) = self.sprites.get(name) {
            self.resolve_sprite_internal(sprite, palette_registry, strict, visited)
        } else if let Some(variant) = self.variants.get(name) {
            self.resolve_variant(variant, palette_registry, strict, visited)
        } else {
            Err(SpriteError::NotFound(name.to_string()))
        }
    }

    /// Internal sprite resolution with cycle detection.
    ///
    /// The `visited` parameter tracks sprites in the current resolution chain
    /// to detect circular references.
    fn resolve_sprite_internal(
        &self,
        sprite: &Sprite,
        palette_registry: &PaletteRegistry,
        strict: bool,
        visited: &mut Vec<String>,
    ) -> Result<ResolvedSprite, SpriteError> {
        let mut warnings = Vec::new();

        // Check for circular reference
        if visited.contains(&sprite.name) {
            visited.push(sprite.name.clone());
            if strict {
                return Err(SpriteError::CircularReference {
                    sprite: sprite.name.clone(),
                    chain: visited.clone(),
                });
            } else {
                return Ok(ResolvedSprite {
                    name: sprite.name.clone(),
                    size: None,
                    palette: HashMap::new(),
                    warnings: vec![SpriteWarning {
                        message: format!("Circular reference detected: {}", visited.join(" -> ")),
                    }],
                    nine_slice: None,
                    regions: None,
                });
            }
        }

        // Mark as visited
        visited.push(sprite.name.clone());

        // Resolve inherited regions, size, and palette.
        //
        // `extends` merges at the region level (inherit base map, patch by key,
        // delete via `remove`) and inherits the base palette; `source` copies
        // the base regions wholesale (region patching is not available there).
        // The two are mutually exclusive — `extends` wins if both are set.
        let mut inherited_palette: Option<HashMap<String, String>> = None;
        let (base_regions, base_size) = if let Some(base_name) = &sprite.extends {
            match self.sprites.get(base_name) {
                Some(base_sprite) => {
                    let base_resolved = self.resolve_sprite_internal(
                        base_sprite,
                        palette_registry,
                        strict,
                        visited,
                    )?;
                    warnings.extend(base_resolved.warnings);

                    // Start from the base's regions, then apply this sprite's patches.
                    let mut merged = base_resolved.regions.clone().unwrap_or_default();
                    if let Some(remove_keys) = &sprite.remove {
                        for key in remove_keys {
                            if merged.shift_remove(key).is_none() {
                                warnings.push(SpriteWarning::remove_missing(&sprite.name, key));
                            }
                        }
                    }
                    if let Some(own) = &sprite.regions {
                        for (key, def) in own {
                            // Overriding a key replaces the whole RegionDef, so
                            // its own z/role determines z-order; a brand-new key
                            // is simply added at its declared z.
                            merged.insert(key.clone(), def.clone());
                        }
                    }
                    inherited_palette = Some(base_resolved.palette);
                    (Some(merged), base_resolved.size)
                }
                None => {
                    if strict {
                        return Err(SpriteError::ExtendsNotFound {
                            sprite: sprite.name.clone(),
                            base: base_name.clone(),
                        });
                    } else {
                        warnings.push(SpriteWarning::extends_not_found(&sprite.name, base_name));
                        (sprite.regions.clone(), None)
                    }
                }
            }
        } else if let Some(source_name) = &sprite.source {
            if self.contains(source_name) {
                let source_resolved = self.resolve_reference_internal(
                    source_name,
                    palette_registry,
                    strict,
                    visited,
                )?;
                warnings.extend(source_resolved.warnings);
                // Omitted palettes inherit resolved colors; explicit palettes
                // retain replacement semantics for both kinds of source.
                if matches!(&sprite.palette, crate::models::PaletteRef::Named(n) if n.is_empty()) {
                    inherited_palette = Some(source_resolved.palette);
                }
                (source_resolved.regions, source_resolved.size)
            } else if strict {
                return Err(SpriteError::SourceNotFound {
                    sprite: sprite.name.clone(),
                    source_name: source_name.clone(),
                });
            } else {
                warnings.push(SpriteWarning::source_not_found(&sprite.name, source_name));
                (None, None)
            }
        } else {
            (sprite.regions.clone(), None)
        };

        // Resolve the sprite's own palette. An `extends` sprite may omit its
        // `palette` entirely (an empty Named ref), inheriting the base's; if it
        // declares one, those colors override the inherited tokens key-by-key.
        let palette_omitted =
            matches!(&sprite.palette, crate::models::PaletteRef::Named(n) if n.is_empty());
        let own_palette = if inherited_palette.is_some() && palette_omitted {
            HashMap::new()
        } else {
            match palette_registry.resolve(sprite, strict) {
                Ok(result) => {
                    if let Some(warning) = result.warning {
                        warnings.push(SpriteWarning { message: warning.message });
                    }
                    result.palette.colors
                }
                Err(e) => {
                    // In strict mode, this would have returned an error from resolve()
                    // In lenient mode, we got a fallback. Map the error for strict.
                    if strict {
                        // The resolve() function already handles strict vs lenient
                        return Err(SpriteError::NotFound(format!("palette error: {}", e)));
                    }
                    HashMap::new()
                }
            }
        };

        let mut palette = if let Some(mut base_palette) = inherited_palette {
            for (token, color) in own_palette {
                base_palette.insert(token, color);
            }
            base_palette
        } else {
            own_palette
        };

        remap_tokens(&mut palette, &sprite.tokens, strict, &mut warnings)?;

        // Apply a sprite-level group translation last, after inheritance and
        // region merging, by expanding it into per-region `translate` offsets.
        let mut final_regions = base_regions;
        if let Some(group) = &sprite.translate {
            if let Some(regions) = final_regions.as_mut() {
                crate::models::apply_group_translate(regions, group);
            }
        }

        Ok(ResolvedSprite {
            name: sprite.name.clone(),
            // Use sprite's explicit size, or fall back to the inherited size
            size: sprite.size.or(base_size),
            palette,
            warnings,
            nine_slice: sprite.nine_slice.clone(),
            regions: final_regions,
        })
    }

    /// Resolve a variant from its fully resolved base, preserving cycle tracking.
    fn resolve_variant(
        &self,
        variant: &Variant,
        palette_registry: &PaletteRegistry,
        strict: bool,
        visited: &mut Vec<String>,
    ) -> Result<ResolvedSprite, SpriteError> {
        if visited.contains(&variant.name) {
            visited.push(variant.name.clone());
            if strict {
                return Err(SpriteError::CircularReference {
                    sprite: variant.name.clone(),
                    chain: visited.clone(),
                });
            }
            return Ok(ResolvedSprite {
                name: variant.name.clone(),
                size: None,
                palette: HashMap::new(),
                warnings: vec![SpriteWarning {
                    message: format!("Circular reference detected: {}", visited.join(" -> ")),
                }],
                nine_slice: None,
                regions: None,
            });
        }
        visited.push(variant.name.clone());
        if !self.contains(&variant.base) {
            if strict {
                return Err(SpriteError::BaseNotFound {
                    variant: variant.name.clone(),
                    base: variant.base.clone(),
                });
            }
            return Ok(ResolvedSprite {
                name: variant.name.clone(),
                size: None,
                palette: HashMap::new(),
                warnings: vec![SpriteWarning::base_not_found(&variant.name, &variant.base)],
                nine_slice: None,
                regions: None,
            });
        }
        let mut resolved =
            self.resolve_reference_internal(&variant.base, palette_registry, strict, visited)?;
        resolved.name = variant.name.clone();
        for (token, color) in &variant.palette {
            resolved.palette.insert(token.clone(), color.clone());
        }
        remap_tokens(&mut resolved.palette, &variant.tokens, strict, &mut resolved.warnings)?;
        Ok(resolved)
    }

    /// Get all sprite and variant names.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.sprites.keys().chain(self.variants.keys())
    }

    /// Get the total number of sprites and variants in the registry.
    pub fn len(&self) -> usize {
        self.sprites.len() + self.variants.len()
    }

    /// Check if the registry is empty (no sprites or variants).
    pub fn is_empty(&self) -> bool {
        self.sprites.is_empty() && self.variants.is_empty()
    }

    /// Clear all sprites and variants from the registry.
    pub fn clear(&mut self) {
        self.sprites.clear();
        self.variants.clear();
    }

    /// Get the number of sprites (excluding variants).
    pub fn sprite_count(&self) -> usize {
        self.sprites.len()
    }

    /// Get the number of variants (excluding sprites).
    pub fn variant_count(&self) -> usize {
        self.variants.len()
    }

    /// Iterate over all sprites in the registry.
    pub fn sprites(&self) -> impl Iterator<Item = (&String, &Sprite)> {
        self.sprites.iter()
    }

    /// Iterate over all variants in the registry.
    pub fn variants(&self) -> impl Iterator<Item = (&String, &Variant)> {
        self.variants.iter()
    }
}

impl Registry<Sprite> for SpriteRegistry {
    fn contains(&self, name: &str) -> bool {
        self.sprites.contains_key(name)
    }

    fn get(&self, name: &str) -> Option<&Sprite> {
        self.sprites.get(name)
    }

    fn len(&self) -> usize {
        self.sprites.len()
    }

    fn clear(&mut self) {
        self.sprites.clear();
    }

    fn names(&self) -> Box<dyn Iterator<Item = &String> + '_> {
        Box::new(self.sprites.keys())
    }
}

impl Registry<Variant> for SpriteRegistry {
    fn contains(&self, name: &str) -> bool {
        self.variants.contains_key(name)
    }

    fn get(&self, name: &str) -> Option<&Variant> {
        self.variants.get(name)
    }

    fn len(&self) -> usize {
        self.variants.len()
    }

    fn clear(&mut self) {
        self.variants.clear();
    }

    fn names(&self) -> Box<dyn Iterator<Item = &String> + '_> {
        Box::new(self.variants.keys())
    }
}
