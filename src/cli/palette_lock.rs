//! Color membership checks for the validate command's palette lock.

use std::collections::BTreeSet;

use crate::models::TtpObject;
use crate::palette_parser::{PaletteParser, ParseMode};
use crate::registry::{PaletteRegistry, SpriteRegistry};

pub(super) fn check(objects: &[TtpObject], name: &str) -> Result<(), String> {
    let mut palettes = PaletteRegistry::new();
    let mut sprites = SpriteRegistry::new();
    for object in objects {
        match object {
            TtpObject::Palette(p) => palettes.register(p.clone()),
            TtpObject::Sprite(s) => sprites.register_sprite(s.clone()),
            TtpObject::Variant(v) => sprites.register_variant(v.clone()),
            _ => {}
        }
    }
    let builtin = name.strip_prefix('@').and_then(crate::palettes::get_builtin);
    let palette = builtin
        .as_ref()
        .or_else(|| palettes.get(name))
        .ok_or_else(|| format!("Unknown palette lock '{name}'"))?;
    let parser = PaletteParser::new();
    let allowed = parser
        .parse(&palette.colors, ParseMode::Strict)
        .map_err(|e| format!("Palette lock '{name}': {e}"))?;
    let mut errors = BTreeSet::new();
    let names: BTreeSet<_> = sprites.names().collect();
    for sprite_name in names {
        let sprite = sprites
            .resolve(sprite_name, &palettes, true)
            .map_err(|e| format!("Palette lock '{name}': {e}"))?;
        let colors = parser
            .parse(&sprite.palette, ParseMode::Strict)
            .map_err(|e| format!("Sprite '{sprite_name}': {e}"))?;
        // Check effective palette entries, including inherited and variant colors.
        for (token, color) in &colors.colors {
            if color[3] != 0 && !allowed.colors.values().any(|allowed| allowed == color) {
                errors.insert(format!(
                    "Sprite '{sprite_name}' token '{token}' color rgba({}, {}, {}, {}) is outside palette lock '{name}'",
                    color[0], color[1], color[2], color[3]
                ));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.into_iter().collect::<Vec<_>>().join("\n"))
    }
}
