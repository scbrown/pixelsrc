//! Pixel-level regression coverage for palette effects and the CLI render path.
use image::{Rgba, RgbaImage};
use pixelsrc::transforms::{apply_image_transform, DitherPattern, GradientDirection, Transform};
use std::collections::HashMap;

fn palette() -> HashMap<String, String> {
    [("dark", "#000000"), ("light", "#ffffff"), ("red", "#ff0000")]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}

#[test]
fn dither_exact_checker_and_endpoints() {
    let mut source = RgbaImage::from_pixel(2, 2, Rgba([255; 4]));
    source.put_pixel(1, 1, Rgba([0; 4]));
    let effect = |threshold| Transform::Dither {
        pattern: DitherPattern::Checker,
        tokens: ("{dark}".into(), "{light}".into()),
        threshold,
        seed: 0,
    };
    let result = apply_image_transform(&source, &effect(0.5), Some(&palette())).unwrap();
    assert_eq!(
        result.into_raw(),
        vec![0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0]
    );
    for (threshold, value) in [(0.0, 255), (1.0, 0)] {
        let result = apply_image_transform(&source, &effect(threshold), Some(&palette())).unwrap();
        assert_eq!(result.get_pixel(0, 0)[0], value);
    }
    assert!(apply_image_transform(&source, &effect(0.5), None).is_err());
    assert!(apply_image_transform(&source, &effect(f64::NAN), Some(&palette())).is_err());
}

#[test]
fn gradient_directions_and_single_pixel() {
    let source = RgbaImage::from_pixel(3, 3, Rgba([255; 4]));
    for direction in
        [GradientDirection::Horizontal, GradientDirection::Vertical, GradientDirection::Radial]
    {
        let effect = Transform::DitherGradient {
            direction,
            from: "{light}".into(),
            to: "{dark}".into(),
            pattern: DitherPattern::Ordered4x4,
        };
        let result = apply_image_transform(&source, &effect, Some(&palette())).unwrap();
        let start = if direction == GradientDirection::Radial { (1, 1) } else { (0, 0) };
        assert_eq!(result.get_pixel(start.0, start.1), &Rgba([255; 4]));
        assert_eq!(result.get_pixel(2, 2), &Rgba([0, 0, 0, 255]));
        let one = apply_image_transform(
            &RgbaImage::from_pixel(1, 1, Rgba([255; 4])),
            &effect,
            Some(&palette()),
        )
        .unwrap();
        assert_eq!(one.get_pixel(0, 0), &Rgba([255; 4]));
    }
}

#[test]
fn selective_outline_auto_mapping_and_fallback() {
    let source = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]));
    for (mapping, fallback, expected) in [
        (None, None, Rgba([179, 0, 0, 255])),
        (Some(HashMap::from([("{red}".into(), "{light}".into())])), None, Rgba([255; 4])),
        (Some(HashMap::from([("*".into(), "{dark}".into())])), None, Rgba([0, 0, 0, 255])),
        (None, Some("{light}".into()), Rgba([255; 4])),
    ] {
        let result = apply_image_transform(
            &source,
            &Transform::SelOut { fallback, mapping },
            Some(&palette()),
        )
        .unwrap();
        assert_eq!(result.dimensions(), (3, 3));
        assert_eq!(result.get_pixel(1, 1), source.get_pixel(0, 0));
        for (x, y, pixel) in result.enumerate_pixels() {
            if (x, y) != (1, 1) {
                assert_eq!(*pixel, expected);
            }
        }
    }
}

#[test]
fn subpixel_blends_alpha_without_dark_fringes() {
    let mut source = RgbaImage::new(2, 2);
    source.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    let result =
        apply_image_transform(&source, &Transform::Subpixel { x: 0.5, y: 0.5 }, None).unwrap();
    assert!(result.pixels().all(|p| *p == Rgba([255, 0, 0, 64])));
    assert_eq!(
        apply_image_transform(&source, &Transform::Subpixel { x: 0.0, y: 0.0 }, None).unwrap(),
        source
    );
    assert!(apply_image_transform(&source, &Transform::Subpixel { x: 1.1, y: 0.0 }, None).is_err());
}

#[test]
fn golden_strict_cli_palette_dither_render() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.pxl");
    let output = dir.path().join("out.png");
    std::fs::write(&input, r##"{type:"palette",name:"p",colors:{a:"#ffffff",dark:"#000000",light:"#ffffff"}}
{type:"sprite",name:"base",size:[2,2],palette:"p",regions:{a:{rect:[0,0,2,2]}}}
{type:"sprite",name:"s",source:"base",palette:"p",transform:[{op:"dither",pattern:"checker",tokens:["{dark}","{light}"]}]}
"##).unwrap();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(&input)
        .arg("--strict")
        .arg("--sprite")
        .arg("s")
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let image = image::open(output).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (2, 2));
    assert_eq!(
        image.into_raw(),
        vec![0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255]
    );
}

#[test]
fn unsupported_darken_setting_is_explicit() {
    assert!(pixelsrc::transforms::parse_transform_value(&serde_json::json!({
        "op": "sel-out", "auto_darken": 0.2
    }))
    .unwrap_err()
    .to_string()
    .contains("not yet supported"));
}

#[test]
fn dither_patterns_are_seeded_and_preserve_holes() {
    let mut source = RgbaImage::from_pixel(8, 8, Rgba([255; 4]));
    source.put_pixel(3, 3, Rgba([0; 4]));
    for pattern in [
        DitherPattern::Checker,
        DitherPattern::Ordered2x2,
        DitherPattern::Ordered4x4,
        DitherPattern::Ordered8x8,
        DitherPattern::Diagonal,
        DitherPattern::Horizontal,
        DitherPattern::Vertical,
        DitherPattern::Noise,
    ] {
        let effect = Transform::Dither {
            pattern,
            tokens: ("dark".into(), "light".into()),
            threshold: 0.5,
            seed: 42,
        };
        let first = apply_image_transform(&source, &effect, Some(&palette())).unwrap();
        assert_eq!(first, apply_image_transform(&source, &effect, Some(&palette())).unwrap());
        assert_eq!(first.get_pixel(3, 3)[3], 0);
        assert!(first.pixels().any(|p| *p == Rgba([0, 0, 0, 255])));
        assert!(first.pixels().any(|p| *p == Rgba([255; 4])));
    }
}

#[test]
fn radial_small_canvas_reaches_end_color() {
    let source = RgbaImage::from_pixel(2, 2, Rgba([255; 4]));
    let effect = Transform::DitherGradient {
        direction: GradientDirection::Radial,
        from: "light".into(),
        to: "dark".into(),
        pattern: DitherPattern::Ordered4x4,
    };
    let result = apply_image_transform(&source, &effect, Some(&palette())).unwrap();
    assert!(result.pixels().all(|p| *p == Rgba([0, 0, 0, 255])));
}
