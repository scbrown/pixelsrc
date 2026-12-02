use super::*;

fn pixels(path: &str) -> std::collections::HashSet<(i32, i32)> {
    rasterize_subpaths(&parse_subpaths(path).unwrap(), false, 1, 16, 16)
}

macro_rules! example {
    ($name:ident, $path:literal, $count:literal) => {
        #[test]
        fn $name() {
            let output = pixels($path);
            assert_eq!(output.len(), $count);
            assert_eq!(output, pixels($path));
        }
    };
}
example!(curve, "M2,13 C2,2 13,2 13,13 Z", 91);
example!(quad, "M2,13 Q8,0 13,13 Z", 61);
example!(arc, "M2,8 A6,6 0 0 1 14,8 Z", 79);
example!(implicit, "M2 2 13 2 13 13 2 13z", 144);
example!(negnum, "M10,10l-5-5h5z", 21);
example!(twosub, "M1,1 L6,1 L6,6 L1,6 Z M9,9 L14,9 L14,14 L9,14 Z", 72);

#[test]
fn compact_numbers_and_repeats() {
    assert_eq!(
        parse_path("M.5.5 1e1-2E+0 +3+4").unwrap(),
        vec![[0.5, 0.5], [10.0, -2.0], [3.0, 4.0]]
    );
    assert_eq!(
        parse_path("M0 0h2 3v4-2").unwrap(),
        vec![[0.0, 0.0], [2.0, 0.0], [5.0, 0.0], [5.0, 4.0], [5.0, 2.0]]
    );
    for bad in [
        "M0 0!",
        "M,0 0",
        "M0 0,",
        "M0 0 L,2 2",
        "M0 0 L2,,2",
        "M0 0 L1e 2",
        "M0 0 A2 2 0 2 0 4 4",
        "M0 0 Z1 2",
        "M0 0 L1",
        "M0 0 L1e999 2",
    ] {
        assert!(parse_subpaths(bad).is_err(), "{bad}");
    }
}

#[test]
fn smooth_controls_and_relative_curves() {
    for (short, expanded) in [
        ("M0 8q2-4 4 0t4 0", "M0 8Q2 4 4 8Q6 12 8 8"),
        ("M0 8c1-4 3-4 4 0s3 4 4 0", "M0 8C1 4 3 4 4 8C5 12 7 12 8 8"),
        ("M0 8Q2 4 4 8S7 12 8 8", "M0 8Q2 4 4 8C4 8 7 12 8 8"),
        ("M0 8C1 4 3 4 4 8T8 8", "M0 8C1 4 3 4 4 8Q4 8 8 8"),
        ("M2 8a6 6 0 0112 0Z", "M2 8A6 6 0 0 1 14 8Z"),
        ("M1 1l2 0z m4 4l2 0", "M1 1L3 1Z M5 5L7 5"),
    ] {
        assert_eq!(parse_subpaths(short).unwrap(), parse_subpaths(expanded).unwrap());
    }
}

#[test]
fn winding_rules_and_open_strokes() {
    let same = parse_subpaths("M1 1H14V14H1Z M4 4H11V11H4Z").unwrap();
    assert!(rasterize_subpaths(&same, false, 1, 16, 16).contains(&(7, 7)));
    assert!(!rasterize_subpaths(&same, true, 1, 16, 16).contains(&(7, 7)));
    let opposite = parse_subpaths("M1 1H14V14H1Z M4 4V11H11V4Z").unwrap();
    assert!(!rasterize_subpaths(&opposite, false, 1, 16, 16).contains(&(7, 7)));
    let open = parse_subpaths("M2 2H6").unwrap();
    assert_eq!(rasterize_subpaths(&open, false, 1, 16, 16).len(), 5);
    assert_eq!(rasterize_subpaths(&open, false, 3, 16, 16).len(), 21);
    assert!(rasterize_subpaths(&open, false, 0, 16, 16).is_empty());
}

#[test]
fn test_parse_path_rectangle() {
    let vertices = parse_path("M0,0 L5,0 L5,5 L0,5 Z").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]]);
}

#[test]
fn test_parse_path_triangle() {
    let vertices = parse_path("M0,0 L10,0 L5,10 Z").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [10.0, 0.0], [5.0, 10.0]]);
}

#[test]
fn test_parse_path_relative_lineto() {
    let vertices = parse_path("M0,0 l10,0 l0,10 l-10,0 Z").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]);
}

#[test]
fn test_parse_path_horizontal_vertical() {
    let vertices = parse_path("M0,0 H5 V5 H0 V0").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0], [0.0, 0.0]]);
}

#[test]
fn test_parse_path_relative_horizontal_vertical() {
    let vertices = parse_path("M0,0 h5 v5 h-5 v-5").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0], [0.0, 0.0]]);
}

#[test]
fn test_parse_path_relative_moveto() {
    let vertices = parse_path("M10,10 m5,5 L20,20").unwrap();
    assert_eq!(vertices, vec![[10.0, 10.0], [15.0, 15.0], [20.0, 20.0]]);
}

#[test]
fn test_parse_path_first_moveto_relative_treated_absolute() {
    let vertices = parse_path("m5,5 L10,10").unwrap();
    assert_eq!(vertices, vec![[5.0, 5.0], [10.0, 10.0]]);
}

#[test]
fn test_parse_path_decimal_coordinates() {
    let vertices = parse_path("M0.5,0.5 L5.5,0.5 L5.5,5.5 Z").unwrap();
    assert_eq!(vertices, vec![[0.5, 0.5], [5.5, 0.5], [5.5, 5.5]]);
}

