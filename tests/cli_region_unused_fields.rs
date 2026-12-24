//! `auto-outline` takes a `connectivity`, and a region field that is unknown or
//! has no effect is a warning, or an error with `--strict`.
use std::collections::HashSet;
use std::process::{Command, Output};

const OUTLINE: [u8; 4] = [0, 0, 0, 255];

fn sprite(regions: &str) -> String {
    format!(
        r##"{{type:"sprite",name:"s",size:[9,9],palette:{{a:"#ff0000",o:"#000000"}},regions:{{{regions}}}}}"##
    )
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

/// Pixels of the outline region, rendered leniently, with everything printed.
fn outline(regions: &str) -> (HashSet<(u32, u32)>, String) {
    let (output, dir) = pxl(&sprite(regions), &["render"]);
    assert!(output.status.success(), "{}", text(&output));
    let image = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    let pixels =
        image.enumerate_pixels().filter(|(_, _, p)| p.0 == OUTLINE).map(|(x, y, _)| (x, y));
    (pixels.collect(), text(&output))
}

/// Lenient runs warn with `expected`; strict runs fail with it.
fn assert_reported(regions: &str, expected: &str) {
    let source = sprite(regions);
    for command in ["render", "validate"] {
        let (output, _dir) = pxl(&source, &[command]);
        assert!(output.status.success(), "{command} {regions}: {}", text(&output));
        assert!(text(&output).contains(expected), "{command} {regions}: {}", text(&output));
        let (output, _dir) = pxl(&source, &[command, "--strict"]);
        assert!(!output.status.success(), "{command} --strict accepted {regions}");
        assert!(text(&output).contains(expected), "{command} {regions}: {}", text(&output));
    }
}

fn assert_strictly_clean(regions: &str) {
    let source = sprite(regions);
    for command in ["render", "validate"] {
        let (output, _dir) = pxl(&source, &[command, "--strict"]);
        assert!(output.status.success(), "{command} {regions}: {}", text(&output));
    }
}

#[test]
fn outline_connectivity_4_leaves_the_corners_of_a_rect_open() {
    let ring: HashSet<_> = (1..6)
        .flat_map(|x| (1..6).map(move |y| (x, y)))
        .filter(|&(x, y)| x == 1 || x == 5 || y == 1 || y == 5)
        .collect();
    let (default, _) = outline(r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a"}"#);
    assert_eq!(default, ring, "the default stays a full 5x5 ring");
    let (eight, _) = outline(r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a",connectivity:8}"#);
    assert_eq!(eight, ring);

    let four = r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a",connectivity:4}"#;
    let corners = HashSet::from([(1, 1), (5, 1), (1, 5), (5, 5)]);
    assert_eq!(outline(four).0, &ring - &corners);
    assert_strictly_clean(four);
}

#[test]
fn outline_connectivity_changes_a_circle_and_follows_thickness() {
    let (eight, _) = outline(r#"a:{circle:[4,4,2]},o:{"auto-outline":"a"}"#);
    let (four, _) = outline(r#"a:{circle:[4,4,2]},o:{"auto-outline":"a",connectivity:4}"#);
    assert!(four.is_subset(&eight) && four.len() < eight.len());

    // Two 4-connected steps from one pixel reach every pixel at distance 1 or 2.
    let (thick, _) =
        outline(r#"a:{points:[[4,4]]},o:{"auto-outline":"a",connectivity:4,thickness:2}"#);
    let diamond: HashSet<_> = (0..9u32)
        .flat_map(|x| (0..9u32).map(move |y| (x, y)))
        .filter(|&(x, y)| (1..=2).contains(&(x.abs_diff(4) + y.abs_diff(4))))
        .collect();
    assert_eq!(thick, diamond);
}

#[test]
fn unusable_outline_connectivity_is_reported_and_draws_the_default() {
    let bad = r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a",connectivity:6}"#;
    assert_reported(bad, "connectivity other than 4 or 8");
    assert_eq!(outline(bad).0, outline(r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a"}"#).0);
}

#[test]
fn outline_on_a_joining_edge_passes_strict_when_limited_to_the_canvas() {
    let outside = r#"a:{rect:[0,3,9,3]},o:{"auto-outline":"a"}"#;
    let (output, _dir) = pxl(&sprite(outside), &["validate", "--strict"]);
    assert!(!output.status.success() && text(&output).contains("outside the 9x9 canvas"));
    let limited = r#"a:{rect:[0,3,9,3]},o:{"auto-outline":"a",x:[0,8]}"#;
    assert_strictly_clean(limited);
    assert_eq!(outline(limited).0, outline(outside).0);
}

#[test]
fn unknown_fields_are_reported() {
    let outline = r#"o:{"auto-outline":"a"}"#;
    for (region, field) in [
        ("a:{rect:[2,2,3,3],colour:'red'}", "colour"),
        ("a:{rect:[2,2,3,3],symetric:'x'}", "symetric"),
        ("a:{union:[{rect:[2,2,3,3],nested_typo:null}]}", "nested_typo"),
        ("a:{base:{rect:[2,2,3,3],base_typo:1}}", "base_typo"),
        ("a:{points:[[4,4]],jitter:{x:[0,0],position:1}}", "jitter.position"),
    ] {
        assert_reported(&format!("{region},{outline}"), field);
    }
}

#[test]
fn known_fields_without_effect_are_reported() {
    let outline = r#"o:{"auto-outline":"a"}"#;
    for (region, field) in [
        ("rect:[2,2,3,3],connectivity:4", "connectivity"),
        ("rect:[2,2,3,3],thickness:2", "thickness"),
        ("path:'M2 2 L6 2 L6 6 Z',thickness:2", "thickness"),
        ("circle:[4,4,2],round:1", "round"),
        ("polygon:[[2,2],[6,2],[4,6]],'fill-rule':'evenodd'", "fill-rule"),
        ("rect:[2,2,3,3],offset:[1,1]", "offset"),
        ("rect:[2,2,3,3],origin:[1,1]", "origin"),
        ("rect:[2,2,3,3],from:1", "numeric from without inset"),
        ("rect:[2,2,3,3],to:1", "to"),
        ("rect:[2,2,3,3],seed:7", "numeric seed without jitter"),
        ("rect:[2,2,3,3],seed:[3,3]", "[x, y] seed without fill"),
        ("rect:[2,2,3,3],jitter:{}", "jitter without x or y"),
        ("rect:[2,2,3,3],symmetric:'z'", "symmetric other than x, y or xy"),
        ("rect:[2,2,3,3],antialias:{preserve:true}", "antialias"),
        ("rect:[2,2,3,3],circle:[4,4,2]", "circle alongside rect"),
        ("union:[{rect:[2,2,3,3],z:3}]", "z on a nested region"),
        ("union:[{rect:[2,2,3,3],within:'o'}]", "within on a nested region"),
    ] {
        assert_reported(&format!("a:{{{region}}},{outline}"), field);
    }
}

#[test]
fn fields_that_apply_stay_clean() {
    let outline = r#"o:{"auto-outline":"a"}"#;
    for region in [
        "line:[[2,2],[5,5]],thickness:2",
        "stroke:[2,2,4,4],thickness:1,round:1",
        "path:'M2 2 L6 2',thickness:2",
        "path:'M2 2 L6 2 L6 6 Z','fill-rule':'evenodd'",
        "rect:[2,2,3,3],jitter:{x:[0,1]},seed:7",
        "rect:[2,2,1,1],repeat:[2,2],spacing:[1,1],'offset-alternate':true",
        "union:[{rect:[2,2,3,3]},{circle:[4,4,2]}],symmetric:'xy',z:2,role:'fill'",
    ] {
        assert_strictly_clean(&format!("a:{{{region}}},{outline}"));
    }
    for region in ["'auto-shadow':'a',offset:[2,1]", "from:'a',origin:[1,1]"] {
        assert_strictly_clean(&format!("a:{{rect:[2,2,3,3]}},o:{{{region}}}"));
    }
    assert_strictly_clean("a:{rect:[2,2,5,5]},o:{inset:'a',from:1,to:2,connectivity:4,z:1}");
}

#[test]
fn an_extending_sprite_without_a_size_is_checked_too() {
    let source = sprite(r#"a:{rect:[2,2,3,3]},o:{"auto-outline":"a"}"#)
        + "\n"
        + r#"{type:"sprite",name:"t",extends:"s",regions:{a:{rect:[2,2,4,4],colour:1}}}"#;
    let (output, _dir) = pxl(&source, &["validate", "--strict"]);
    assert!(!output.status.success() && text(&output).contains("colour"), "{}", text(&output));
}

#[test]
fn fmt_keeps_unknown_fields() {
    let source = r##"{"type":"sprite","name":"s","size":[9,9],"palette":{"a":"#ff0000"},"regions":{"a":{"rect":[2,2,3,3],"colour":"red"}}}"##;
    let (output, _dir) = pxl(source, &["fmt", "--stdout"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("colour"), "{}", text(&output));
}

#[test]
fn within_and_adjacent_to_are_checked_by_the_validator() {
    let check = |regions: &str| {
        let (output, _dir) = pxl(&sprite(regions), &["validate", "--strict"]);
        (output.status.success(), text(&output))
    };
    for clean in [
        "a:{stroke:[2,2,5,5]},o:{points:[[4,4]],within:'a'}",
        "a:{rect:[2,2,2,2]},o:{points:[[4,4]],'adjacent-to':'a'}",
    ] {
        let (ok, output) = check(clean);
        assert!(ok, "{clean}: {output}");
    }
    for (bad, message) in [
        ("a:{rect:[2,2,2,2]},o:{points:[[2,2],[4,4]],within:'a'}", "Region o is not within a"),
        ("a:{rect:[2,2,2,2]},o:{points:[[5,5]],'adjacent-to':'a'}", "o is not adjacent-to a"),
        ("a:{rect:[2,2,2,2]},o:{points:[[5,5]],within:'b'}", "within unknown region b"),
        ("a:{rect:[2,2,2,2]},o:{points:[[5,5]],'adjacent-to':'b'}", "unknown region b"),
    ] {
        let (ok, output) = check(bad);
        assert!(!ok && output.contains(message), "{bad}: {output}");
    }
}
