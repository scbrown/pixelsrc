use pixelsrc::shapes::{inset_band, rasterize_rect};
use std::{collections::HashSet, process::Command};

#[test]
fn bands_partition_source_and_open_ended_ranges_shrink() {
    for size in 1..12 {
        let source = rasterize_rect(0, 0, size, size);
        let mut seen = HashSet::new();
        for depth in 0..size as u32 {
            let band = inset_band(&source, depth, Some(depth + 1), true);
            assert!(seen.is_disjoint(&band));
            assert!(band.is_subset(&source));
            seen.extend(band);
            let shrunk = inset_band(&source, depth, None, true);
            assert!(inset_band(&source, depth + 1, None, true).is_subset(&shrunk));
        }
        assert_eq!(seen, source);
        assert_eq!(inset_band(&source, 0, None, true), source);
        assert!(inset_band(&source, 100, None, true).is_empty());
    }
    let square = rasterize_rect(0, 0, 9, 9);
    assert_eq!(inset_band(&square, 0, Some(2), true).len(), 56);
    assert_eq!(inset_band(&square, 2, Some(4), true).len(), 24);
    assert_eq!(inset_band(&square, 4, None, true).len(), 1);
}
#[test]
fn connectivity_holes_and_disconnected_components_affect_distance() {
    let mut shape = rasterize_rect(0, 0, 3, 3);
    shape.remove(&(0, 0));
    assert!(inset_band(&shape, 1, None, false).contains(&(1, 1)));
    assert!(!inset_band(&shape, 1, None, true).contains(&(1, 1)));
    let mut shape = rasterize_rect(0, 0, 7, 7);
    shape.remove(&(3, 3));
    shape.insert((20, 20));
    let edge = inset_band(&shape, 0, Some(1), true);
    assert!(edge.contains(&(2, 2)));
    assert!(edge.contains(&(20, 20)));
    assert!(!edge.contains(&(3, 3)));
    assert!(inset_band(&HashSet::new(), 0, None, true).is_empty());
}
#[test]
fn forward_and_nested_inset_references_render_real_bands() {
    let source = r##"{type:'sprite',name:'glyph',size:[9,9],palette:{glyph:'#000000',edge:'#ff0000',inner:'#00ff00'},regions:{edge:{union:[{inset:'glyph',from:0,to:2}],z:1},inner:{inset:'glyph',from:2,z:1},glyph:{rect:[0,0,9,9],z:0}}}"##;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("inset.pxl");
    std::fs::write(&input, source).unwrap();
    let out = dir.path().join("inset.png");
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(input)
        .args(["--strict", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let image = image::open(out).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(1, 1).0, [255, 0, 0, 255]);
    assert_eq!(image.get_pixel(2, 2).0, [0, 255, 0, 255]);
    assert_eq!(image.get_pixel(4, 4).0, [0, 255, 0, 255]);
}
#[test]
fn missing_sources_invalid_ranges_and_cycles_do_not_silently_succeed() {
    use pixelsrc::{models::RegionDef, structured::rasterize_regions};
    let mut validator = pixelsrc::validate::Validator::new();
    validator.validate_line(1,r##"{type:'sprite',name:'bad',palette:{a:'#ff0000'},regions:{a:{inset:'absent',from:3,to:1,connectivity:6}}}"##);
    assert!(validator.issues().iter().any(|i| i.message.contains("unknown token")));
    assert!(validator.issues().iter().any(|i| i.message.contains("connectivity")));
    let regions = indexmap::IndexMap::from([
        ("a".into(), RegionDef { inset: Some("b".into()), ..Default::default() }),
        ("b".into(), RegionDef { inset: Some("a".into()), ..Default::default() }),
    ]);
    let mut warnings = Vec::new();
    let result = rasterize_regions(&regions, 8, 8, &mut warnings);
    assert!(result.values().all(HashSet::is_empty));
    assert!(!warnings.is_empty());
}
