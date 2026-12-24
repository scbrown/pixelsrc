//! Derived regions preserve their source and sample affine transforms.
use pixelsrc::models::RegionDef;
use pixelsrc::structured::{rasterize_regions, region_transform_errors};
use serde_json::json;

fn regions(value: serde_json::Value) -> indexmap::IndexMap<String, RegionDef> {
    serde_json::from_value(value).unwrap()
}

#[test]
fn identity_flip_chain_and_clipping() {
    let defs = regions(json!({
        "a":{"rect":[1,1,3,2]},
        "b":{"from":"a","transform":"scaleY(-1)","origin":[0,3]},
        "c":{"from":"b","transform":"translate(-2,0)"},
        "identity":{"from":"a"}
    }));
    assert!(region_transform_errors(&defs).is_empty());
    let mut warnings = vec![];
    let pixels = rasterize_regions(&defs, 8, 8, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(pixels["a"], pixels["identity"]);
    assert_eq!(pixels["b"], pixels["a"].iter().map(|&(x, y)| (x, 6 - y)).collect());
    assert_eq!(pixels["c"], [(0, 4), (1, 4), (0, 5), (1, 5)].into_iter().collect());
    assert_eq!(pixels["a"].len(), 6);
}

#[test]
fn invalid_references_and_ordinary_transform_restrictions() {
    for (source, error) in [("missing", "from 'missing'"), ("a", "a -> a")] {
        let defs = regions(json!({"a":{"from":source},"b":{"rect":[0,0,2,2]}}));
        assert!(region_transform_errors(&defs).iter().any(|(_, s)| s.contains(error)));
    }
    for transform in ["rotate(27deg)", "scale(0.72)", "skewX(-27deg)"] {
        let defs = regions(json!({"a":{"rect":[0,0,2,2],"transform":transform}}));
        assert!(!region_transform_errors(&defs).is_empty());
    }
}

#[test]
fn affine_functions_and_repeated_operations() {
    use pixelsrc::region_transform::{parse_derived_transform, resample_region};
    let source = [(2, 3)].into_iter().collect();
    for text in ["translate(1,2) translate(2,1)", "matrix(1,0,0,1,3,3)"] {
        assert_eq!(
            resample_region(&source, parse_derived_transform(text).unwrap(), [0.0, 0.0], 10, 10),
            [(5, 6)].into_iter().collect()
        );
    }
    for text in ["scaleX(0.72) scaleY(-1)", "rotate(0.3rad)", "skewY(12deg)"] {
        assert!(parse_derived_transform(text).is_ok());
    }
}

#[test]
fn squash_shear_matches_expected_png() {
    let defs = regions(json!({
        "body":{"rect":[3,2,4,5]},
        "shadow":{"from":"body","origin":[0,8],"transform":"scaleY(-0.72) skewX(-27deg)"}
    }));
    let mut warnings = vec![];
    let pixels = rasterize_regions(&defs, 16, 16, &mut warnings);
    assert!(warnings.is_empty());
    let mut actual = image::RgbaImage::new(16, 16);
    for &(x, y) in &pixels["shadow"] {
        actual.put_pixel(x as u32, y as u32, image::Rgba([0, 0, 0, 255]));
    }
    let expected =
        image::load_from_memory(include_bytes!("fixtures/expected/region_squash_shear.png"))
            .unwrap()
            .to_rgba8();
    assert_eq!(actual, expected);
}
