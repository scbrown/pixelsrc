//! A region may name one that is written later, a circle of names is reported,
//! and `coverage: "center"` fills a polygon without a tip of one pixel.
use pixelsrc::models::RegionDef;
use pixelsrc::structured::{rasterize_regions, region_cycles, region_transform_errors};
use serde_json::json;
use std::collections::HashSet;
use std::process::{Command, Output};

type Pixels = HashSet<(i32, i32)>;

fn regions(value: serde_json::Value) -> indexmap::IndexMap<String, RegionDef> {
    serde_json::from_value(value).unwrap()
}

fn pxl(source: &str, args: &[&str]) -> (Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.pxl");
    std::fs::write(&input, source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
    command.args(args).arg(&input);
    if args[0] == "render" {
        command.arg("-o").arg(dir.path().join("out.png"));
    }
    (command.output().unwrap(), dir)
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn assert_strictly_valid(source: &str) {
    let (output, _dir) = pxl(source, &["validate", "--strict"]);
    assert!(output.status.success(), "{source}\n{}", text(&output));
}

/// Render one sprite or variant with `--strict`, after a strict validation.
fn picture(source: &str, name: &str) -> image::RgbaImage {
    assert_strictly_valid(source);
    let (output, dir) = pxl(source, &["render", "--strict", "--sprite", name]);
    assert!(output.status.success(), "{source}\n{}", text(&output));
    image::open(dir.path().join("out.png")).unwrap().to_rgba8()
}

const PALETTE: &str =
    r##"palette:{head:"#ff0000",body:"#0000ff",both:"#00ff00",outline:"#000000"}"##;
const HEAD: &str = "head:{circle:[7,5,3]}";
const BODY: &str = "body:{rect:[4,8,7,5]}";
const BOTH: &str = r#"both:{union:[{from:"head"},{from:"body"}],z:-1}"#;
const OUTLINE: &str = r#"outline:{"auto-outline":"both",z:-2}"#;

fn figure(order: &[&str]) -> String {
    format!(
        r#"{{type:"sprite",name:"figure",size:[16,16],{PALETTE},regions:{{{}}}}}"#,
        order.join(",")
    )
}

#[test]
fn an_outline_round_two_shapes_does_not_depend_on_the_order() {
    let expected = picture(&figure(&[HEAD, BODY, BOTH, OUTLINE]), "figure");
    assert_eq!(expected.get_pixel(3, 10).0, [0, 0, 0, 255]);
    for order in [
        [OUTLINE, BOTH, HEAD, BODY],
        [BOTH, OUTLINE, HEAD, BODY],
        [HEAD, OUTLINE, BOTH, BODY],
        [HEAD, BOTH, BODY, OUTLINE],
    ] {
        assert!(picture(&figure(&order), "figure") == expected, "{order:?}");
    }
}

#[test]
fn a_variant_and_a_derived_sprite_may_name_a_later_region_too() {
    let base = figure(&[OUTLINE, BOTH, HEAD, BODY]);
    let variant = r##"{type:"variant",name:"blue",base:"figure",palette:{head:"#0000fe"}}"##;
    let drawn = picture(&format!("{base}\n{variant}"), "blue");
    let mut expected = picture(&base, "figure");
    for pixel in expected.pixels_mut().filter(|p| p.0 == [255, 0, 0, 255]) {
        pixel.0 = [0, 0, 254, 255];
    }
    assert!(drawn == expected, "the variant differs in more than its color");

    // The sources are regions of the base sprite, with and without a size.
    let whole = picture(&base, "figure");
    for size in ["", "size:[16,16],"] {
        let plain = figure(&[HEAD, BODY]).replace("figure", "plain");
        let extends = format!(
            r#"{{type:"sprite",name:"figure",{size}extends:"plain",regions:{{{OUTLINE},{BOTH}}}}}"#
        );
        // Unused colors of the base are not what is tested here.
        let (output, dir) =
            pxl(&format!("{plain}\n{extends}"), &["render", "--strict", "--sprite", "figure"]);
        assert!(output.status.success(), "{}", text(&output));
        assert!(image::open(dir.path().join("out.png")).unwrap().to_rgba8() == whole, "{size}");
        let (output, _dir) = pxl(&format!("{plain}\n{extends}"), &["validate"]);
        assert!(output.status.success(), "{}", text(&output));
        assert!(!text(&output).contains("figure"), "{}", text(&output));
    }
}

#[test]
fn a_later_source_is_found_inside_compounds_and_chains() {
    let defs = regions(json!({
        "c": {"base": {"from": "b"}, "subtract": [{"from": "a"}]},
        "b": {"from": "a", "transform": "translate(1,0)"},
        "a": {"rect": [1, 1, 3, 2]}
    }));
    assert!(region_transform_errors(&defs).is_empty());
    let mut warnings = vec![];
    let pixels = rasterize_regions(&defs, 8, 8, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(pixels["c"], Pixels::from([(4, 1), (4, 2)]));
}

#[test]
fn the_written_order_still_decides_what_is_painted_on_top() {
    let palette = r##"palette:{a:"#ff0000",b:"#0000ff"}"##;
    let sprite = |body: &str| {
        format!(r#"{{type:"sprite",name:"s",size:[6,6],{palette},regions:{{{body}}}}}"#)
    };
    // A copy written first lies below its source, one written last above it,
    // exactly like an auto-shadow.
    for (copy, z) in [
        (r#"b:{from:"a",transform:"translate(1,1)"}"#, ""),
        (r#"b:{"auto-shadow":"a"}"#, ""),
        (r#"b:{from:"a",transform:"translate(1,1)"}"#, ",z:3"),
    ] {
        let copy = copy.replace('}', &format!("{z}}}"));
        let source = format!("a:{{rect:[1,1,3,3]{z}}}");
        let below = picture(&sprite(&format!("{copy},{source}")), "s");
        assert_eq!(below.get_pixel(2, 2).0, [255, 0, 0, 255], "{copy}");
        let above = picture(&sprite(&format!("{source},{copy}")), "s");
        assert_eq!(above.get_pixel(2, 2).0, [0, 0, 255, 255], "{copy}");
    }
}

#[test]
fn a_circle_of_names_is_reported_with_the_names() {
    let sprite = |body: &str| {
        format!(
            r##"{{type:"sprite",name:"s",size:[8,8],palette:{{a:"#ff0000",b:"#0000ff",c:"#00ff00"}},regions:{{{body}}}}}"##
        )
    };
    // Only `from`: nothing can be drawn, so this is an error.
    for (body, names) in [
        (r#"a:{from:"b"},b:{from:"c"},c:{from:"a"}"#, "a -> b -> c -> a"),
        (r#"c:{rect:[0,0,2,2]},a:{from:"b"},b:{union:[{from:"a"}]}"#, "a -> b -> a"),
        (r#"a:{rect:[0,0,2,2]},b:{rect:[0,0,1,1]},c:{from:"c"}"#, "c -> c"),
    ] {
        for command in ["render", "validate"] {
            let (output, _dir) = pxl(&sprite(body), &[command]);
            assert!(!output.status.success(), "{command} accepted {body}");
            assert!(text(&output).contains(names), "{command} {body}: {}", text(&output));
        }
    }
    // Any other circle was drawn before, so it stays a warning.
    let body =
        r#"c:{rect:[4,4,2,2]},b:{rect:[1,1,2,2],except:["a"]},a:{rect:[0,0,2,2],except:["b"]}"#;
    for command in ["render", "validate"] {
        let (output, _dir) = pxl(&sprite(body), &[command]);
        assert!(output.status.success(), "{command}: {}", text(&output));
        assert!(text(&output).contains("b -> a -> b"), "{command}: {}", text(&output));
        let (output, _dir) = pxl(&sprite(body), &[command, "--strict"]);
        assert!(!output.status.success(), "{command} --strict accepted a circle");
    }
}

#[test]
fn a_circle_through_the_base_of_an_extending_sprite_is_reported() {
    let source = r##"{type:"sprite",name:"base",size:[8,8],palette:{a:"#ff0000",b:"#0000ff"},regions:{a:{rect:[0,0,2,2]},b:{from:"a"}}}
{type:"sprite",name:"loop",extends:"base",regions:{a:{from:"b"}}}
{type:"sprite",name:"lost",extends:"base",regions:{b:{from:"nowhere"}}}"##;
    for args in [&["validate"][..], &["render", "--sprite", "loop"]] {
        let (output, _dir) = pxl(source, args);
        assert!(!output.status.success(), "{args:?}: {}", text(&output));
        assert!(text(&output).contains("a -> b -> a"), "{args:?}: {}", text(&output));
    }
    for args in [&["validate"][..], &["render", "--sprite", "lost"]] {
        let (output, _dir) = pxl(source, args);
        assert!(!output.status.success(), "{args:?}: {}", text(&output));
        assert!(text(&output).contains("nowhere"), "{args:?}: {}", text(&output));
    }
}

#[test]
fn separate_circles_are_found_once_each() {
    let defs = regions(json!({
        "x": {"auto-outline": "a"},
        "b": {"from": "a"},
        "a": {"rect": [0, 0, 2, 2], "except": ["b"]},
        "d": {"rect": [0, 0, 2, 2], "except": ["d"]},
        "free": {"from": "x"}
    }));
    assert_eq!(region_cycles(&defs), vec![vec!["b", "a"], vec!["d"]]);
    assert!(region_cycles(&regions(json!({"b": {"from": "a"}, "a": {"rect": [0, 0, 1, 1]}})))
        .is_empty());
}

fn polygon(points: &[[u32; 2]], coverage: Option<&str>) -> Pixels {
    let mut body = json!({ "polygon": points });
    if let Some(coverage) = coverage {
        body["coverage"] = json!(coverage);
    }
    let mut warnings = vec![];
    let mut drawn = rasterize_regions(&regions(json!({ "p": body })), 32, 32, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    drawn.remove("p").unwrap()
}

/// The pixels as rows of text, over the box of the points.
fn rows(pixels: &Pixels, width: i32, height: i32) -> Vec<String> {
    (0..height)
        .map(|y| (0..width).map(|x| if pixels.contains(&(x, y)) { '#' } else { '.' }).collect())
        .collect()
}

const ROOF: [[u32; 2]; 3] = [[8, 0], [16, 4], [0, 4]];

#[test]
fn center_coverage_draws_a_roof_without_a_spike() {
    assert_eq!(
        rows(&polygon(&ROOF, Some("center")), 17, 5),
        [
            ".......##........",
            ".....######......",
            "...##########....",
            ".##############..",
            ".................",
        ]
    );
}

#[test]
fn the_default_coverage_keeps_its_pixels() {
    let expected = [
        "........#........",
        "......#####......",
        "....#########....",
        "..#############..",
        "#################",
    ];
    assert_eq!(rows(&polygon(&ROOF, None), 17, 5), expected);
    assert_eq!(rows(&polygon(&ROOF, Some("corners")), 17, 5), expected);
}

/// Even-odd at the pixel centre `(x + 1/2, y + 1/2)`; a centre on an edge is in.
fn reference(points: &[[u32; 2]], size: i32) -> Pixels {
    let points: Vec<(i64, i64)> =
        points.iter().map(|p| (2 * i64::from(p[0]), 2 * i64::from(p[1]))).collect();
    let mut pixels = Pixels::new();
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (2 * i64::from(x) + 1, 2 * i64::from(y) + 1);
            let (mut inside, mut on_edge) = (false, false);
            for (i, &(ax, ay)) in points.iter().enumerate() {
                let (bx, by) = points[(i + 1) % points.len()];
                if (ay > py) == (by > py) {
                    continue;
                }
                let side = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
                on_edge |= side == 0;
                inside ^= (side > 0) == (by > ay);
            }
            if inside || on_edge {
                pixels.insert((x, y));
            }
        }
    }
    pixels
}

#[test]
fn center_coverage_matches_a_plain_reference_in_both_windings() {
    // A small fixed generator: the same polygons on every run.
    let mut state = 7_u32;
    let mut next = || {
        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (state >> 16) % 20
    };
    for count in (3..=7).cycle().take(500) {
        let mut points: Vec<[u32; 2]> = (0..count).map(|_| [next(), next()]).collect();
        let drawn = polygon(&points, Some("center"));
        assert_eq!(drawn, reference(&points, 24), "{points:?}");
        points.reverse();
        assert_eq!(polygon(&points, Some("center")), drawn, "winding of {points:?}");
        let mirrored: Vec<[u32; 2]> = points.iter().map(|p| [20 - p[0], p[1]]).collect();
        let flipped: Pixels = drawn.iter().map(|&(x, y)| (19 - x, y)).collect();
        assert_eq!(polygon(&mirrored, Some("center")), flipped, "mirror of {points:?}");
    }
}

#[test]
fn center_coverage_of_a_square_is_the_rect_of_that_size() {
    let square = polygon(&[[2, 3], [10, 3], [10, 8], [2, 8]], Some("center"));
    let mut warnings = vec![];
    let rect =
        rasterize_regions(&regions(json!({"r": {"rect": [2, 3, 8, 5]}})), 32, 32, &mut warnings);
    assert_eq!(square, rect["r"]);
}

#[test]
fn coverage_works_in_a_compound_and_is_reported_elsewhere() {
    let sprite = |body: &str| {
        format!(
            r##"{{type:"sprite",name:"s",size:[17,5],palette:{{a:"#ff0000"}},regions:{{a:{{{body}}}}}}}"##
        )
    };
    let image = picture(
        &sprite(r#"union:[{polygon:"8,0 16,4 0,4",coverage:"center"},{points:[[0,0]]}]"#),
        "s",
    );
    let drawn: Vec<u32> = (0..17).filter(|&x| image.get_pixel(x, 0)[3] != 0).collect();
    assert_eq!(drawn, [0, 7, 8]);
    for command in ["render", "validate"] {
        let ignored = sprite(r#"rect:[0,0,4,4],coverage:"center""#);
        let (output, _dir) = pxl(&ignored, &[command]);
        assert!(output.status.success() && text(&output).contains("coverage"), "{command}");
        let (output, _dir) = pxl(&ignored, &[command, "--strict"]);
        assert!(!output.status.success(), "{command} --strict accepted coverage on a rect");
    }
}

#[test]
fn fmt_keeps_the_coverage() {
    for coverage in ["center", "corners"] {
        let source = format!(
            r##"{{"type":"sprite","name":"s","size":[17,5],"palette":{{"a":"#ff0000"}},"regions":{{"a":{{"polygon":[[8,0],[16,4],[0,4]],"coverage":"{coverage}"}}}}}}"##
        );
        let (output, dir) = pxl(&source, &["fmt"]);
        assert!(output.status.success(), "{}", text(&output));
        let formatted = std::fs::read_to_string(dir.path().join("input.pxl")).unwrap();
        assert!(formatted.contains("coverage") && formatted.contains(coverage), "{formatted}");
    }
}
