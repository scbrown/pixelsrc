//! SVG spelling compatibility and format preservation.
use pixelsrc::models::RegionDef;
use pixelsrc::structured::rasterize_region;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Command;

fn cases() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "rect",
            json!({"rect":{"x":2,"y":4,"width":12,"height":8,"rx":2}}),
            json!({"rect":[2,4,12,8],"round":2}),
        ),
        ("circle", json!({"circle":{"cx":5,"cy":6,"r":1}}), json!({"circle":[5,6,1]})),
        (
            "ellipse",
            json!({"ellipse":{"cx":8,"cy":10,"rx":5,"ry":3}}),
            json!({"ellipse":[8,10,5,3]}),
        ),
        (
            "polyline",
            json!({"polyline":[[12,10],[14,8],[15,9]],"stroke-width":1}),
            json!({"line":[[12,10],[14,8],[15,9]],"thickness":1}),
        ),
        ("polygon", json!({"polygon":"4,0 8,0 6,3"}), json!({"polygon":[[4,0],[8,0],[6,3]]})),
    ]
}

fn pixels(value: &Value) -> HashSet<(i32, i32)> {
    let region: RegionDef = serde_json::from_value(value.clone()).unwrap();
    let mut warnings = Vec::new();
    let pixels = rasterize_region(&region, &HashMap::new(), 20, 20, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    pixels
}

fn sprite(region: Value) -> Value {
    json!({"type":"sprite","name":"shape","size":[20,20],"palette":{"a":"#ff000080"},"regions":{"a":region}})
}

#[test]
fn issue_examples_are_pixel_identical_and_keep_their_form() {
    for (name, svg, array) in cases() {
        let expected = pixels(&array);
        assert_eq!(pixels(&svg), expected, "{name}");
        println!("{name}: SVG={} array={}", expected.len(), expected.len());
        for value in [svg, array] {
            let region: RegionDef = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(region).unwrap(), value);
        }
    }
}

#[test]
fn cli_render_and_fmt_preserve_both_forms() {
    let dir = tempfile::tempdir().unwrap();
    for (name, svg, array) in cases() {
        let mut images = Vec::new();
        for (i, form) in [svg, array].into_iter().enumerate() {
            let source = sprite(form.clone());
            let input = dir.path().join(format!("{name}-{i}.pxl"));
            let output = dir.path().join(format!("{name}-{i}.png"));
            std::fs::write(&input, source.to_string()).unwrap();
            let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
                .arg("render")
                .arg(&input)
                .args(["--strict", "-o"])
                .arg(&output)
                .output()
                .unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            images.push(image::open(output).unwrap().to_rgba8());
            let result =
                Command::new(env!("CARGO_BIN_EXE_pxl")).arg("fmt").arg(&input).output().unwrap();
            assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
            // fmt rewrites the input file by default.
            let formatted_text = std::fs::read_to_string(&input).unwrap();
            let formatted: Value = serde_json::from_str(&formatted_text).unwrap();
            assert_eq!(formatted["regions"]["a"], form);
            let formatted_again = pixelsrc::fmt::format_pixelsrc(&formatted_text).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&formatted_again).unwrap(), formatted);
        }
        assert_eq!(images[0], images[1], "{name}");
    }
}

#[test]
fn object_errors_keep_the_cause_through_validate() {
    let dir = tempfile::tempdir().unwrap();
    for (shape, keys) in [
        ("rect", vec!["x", "y", "width", "height", "rx"]),
        ("circle", vec!["cx", "cy", "r"]),
        ("ellipse", vec!["cx", "cy", "rx", "ry"]),
    ] {
        let mut object = serde_json::Map::new();
        for key in &keys {
            object.insert((*key).into(), json!(1));
        }
        object.insert("typo".into(), json!(2));
        let mut region = serde_json::Map::new();
        region.insert(shape.into(), object.into());
        let input = dir.path().join("invalid.pxl");
        std::fs::write(&input, sprite(region.into()).to_string()).unwrap();
        let result =
            Command::new(env!("CARGO_BIN_EXE_pxl")).arg("validate").arg(input).output().unwrap();
        assert!(!result.status.success());
        let diagnostic = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(diagnostic.contains("unknown field `typo`"), "{diagnostic}");
        for key in keys {
            assert!(diagnostic.contains(key), "{diagnostic}");
        }
    }
}

#[test]
fn optional_radius_compounds_and_polyline_strokes() {
    assert_eq!(
        pixels(&json!({"rect":{"x":2,"y":4,"width":12,"height":8}})),
        pixels(&json!({"rect":[2,4,12,8]}))
    );
    for width in [0, 1, 2, 3] {
        assert_eq!(
            pixels(&json!({"polyline":[[2,2],[7,2],[7,7]],"stroke-width":width})),
            pixels(&json!({"path":"M2 2 L7 2 L7 7","thickness":width}))
        );
    }
    let open = pixels(&json!({"polyline":[[2,2],[7,2],[7,7]]}));
    assert!(!open.contains(&(4, 4)), "polyline must not close or fill");
    for (name, svg, array) in cases() {
        let svg = json!({"union":[svg,{"points":[[19,19]]}]});
        let array = json!({"union":[array,{"points":[[19,19]]}]});
        assert_eq!(pixels(&svg), pixels(&array), "compound {name}");
        let model: RegionDef = serde_json::from_value(svg.clone()).unwrap();
        assert_eq!(serde_json::to_value(model).unwrap(), svg);
    }
    for invalid in [
        json!({"polygon":"1,2 3"}),
        json!({"polygon":"1,no"}),
        json!({"rect":{"x":1,"y":1,"width":1}}),
        json!({"circle":{"cx":1,"cy":1,"r":-1}}),
    ] {
        assert!(serde_json::from_value::<RegionDef>(invalid).is_err());
    }
}

#[test]
fn legacy_serialization_remains_byte_identical_and_edits_update_svg_forms() {
    let array: RegionDef = serde_json::from_value(json!({"rect":[2,4,12,8],"round":2})).unwrap();
    assert_eq!(serde_json::to_string(&array).unwrap(), r#"{"rect":[2,4,12,8],"round":2}"#);
    let mut object: RegionDef =
        serde_json::from_value(json!({"rect":{"x":2,"y":4,"width":12,"height":8,"rx":2}})).unwrap();
    object.rect = Some([3, 5, 13, 9]);
    object.round = Some(3);
    assert_eq!(
        serde_json::to_value(object).unwrap(),
        json!({"rect":{"x":3,"y":5,"width":13,"height":9,"rx":3}})
    );
}
