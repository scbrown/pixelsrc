//! CLI integration tests for `pxl analyze` on region-format files.

use pixelsrc::mask::TokenGrid;
use pixelsrc::models::{Sprite, TtpObject};
use pixelsrc::parser::parse_stream;
use pixelsrc::registry::{PaletteRegistry, SpriteRegistry};
use pixelsrc::renderer::render_resolved;
use serde_json::{json, Value};
use std::io::Write;
use std::process::Command;

/// Two 4x3 sprites; `patch` extends `block`. Worked out by hand:
///
/// ```text
/// block                    patch
/// body mark mark body      body  body  body  body
/// body body body body      shade shade shade shade
/// _    _    _    _         mark  _     _     _
/// ```
///
/// `under` is painted over completely in both, so it is never visible.
const FIXTURE: &str = "tests/fixtures/valid/analyze_regions.jsonl";

fn analyze(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("analyze")
        .args(args)
        .output()
        .expect("Failed to execute pxl");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

fn analyze_json(path: &str) -> Value {
    serde_json::from_str(&analyze(&[path, "--format", "json"])).expect("valid JSON")
}

fn analyze_source(source: &str) -> (Value, String) {
    let mut file = tempfile::Builder::new().suffix(".pxl").tempfile().expect("temp file");
    file.write_all(source.as_bytes()).expect("write source");
    let path = file.path().to_str().expect("UTF-8 path");
    (analyze_json(path), analyze(&[path]))
}

#[test]
fn json_counts_visible_pixels_per_token() {
    let report = analyze_json(FIXTURE);

    assert_eq!(report["total_sprites"], 2);
    assert_eq!(report["unmeasured_sprites"], 0);
    assert_eq!(report["total_token_occurrences"], 24);
    assert_eq!(report["unique_tokens"], 4);

    let top: Vec<(&str, u64)> = report["top_tokens"]
        .as_array()
        .expect("top_tokens")
        .iter()
        .map(|t| (t["token"].as_str().unwrap(), t["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(top, [("body", 10), ("_", 7), ("body_shade", 4), ("mark", 3)]);
    assert_eq!(report["top_tokens"][3]["percentage"], 12.5);

    assert_eq!(
        report["co_occurrence"],
        json!([
            {"token1": "body", "token2": "mark", "sprites": 2},
            {"token1": "body", "token2": "body_shade", "sprites": 1},
            {"token1": "body_shade", "token2": "mark", "sprites": 1},
        ])
    );
    assert_eq!(
        report["token_families"],
        json!([{"prefix": "body", "tokens": ["body", "body_shade"], "total_count": 14}])
    );
    assert_eq!(report["avg_palette_size"], 5.0);
}

#[test]
fn text_reports_the_same_figures() {
    let text = analyze(&[FIXTURE]);
    for line in [
        "  body               10  (41.7%)",
        "  _                   7  (29.2%)",
        "  body_shade          4  (16.7%)",
        "  mark                3  (12.5%)",
        "  body + mark            2 sprites",
        "  body*        2 tokens, 14 occurrences",
        "    4x3         2 sprites (100%)",
    ] {
        assert!(text.lines().any(|l| l == line), "missing {line:?} in:\n{text}");
    }
    assert!(!text.contains("under"), "hidden region reported:\n{text}");
    assert!(!text.contains("not measured"), "{text}");
}

#[test]
fn output_does_not_vary_between_runs() {
    let first = (analyze(&["examples/hero.pxl"]), analyze_json("examples/hero.pxl"));
    for _ in 0..10 {
        assert_eq!((analyze(&["examples/hero.pxl"]), analyze_json("examples/hero.pxl")), first);
    }
}

#[test]
fn braced_and_bare_token_names_are_one_token() {
    let (report, _) = analyze_source(
        r##"{"type":"sprite","name":"a","size":[2,1],"palette":{"x":"#F00"},"regions":{"x":{"points":[[0,0]]}}}
{"type":"sprite","name":"b","size":[2,1],"palette":{"{x}":"#F00"},"regions":{"{x}":{"points":[[0,0]]}}}"##,
    );
    assert_eq!(report["unique_tokens"], 2);
    assert_eq!(report["top_tokens"][0]["token"], "_");
    assert_eq!(report["top_tokens"][1]["token"], "x");
    assert_eq!(report["top_tokens"][1]["count"], 2);
}

#[test]
fn sprites_without_figures_are_reported_as_unmeasured() {
    // No regions, no size, and a declaration replaced by a later one.
    let (report, text) = analyze_source(
        r##"{"type":"sprite","name":"empty","size":[2,2],"palette":{"x":"#F00"}}
{"type":"sprite","name":"unsized","palette":{"x":"#F00"},"regions":{"x":{"points":[[0,0]]}}}
{"type":"sprite","name":"twice","size":[3,1],"palette":{"x":"#F00"},"regions":{"x":{"rect":[0,0,3,1]}}}
{"type":"sprite","name":"twice","size":[1,1],"palette":{"x":"#F00"},"regions":{"x":{"points":[[0,0]]}}}"##,
    );
    assert_eq!(report["total_sprites"], 4);
    assert_eq!(report["unmeasured_sprites"], 3);
    assert_eq!(report["total_token_occurrences"], 1);
    assert_eq!(report["avg_palette_size"], Value::Null, "no named palette was measured");
    assert!(text.contains("Sprites not measured: 3"), "{text}");
}

#[test]
fn unparseable_file_counts_as_failed() {
    let (report, text) = analyze_source("{\"type\": \"sprite\", \"name\": }\n");
    assert_eq!(report["files_analyzed"], 0);
    assert_eq!(report["files_failed"], 1);
    assert!(text.contains("FAILED FILES"), "{text}");
}

/// The grid the figures are counted from must show what the renderer draws.
#[test]
fn token_grid_matches_rendered_pixels() {
    for path in ["examples/coin.pxl", "examples/hero.pxl", "examples/banner_pxl.jsonl", FIXTURE] {
        let source = std::fs::read(path).expect("read example");
        let mut sprites = SpriteRegistry::new();
        let mut palettes = PaletteRegistry::new();
        let mut names = Vec::new();
        for object in parse_stream(source.as_slice()).objects {
            match object {
                TtpObject::Sprite(sprite) => {
                    names.push(sprite.name.clone());
                    sprites.register_sprite(sprite);
                }
                TtpObject::Palette(palette) => palettes.register(palette),
                _ => {}
            }
        }
        for name in names {
            let resolved = sprites.resolve(&name, &palettes, true).expect("resolves");
            let (image, _) = render_resolved(&resolved);
            let grid = TokenGrid::from_sprite(&Sprite {
                name: name.clone(),
                size: resolved.size,
                regions: resolved.regions.clone(),
                ..Default::default()
            })
            .expect("grid");
            for (x, y, pixel) in image.enumerate_pixels() {
                let token = grid.sample(x, y).expect("in bounds");
                let expected = match resolved.palette.get(token) {
                    Some(color) => pixelsrc::color::parse_color(color).expect("color"),
                    None => image::Rgba([0, 0, 0, 0]),
                };
                assert_eq!(*pixel, expected, "{path} {name} at ({x}, {y}): {token}");
            }
        }
    }
}
