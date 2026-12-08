//! `pxl import` of Aseprite files: flattened frames, animations and refusals.
//!
//! The fixtures and their expected frames are written by
//! `tests/fixtures/aseprite/make_fixtures.py`.
use std::{fs, path::Path, process::Command};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/aseprite");

fn pxl(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).current_dir(dir).output().unwrap()
}

fn import(dir: &Path, fixture: &str) -> String {
    let source = Path::new(FIXTURES).join(fixture);
    let output = pxl(dir, &["import", source.to_str().unwrap(), "-o", "out.pxl"]);
    assert!(output.status.success(), "{output:?}");
    fs::read_to_string(dir.join("out.pxl")).unwrap()
}

/// Pixels with fully transparent ones normalized, so only visible color counts.
fn pixels(path: &Path) -> (u32, u32, Vec<[u8; 4]>) {
    let image = image::open(path).unwrap().to_rgba8();
    let px = image.pixels().map(|p| if p.0[3] == 0 { [0; 4] } else { p.0 }).collect();
    (image.width(), image.height(), px)
}

fn assert_renders_as(dir: &Path, sprite: &str, expected: &str) {
    let png = format!("{sprite}.png");
    let output = pxl(dir, &["render", "out.pxl", "--sprite", sprite, "-o", &png]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(pixels(&dir.join(&png)), pixels(&Path::new(FIXTURES).join(expected)), "{sprite}");
}

#[test]
fn imports_two_frame_file_to_matching_sprites_and_animations() {
    let dir = tempfile::tempdir().unwrap();
    let text = import(dir.path(), "newt.aseprite");

    let strict = pxl(dir.path(), &["validate", "--strict", "out.pxl"]);
    assert!(strict.status.success(), "{}", String::from_utf8_lossy(&strict.stdout));

    // Flattened frames: the hidden red layer is absent and the linked body cel
    // keeps its position on frame 2.
    assert_renders_as(dir.path(), "newt_0", "newt_0.png");
    assert_renders_as(dir.path(), "newt_1", "newt_1.png");

    let lines: Vec<serde_json::Value> =
        text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let animation = |name: &str| {
        lines.iter().find(|l| l["type"] == "animation" && l["name"] == name).cloned().unwrap()
    };
    assert_eq!(animation("newt")["frames"], serde_json::json!(["newt_0", "newt_1"]));
    assert_eq!(animation("newt")["frame_durations"], serde_json::json!([100, 200]));
    assert_eq!(animation("newt_blink")["frames"], serde_json::json!(["newt_0", "newt_1"]));

    // The animation renders.
    let gif =
        pxl(dir.path(), &["render", "out.pxl", "--gif", "--animation", "newt", "-o", "n.gif"]);
    assert!(gif.status.success(), "{gif:?}");
}

#[test]
fn import_is_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    let first = import(dir.path(), "newt.aseprite");
    let second = import(dir.path(), "newt.aseprite");
    assert_eq!(first, second);
}

#[test]
fn imports_indexed_color_file_as_single_sprite() {
    let dir = tempfile::tempdir().unwrap();
    let text = import(dir.path(), "leaf_indexed.aseprite");
    assert!(!text.contains("\"animation\""));
    assert_renders_as(dir.path(), "leaf_indexed", "leaf_indexed_0.png");
}

#[test]
fn refuses_tilemap_layers_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let source = Path::new(FIXTURES).join("tilemap.aseprite");
    let output = pxl(dir.path(), &["import", source.to_str().unwrap(), "-o", "out.pxl"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("layer 'tiles' is a tilemap layer"), "{stderr}");
    assert!(!dir.path().join("out.pxl").exists());
}

#[test]
fn refuses_corrupt_file_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = fs::read(Path::new(FIXTURES).join("newt.aseprite")).unwrap();
    bytes.truncate(200);
    fs::write(dir.path().join("cut.aseprite"), &bytes).unwrap();
    let output = pxl(dir.path(), &["import", "cut.aseprite", "-o", "out.pxl"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("truncated"), "{stderr}");
}

#[test]
fn palette_changes_apply_per_frame_and_linked_cels_keep_their_position() {
    let dir = tempfile::tempdir().unwrap();
    import(dir.path(), "palette_change.aseprite");
    assert_renders_as(dir.path(), "palette_change_0", "palette_change_0.png");
    assert_renders_as(dir.path(), "palette_change_1", "palette_change_1.png");
}

#[test]
fn translucent_overlapping_cels_flatten_like_aseprite() {
    let dir = tempfile::tempdir().unwrap();
    import(dir.path(), "translucent.aseprite");
    assert_renders_as(dir.path(), "translucent", "translucent_0.png");
    // The overlap has alpha 192, as in the Aseprite normal blend.
    let (_, _, px) = pixels(&dir.path().join("translucent.png"));
    assert_eq!(px[1][3], 192, "{px:?}");
}

#[test]
fn chained_linked_cels_resolve_with_their_own_positions() {
    let dir = tempfile::tempdir().unwrap();
    import(dir.path(), "link_chain.aseprite");
    for i in 0..3 {
        assert_renders_as(dir.path(), &format!("link_chain_{i}"), &format!("link_chain_{i}.png"));
    }
}

#[test]
fn imports_six_bit_legacy_palette() {
    let dir = tempfile::tempdir().unwrap();
    import(dir.path(), "legacy_palette.aseprite");
    assert_renders_as(dir.path(), "legacy_palette", "legacy_palette_0.png");
}

#[test]
fn imports_grayscale_color_mode() {
    let dir = tempfile::tempdir().unwrap();
    import(dir.path(), "grayscale.aseprite");
    assert_renders_as(dir.path(), "grayscale", "grayscale_0.png");
}
