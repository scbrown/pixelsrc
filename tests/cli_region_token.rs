//! `token` names the palette color of a region, which leaves the name of the
//! region free.
use std::path::Path;
use std::process::{Command, Output};

const PALETTE: &str =
    r##"{type:"palette",name:"p",colors:{eye:"#0000ff",skin:"#ff0000",lit:"#00ff00"}}"##;
const FACE: &str = r##"{type:"sprite",name:"face",size:[6,3],palette:"p",regions:{
  skin:{rect:[0,0,6,3],z:0},
  left_eye:{token:"eye",rect:[1,1,1,1],z:1},
  right_eye:{token:"eye",from:"left_eye",transform:"translate(3, 0)",z:1}}}"##;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn project(sprites: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = format!("{PALETTE}\n{}\n", sprites.join("\n"));
    std::fs::write(dir.path().join("s.pxl"), source).unwrap();
    dir
}

fn pxl(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).current_dir(root).output().unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

/// Pixels (1, 1) and (4, 1), where the eyes are, and (0, 0).
fn colors(root: &Path, sprite: &str) -> [[u8; 4]; 3] {
    let args = ["render", "s.pxl", "--strict", "--sprite", sprite, "-o", "out.png"];
    let output = pxl(root, &args);
    assert!(output.status.success(), "{sprite}: {}", text(&output));
    let image = image::open(root.join("out.png")).unwrap().to_rgba8();
    [(1, 1), (4, 1), (0, 0)].map(|(x, y)| image.get_pixel(x, y).0)
}

#[test]
fn a_region_with_a_token_can_have_any_name() {
    let dir = project(&[
        FACE,
        r##"{type:"sprite",name:"patched",extends:"face",regions:{left_eye:{token:"lit",rect:[1,1,1,1],z:1}}}"##,
        r##"{type:"sprite",name:"one_eye",extends:"face",remove:["left_eye","right_eye"],regions:{x:{token:"eye",rect:[4,1,1,1],z:1}}}"##,
        r##"{type:"variant",name:"green_eyes",base:"face",palette:{eye:"#00ff00"}}"##,
        r##"{type:"variant",name:"lit_eyes",base:"face",tokens:{eye:"lit"}}"##,
    ]);
    assert_eq!(colors(dir.path(), "face"), [BLUE, BLUE, RED]);
    assert_eq!(colors(dir.path(), "patched"), [GREEN, BLUE, RED]);
    assert_eq!(colors(dir.path(), "one_eye"), [RED, BLUE, RED]);
    assert_eq!(colors(dir.path(), "green_eyes"), [GREEN, GREEN, RED]);
    assert_eq!(colors(dir.path(), "lit_eyes"), [GREEN, GREEN, RED]);
    let output = pxl(dir.path(), &["validate", "s.pxl", "--strict"]);
    assert!(output.status.success(), "{}", text(&output));
}

/// The token wins even if the name of the region is another palette token.
#[test]
fn a_token_wins_over_the_region_name() {
    let dir = project(&[
        r##"{type:"sprite",name:"s",size:[6,3],palette:"p",regions:{skin:{token:"eye",rect:[0,0,6,3]}}}"##,
    ]);
    assert_eq!(colors(dir.path(), "s"), [BLUE, BLUE, BLUE]);
    // `skin` and `lit` color nothing now.
    let output = pxl(dir.path(), &["validate", "s.pxl"]);
    assert!(text(&output).contains("never used by any region: lit, skin"), "{}", text(&output));
}

#[test]
fn an_unknown_token_is_reported_by_its_own_name() {
    let dir = project(&[&FACE.replace("token:\"eye\",rect", "token:\"eyes\",rect")]);
    for command in ["render", "validate"] {
        let mut args = vec![command, "s.pxl", "--strict"];
        if command == "render" {
            args.extend(["-o", "out.png"]);
        }
        let output = pxl(dir.path(), &args);
        assert!(!output.status.success(), "{command}");
        assert!(text(&output).contains("token eyes"), "{command}: {}", text(&output));
        assert!(!text(&output).contains("left_eye"), "{command}: {}", text(&output));
    }
}

