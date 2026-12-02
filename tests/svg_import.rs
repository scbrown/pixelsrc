//! SVG import geometry, diagnostics, rendering and PNG regression checks.
use pixelsrc::import::svg::{import_svg, is_svg};
use serde_json::Value;
use std::{path::Path, process::Command};

const ICON: &str = include_str!("fixtures/svg/icon.svg");

fn objects(text: &str) -> Vec<Value> {
    text.lines().map(|s| serde_json::from_str(s).unwrap()).collect()
}

#[test]
fn icon_regions_tokens_and_diagnostics() {
    let result = import_svg(ICON, "icon", Some("32x24")).unwrap();
    assert_eq!(
        result.skipped,
        vec![
            "Skipped <linearGradient id=\"gradient\">: unsupported element",
            "Skipped <radialGradient>: unsupported element",
            "Skipped <text id=\"label\">: unsupported element",
            "Skipped <filter id=\"blur\">: unsupported element",
            "Skipped <mask id=\"mask\">: unsupported element",
            "Skipped <clipPath id=\"clip\">: unsupported element",
            "Skipped <use id=\"reuse\">: unsupported element",
            "Skipped <image id=\"bitmap\">: unsupported element",
            "Skipped <style>: unsupported element",
            "Skipped <unknown id=\"mystery\">: unsupported element",
        ]
    );
    assert_eq!(result.jsonl, include_str!("fixtures/svg/icon.pxl"));
    let o = objects(&result.jsonl);
    assert_eq!(o[0]["colors"].as_object().unwrap().len(), 8);
    assert_eq!(o[0]["colors"]["red"], "#ff0000ff");
    assert_eq!(o[0]["colors"]["blue"], "#0000ffff");
    let regions = &o[1]["regions"];
    assert_eq!(regions["background"]["z"], 0);
    assert_eq!(regions["red"]["z"], 1);
    assert_eq!(regions["red"]["union"].as_array().unwrap().len(), 2);
    assert_eq!(regions["open"]["union"][0]["base"]["stroke-width"], 2);
    assert!(result.jsonl.contains("\"circle\""));
    assert!(result.jsonl.contains("\"ellipse\""));
    assert!(result.jsonl.contains("\"polygon\""));
    assert!(result.jsonl.contains("\"line\""));
    assert!(result.jsonl.contains("\"path\""));
}

#[test]
fn viewport_size_detection_and_errors() {
    let source = r#"<svg width="10px" height="5"><rect class="ink" width="10" height="5" style="fill:rgb(255,0,0)"/></svg>"#;
    let result = import_svg(source, "test", Some("20x5")).unwrap();
    let o = objects(&result.jsonl);
    assert_eq!(o[1]["size"], serde_json::json!([20, 5]));
    assert_eq!(o[1]["regions"]["ink"]["union"][0]["rect"]["width"], 20);
    assert!(is_svg(Path::new("icon.data"), source.as_bytes()));
    assert!(is_svg(Path::new("ICON.SVG"), b""));
    assert!(!is_svg(Path::new("icon.png"), b"\x89PNG"));
    for size in ["0x2", "2x0", "nope", "-1x2"] {
        assert!(import_svg(source, "t", Some(size)).is_err());
    }
    assert!(import_svg("<svg/>", "t", None).is_err());
    assert!(import_svg("<svg>", "t", None).is_err());
}

#[test]
fn transform_composition_and_skips() {
    let source = r#"<svg viewBox="10 20 10 10"><g transform="translate(10 20)"><g transform="scale(2)"><rect id="a" width="2" height="2"/></g></g><rect id="bad" transform="skewX(10)" width="1" height="1"/><rect id="clip" clip-path="url(#x)" width="1" height="1"/></svg>"#;
    let result = import_svg(source, "t", Some("20x10")).unwrap();
    let o = objects(&result.jsonl);
    assert_eq!(
        o[1]["regions"]["a"]["union"][0]["rect"],
        serde_json::json!({"x":0,"y":0,"width":8,"height":4})
    );
    assert_eq!(result.skipped.len(), 2);
    assert!(result.skipped[0].contains("unsupported transform skewX"));
    assert!(result.skipped[1].contains("unsupported clip-path"));
}

#[test]
fn cli_svg_render_matches_expected() {
    let dir = tempfile::tempdir().unwrap();
    let pxl = dir.path().join("icon.pxl");
    let png = dir.path().join("icon.png");
    let binary = env!("CARGO_BIN_EXE_pxl");
    let output = Command::new(binary)
        .args(["import", "tests/fixtures/svg/icon.svg", "--size", "32x24", "-o"])
        .arg(&pxl)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let result = import_svg(ICON, "icon", Some("32x24")).unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), result.skipped.join("\n") + "\n");
    assert_eq!(std::fs::read_to_string(&pxl).unwrap(), result.jsonl);
    let output = Command::new(binary).arg("render").arg(&pxl).arg("-o").arg(&png).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let actual = image::open(png).unwrap().to_rgba8();
    let expected = image::open("tests/fixtures/svg/icon.png").unwrap().to_rgba8();
    assert_eq!(actual, expected);
}

#[test]
fn png_cli_matches_existing_import() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("solid.png");
    let destination = dir.path().join("solid.pxl");
    image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255])).save(&source).unwrap();
    let legacy = pixelsrc::import::import_png(&source, "solid", 16).unwrap().to_jsonl();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("import")
        .arg(source)
        .arg("-o")
        .arg(&destination)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(objects(&std::fs::read_to_string(destination).unwrap()), objects(&legacy));
}

#[test]
fn repeated_colors_preserve_paint_order_and_strokes_stay_open() {
    let source = r#"<svg viewBox="0 0 10 10"><rect id="red" width="10" height="10" fill="red"/><rect id="blue" width="7" height="7" fill="blue"/><rect x="2" y="2" width="2" height="2" fill="red"/><rect id="border" x="5" y="5" width="4" height="4" fill="none" stroke="lime"/></svg>"#;
    let result = import_svg(source, "t", None).unwrap();
    assert!(result.skipped.is_empty());
    let o = objects(&result.jsonl);
    let regions = serde_json::from_value(o[1]["regions"].clone()).unwrap();
    let colors = serde_json::from_value(o[0]["colors"].clone()).unwrap();
    let (image, warnings) =
        pixelsrc::structured::render_structured("t", Some([10, 10]), &regions, &colors);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(image.get_pixel(0, 0).0, [0, 0, 255, 255]);
    assert_eq!(image.get_pixel(2, 2).0, [255, 0, 0, 255]);
    assert_eq!(image.get_pixel(5, 5).0, [0, 255, 0, 255]);
    assert_eq!(image.get_pixel(7, 7).0, [255, 0, 0, 255]);
}