#[test]
fn test_parse_path_negative_coordinates() {
    let vertices = parse_path("M0,0 L-5,0 L-5,-5 Z").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [-5.0, 0.0], [-5.0, -5.0]]);
}

#[test]
fn test_parse_path_empty() {
    let result = parse_path("");
    assert!(matches!(result, Err(PathError::Empty)));
}

#[test]
fn test_parse_path_missing_moveto() {
    let result = parse_path("L10,10");
    assert!(matches!(result, Err(PathError::MissingMoveto)));
}

#[test]
fn test_parse_path_unknown_command() {
    let result = parse_path("M0,0 X10,10");
    assert!(matches!(result, Err(PathError::UnknownCommand('X'))));
}

#[test]
fn test_parse_path_not_enough_coordinates() {
    let result = parse_path("M0,0 L5");
    assert!(result.is_err());
}

#[test]
fn test_parse_path_invalid_number() {
    let result = parse_path("M0,0 Labc,5");
    assert!(result.is_err());
}

#[test]
fn test_parse_path_whitespace_variations() {
    // Test various whitespace formats
    let v1 = parse_path("M0,0 L5,0 L5,5 Z").unwrap();
    let v2 = parse_path("M0 0 L5 0 L5 5 Z").unwrap();
    let v3 = parse_path("M 0 , 0 L 5 , 0 L 5 , 5 Z").unwrap();
    assert_eq!(v1, v2);
    assert_eq!(v1, v3);
}

#[test]
fn test_parse_path_lowercase_z() {
    let vertices = parse_path("M0,0 L5,0 L5,5 z").unwrap();
    assert_eq!(vertices, vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]]);
}
#[test]
fn region_paths_use_subpaths_and_thickness() {
    use crate::models::RegionDef;
    let region: RegionDef = serde_json::from_str(r#"{"path":"M2 2H6","thickness":3}"#).unwrap();
    let mut warnings = Vec::new();
    let output =
        crate::structured::rasterize_region(&region, &Default::default(), 16, 16, &mut warnings);
    assert_eq!(output.len(), 21);
    assert!(warnings.is_empty());
    let region: RegionDef =
        serde_json::from_str(r#"{"path":"M1 1H14V14H1Z M4 4H11V11H4Z","fill-rule":"evenodd"}"#)
            .unwrap();
    let output =
        crate::structured::rasterize_region(&region, &Default::default(), 16, 16, &mut warnings);
    assert!(!output.contains(&(7, 7)));
}

#[test]
fn straight_closed_regions_match_legacy_polygon_pixels() {
    use crate::models::RegionDef;
    for path in [
        "M2 2L13 6L5 13Z",
        "m2 2 11 4-8 7z",
        "M2 2H13V6L5 13h-3v-11z",
        "M-2.5 2.5 13.5 6.5 5.5 13.5z",
        "M2e0 2E0 13 6 5 13z",
    ] {
        let vertices = parse_path(path).unwrap();
        let polygon: RegionDef =
            serde_json::from_value(serde_json::json!({"polygon": vertices})).unwrap();
        for fill_rule in ["nonzero", "evenodd"] {
            let region: RegionDef =
                serde_json::from_value(serde_json::json!({"path": path, "fill-rule": fill_rule}))
                    .unwrap();
            let mut warnings = Vec::new();
            let expected = crate::structured::rasterize_region(
                &polygon,
                &Default::default(),
                16,
                16,
                &mut warnings,
            );
            let actual = crate::structured::rasterize_region(
                &region,
                &Default::default(),
                16,
                16,
                &mut warnings,
            );
            assert_eq!(actual, expected, "{path} ({fill_rule})");
            assert!(warnings.is_empty());
        }
    }
}

#[test]
fn curved_closed_regions_keep_the_flattened_filler() {
    use crate::models::RegionDef;
    for path in ["M2 2C2 2 13 6 13 6L5 13Z", "M2 2Q2 2 13 6L5 13Z", "M2 2A0 5 0 0 1 13 6L5 13Z"] {
        let region: RegionDef = serde_json::from_value(serde_json::json!({"path": path})).unwrap();
        let actual = crate::structured::rasterize_region(
            &region,
            &Default::default(),
            16,
            16,
            &mut Vec::new(),
        );
        assert_eq!(actual, pixels(path), "{path}");
    }
}

#[test]
fn drawing_after_close_starts_at_closed_origin() {
    assert_eq!(
        parse_subpaths("M1 1H5V5Z L8 1").unwrap(),
        parse_subpaths("M1 1H5V5Z M1 1L8 1").unwrap()
    );
}

#[test]
fn arc_degeneracies_and_sweep() {
    assert_eq!(parse_path("M1 1A0 5 0 0 1 8 8").unwrap(), vec![[1., 1.], [8., 8.]]);
    assert_eq!(parse_path("M1 1A5 5 0 1 1 1 1").unwrap(), vec![[1., 1.]]);
    assert_ne!(pixels("M2 8A6 6 0 0 0 14 8Z"), pixels("M2 8A6 6 0 0 1 14 8Z"));
    for flags in ["0 0", "0 1", "1 0", "1 1"] {
        let path = format!("M2 8A3 5 45 {flags} 14 8Z");
        let vertices = parse_path(&path).unwrap();
        assert_eq!(*vertices.last().unwrap(), [14., 8.]);
        assert_eq!(vertices, parse_path(&path).unwrap());
    }
}