#[test]
fn a_token_on_a_nested_region_has_no_effect_and_is_reported() {
    let dir = project(&[
        r##"{type:"sprite",name:"s",size:[6,3],palette:"p",regions:{skin:{union:[{token:"eye",rect:[0,0,6,3]}]}}}"##,
    ]);
    let output = pxl(dir.path(), &["validate", "s.pxl", "--strict"]);
    assert!(!output.status.success());
    assert!(text(&output).contains("token on a nested region"), "{}", text(&output));
}

#[test]
fn fmt_keeps_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let source = r##"{"type":"sprite","name":"s","size":[1,1],"palette":{"c":"#0000ff"},"regions":{"dot":{"token":"c","rect":[0,0,1,1]}}}"##;
    std::fs::write(dir.path().join("s.pxl"), source).unwrap();
    let output = pxl(dir.path(), &["fmt", "s.pxl"]);
    assert!(output.status.success(), "{}", text(&output));
    let formatted = std::fs::read_to_string(dir.path().join("s.pxl")).unwrap();
    assert!(formatted.contains(r#""token":"c""#), "{formatted}");
}

/// `pxl mask` works with palette tokens, so both eyes answer to `eye`.
#[test]
fn mask_shows_the_token() {
    let dir = project(&[FACE]);
    let args = ["mask", "s.pxl", "--sprite", "face", "--query", "eye", "--count"];
    let output = pxl(dir.path(), &args);
    assert!(text(&output).contains("2 pixels"), "{}", text(&output));
}

/// A swapped palette needs the tokens, not the names of the regions.
#[test]
fn a_palette_swap_asks_for_the_token() {
    let dir = project(&[
        r##"{type:"palette",name:"q",colors:{eye:"#00ff00",skin:"#ff0000",lit:"#ffffff"}}"##,
        FACE,
    ]);
    let args = ["render", "s.pxl", "--strict", "--palette", "p=q", "-o", "out.png"];
    let output = pxl(dir.path(), &args);
    assert!(output.status.success(), "{}", text(&output));
    let image = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(1, 1).0, GREEN);
}

/// A keyframe changes the region it names, not another one with the same token.
#[test]
fn keyframes_change_only_the_region_they_name() {
    let dir = project(&[
        FACE,
        r##"{type:"animation",name:"a",duration:200,timing_function:"steps(1)",keyframes:{
          "0%":{sprite:"face",regions:{left_eye:{opacity:1}}},
          "50%":{sprite:"face",regions:{left_eye:{token:"lit"},skin:{token:"eye"}}}}}"##,
    ]);
    let args = ["render", "s.pxl", "--spritesheet", "--animation", "a", "--fps", "10"];
    let output = pxl(dir.path(), &[&args[..], &["-o", "out.png"]].concat());
    assert!(output.status.success(), "{}", text(&output));
    let sheet = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    let last = sheet.width() - 6;
    let seen = [(1, 1), (4, 1), (0, 0)].map(|(x, y)| sheet.get_pixel(last + x, y).0);
    assert_eq!(seen, [GREEN, BLUE, BLUE]);
}

/// `pxl draw` takes tokens, so it must not recolor or use a region of another one.
#[test]
fn draw_paints_the_token_it_is_given() {
    let source = r##"{"type":"sprite","name":"s","size":[6,3],"palette":{"eye":"#0000ff","skin":"#ff0000"},"regions":{"skin":{"token":"eye","rect":[1,1,1,1]},"eye":{"token":"eye","rect":[4,1,1,1]}}}"##;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("s.pxl"), source).unwrap();
    for set in ["0,0={skin}", "0,2={skin}", "2,1={eye}"] {
        let output = pxl(dir.path(), &["draw", "s.pxl", "--sprite", "s", "--set", set]);
        assert!(output.status.success(), "{}", text(&output));
    }
    assert_eq!(colors(dir.path(), "s"), [BLUE, BLUE, RED]);
    let image = image::open(dir.path().join("out.png")).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(0, 2).0, RED);
    assert_eq!(image.get_pixel(2, 1).0, BLUE);
}
