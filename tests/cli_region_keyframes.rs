//! Keyframes that animate regions inside one sprite, through the real CLI.
use std::process::Command;

const INPUT: &str = include_str!("fixtures/valid/region_keyframes.pxl");
const JAW: [u8; 3] = [0x80, 0x80, 0x80];
const SOCKET: [u8; 3] = [0x20, 0x20, 0x20];

fn run(text: &str, args: &[&str]) -> (std::process::Output, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("region.pxl");
    std::fs::write(&input, text).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .arg(input)
        .args(args)
        .arg("-o")
        .arg(dir.path().join("out.png"))
        .output()
        .unwrap();
    (output, dir)
}

fn sheet(text: &str) -> image::RgbaImage {
    let (result, dir) = run(text, &["--spritesheet", "--animation", "laugh", "--fps", "10"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    image::open(dir.path().join("out.png")).unwrap().to_rgba8()
}

fn rows(sheet: &image::RgbaImage, frame: u32, rgb: [u8; 3]) -> Vec<u32> {
    let mut rows: Vec<u32> = (0..8)
        .filter(|&y| (0..8).any(|x| sheet.get_pixel(frame * 8 + x, y).0[..3] == rgb))
        .collect();
    rows.dedup();
    rows
}

fn animation(keyframes: &str) -> String {
    let head = INPUT.split("{type: \"animation\"").next().unwrap();
    format!("{head}{{type:'animation',name:'laugh',duration:'400ms',keyframes:{{{keyframes}}}}}\n")
}

fn messages(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn region_translate_and_token_animate_one_part_of_the_sprite() {
    let sheet = sheet(INPUT);
    assert_eq!(sheet.dimensions(), (32, 8));
    // steps(2) samples the halfway points at 0.5px, which round to 1.
    let jaw: Vec<_> = (0..4).map(|f| rows(&sheet, f, JAW)).collect();
    assert_eq!(jaw, [vec![4, 5], vec![5, 6], vec![5, 6], vec![5, 6]]);
    // The token is discrete: it holds from the 50% keyframe.
    let eye: Vec<_> = (0..4).map(|f| sheet.get_pixel(f * 8 + 2, 1).0).collect();
    assert_eq!(eye, [[0, 0, 0, 255], [0, 0, 0, 255], [255, 0, 0, 255], [255, 0, 0, 255]]);
    // The head never moves.
    for f in 0..4 {
        assert_eq!(sheet.get_pixel(f * 8 + 1, 0).0, [0xC0, 0xC0, 0xC0, 255]);
    }
}

#[test]
fn dependent_regions_re_resolve_against_the_posed_region() {
    let sheet = sheet(INPUT);
    // The socket is `except: ["jaw"]`: where the jaw rested, the socket shows
    // once the jaw has moved down.
    assert_eq!(sheet.get_pixel(2, 4).0[..3], JAW);
    for f in 1..4 {
        assert_eq!(sheet.get_pixel(f * 8 + 2, 4).0[..3], SOCKET, "frame {f}");
    }
}

#[test]
fn region_opacity_interpolates_and_transform_holds() {
    let text = animation(
        "'0%':{sprite:'face',regions:{eye:{opacity:1}}},\
         '100%':{regions:{eye:{opacity:0},jaw:{transform:'flip-y'}}}",
    );
    let sheet = sheet(&text);
    let alpha: Vec<u8> = (0..4).map(|f| sheet.get_pixel(f * 8 + 2, 1).0[3]).collect();
    assert_eq!(alpha, [255, 191, 128, 64]);
    // A discrete transform set only at 100% never shows before the end.
    for f in 0..4 {
        assert_eq!(rows(&sheet, f, JAW), [4, 5]);
    }
}

#[test]
fn animation_without_region_keyframes_renders_as_before() {
    let text = animation("'0%':{sprite:'face'},'100%':{offset:[0,0]}");
    let sheet = sheet(&text);
    for f in 0..4 {
        assert_eq!(rows(&sheet, f, JAW), [4, 5]);
        assert_eq!(sheet.get_pixel(f * 8 + 2, 1).0, [0, 0, 0, 255]);
    }
}

#[test]
fn unknown_region_or_token_names_it() {
    for (keys, diagnostic) in [
        (
            "'0%':{sprite:'face',regions:{nose:{translate:[1,0]}}}",
            "region 'nose' is not a region of sprite 'face'",
        ),
        ("'0%':{sprite:'face',regions:{eye:{token:'gold'}}}", "token 'gold' is not in the palette"),
    ] {
        let (result, _) = run(&animation(keys), &["--gif", "--animation", "laugh"]);
        assert!(!result.status.success());
        assert!(messages(&result).contains(diagnostic), "{}", messages(&result));
    }
}

#[test]
fn invalid_region_values_are_diagnosed_by_validate_and_render() {
    for (keys, diagnostic) in [
        ("'0%':{sprite:'face',regions:{eye:{opacity:2}}}", "region 'eye' opacity"),
        (
            "'0%':{sprite:'face',regions:{jaw:{transform:'rotate(45deg)'}}}",
            "region 'jaw' transform",
        ),
    ] {
        let text = animation(keys);
        let (result, dir) = run(&text, &["--gif", "--animation", "laugh"]);
        assert!(!result.status.success(), "{keys}");
        assert!(messages(&result).contains(diagnostic), "{}", messages(&result));
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("validate")
            .arg(dir.path().join("region.pxl"))
            .output()
            .unwrap();
        assert!(messages(&result).contains(diagnostic), "{}", messages(&result));
    }
}

#[test]
fn unknown_region_property_is_never_silently_ignored() {
    // Before region keyframes, an unrecognized key inside a keyframe was
    // dropped without a word. A misspelled region property must fail.
    let text = animation("'0%':{sprite:'face',regions:{jaw:{wobble:1}}}");
    let (result, dir) = run(&text, &["--gif", "--animation", "laugh"]);
    assert!(!result.status.success());
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("validate")
        .arg(dir.path().join("region.pxl"))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(messages(&result).contains("ERROR"), "{}", messages(&result));
}
