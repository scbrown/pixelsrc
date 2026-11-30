use pixelsrc::{
    models::TtpObject,
    registry::{PaletteRegistry, SpriteRegistry},
};
use std::process::Command;
const SOURCE: &str = r##"
{type:"palette",name:"p",colors:{band:"#888888",gold:"#ffc914",coral:"#ff5a1f"}}
{type:"sprite",name:"base",size:[1,1],palette:"p",regions:{band:{rect:[0,0,1,1]}}}
{type:"variant",name:"gold",base:"base",tokens:{band:"gold"}}
{type:"sprite",name:"coral",source:"base",tokens:{band:"coral"}}
"##;
fn registry(text: &str) -> (SpriteRegistry, PaletteRegistry) {
    let parsed = pixelsrc::parser::parse_stream(text.as_bytes());
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    let (mut sprites, mut palettes) = (SpriteRegistry::new(), PaletteRegistry::new());
    for object in parsed.objects {
        match object {
            TtpObject::Palette(p) => palettes.register(p),
            TtpObject::Sprite(s) => sprites.register_sprite(s),
            TtpObject::Variant(v) => sprites.register_variant(v),
            _ => {}
        }
    }
    (sprites, palettes)
}
#[test]
fn remaps_use_palette_colors_for_variants_and_source_sprites() {
    let (s, p) = registry(SOURCE);
    assert_eq!(s.resolve("gold", &p, true).unwrap().palette["band"], "#ffc914");
    assert_eq!(s.resolve("coral", &p, true).unwrap().palette["band"], "#ff5a1f");
    assert_eq!(s.resolve("base", &p, true).unwrap().palette["band"], "#888888");
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.pxl");
    std::fs::write(&input, SOURCE).unwrap();
    for (name, color) in [("gold", [255, 201, 20, 255]), ("coral", [255, 90, 31, 255])] {
        let out = dir.path().join(format!("{name}.png"));
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("render")
            .arg(&input)
            .args(["-s", name, "--strict", "-o"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(image::open(out).unwrap().to_rgba8().get_pixel(0, 0).0, color);
    }
}
#[test]
fn swaps_are_simultaneous_and_missing_tokens_warn_or_fail() {
    let text=format!("{SOURCE}\n{{type:'variant',name:'swap',base:'base',tokens:{{gold:'coral',coral:'gold'}}}}\n{{type:'variant',name:'bad',base:'base',tokens:{{band:'missing'}}}}");
    let (s, p) = registry(&text);
    let swap = s.resolve("swap", &p, true).unwrap();
    assert_eq!(swap.palette["gold"], "#ff5a1f");
    assert_eq!(swap.palette["coral"], "#ffc914");
    assert!(s.resolve("bad", &p, true).is_err());
    assert!(s
        .resolve("bad", &p, false)
        .unwrap()
        .warnings
        .iter()
        .any(|w| w.message.contains("unknown palette token")));
}
#[test]
fn formatter_preserves_token_maps_and_source() {
    for text in [
        r#"{"type":"variant","name":"v","base":"s","tokens":{"band":"gold"}}"#,
        r#"{"type":"sprite","name":"v","source":"s","tokens":{"band":"gold"}}"#,
    ] {
        let formatted = pixelsrc::fmt::format_pixelsrc(text).unwrap();
        let parsed = pixelsrc::parser::parse_stream(formatted.as_bytes());
        assert!(parsed.warnings.is_empty());
        match &parsed.objects[0] {
            TtpObject::Variant(v) => assert_eq!(v.tokens["band"], "gold"),
            TtpObject::Sprite(s) => {
                assert_eq!(s.tokens["band"], "gold");
                assert_eq!(s.source.as_deref(), Some("s"));
            }
            _ => panic!(),
        }
    }
}
#[test]
fn validation_explains_css_color_token_ambiguity() {
    let text = format!(
        "{SOURCE}\n{{type:'variant',name:'ambiguous',base:'base',palette:{{band:'gold'}}}}"
    );
    let mut validator = pixelsrc::validate::Validator::new();
    for (line, source) in text.lines().enumerate() {
        validator.validate_line(line + 1, source);
    }
    validator.report_unused_palette_tokens();
    assert!(validator.issues().iter().any(|i| i.message.contains("also a base palette token")));
}
