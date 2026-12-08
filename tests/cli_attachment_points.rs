//! Named attachment points: atlas output, per-frame tracks and canvas checks.
use std::{fs, path::Path, process::Command};

const PALETTE: &str =
    r##"{"type": "palette", "name": "p", "colors": {"_": "#00000000", "b": "#3a6b35"}}"##;

fn sprite(name: &str, top: i32, points: &str) -> String {
    format!(
        r#"{{"type": "sprite", "name": "{name}", "size": [8, 8], "palette": "p", "regions": {{"b": {{"rect": [1, {top}, 6, 5]}}}}, "metadata": {{"points": {points}}}}}"#
    )
}

fn creature(frame_metadata: &str) -> String {
    [
        PALETTE.to_string(),
        sprite("newt_0", 2, r#"{"head": [4, 2], "neck": [4, 4]}"#),
        sprite("newt_1", 3, r#"{"head": [4, 3], "neck": [4, 5]}"#),
        format!(
            r#"{{"type": "animation", "name": "idle", "frames": ["newt_0", "newt_1"], "duration": 250, "frame_metadata": {frame_metadata}}}"#
        ),
    ]
    .join("\n")
}

fn render_atlas(dir: &Path, source: &str, scale: u8) -> std::process::Output {
    fs::write(dir.join("creature.pxl"), source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["render", "creature.pxl", "--format", "atlas", "--scale"])
        .arg(scale.to_string())
        .args(["-o", "creature.png"])
        .current_dir(dir)
        .output()
        .unwrap()
}

fn atlas_json(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.join("creature.json")).unwrap()).unwrap()
}

#[test]
fn atlas_writes_frame_points_and_animation_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let output = render_atlas(dir.path(), &creature(r#"[{}, {"points": {"neck": null}}]"#), 1);
    assert!(output.status.success(), "{output:?}");
    let atlas = atlas_json(dir.path());
    assert_eq!(
        atlas["frames"]["newt_0"]["points"],
        serde_json::json!({"head": [4, 2], "neck": [4, 4]})
    );
    assert_eq!(
        atlas["frames"]["newt_1"]["points"],
        serde_json::json!({"head": [4, 3], "neck": [4, 5]})
    );
    assert_eq!(
        atlas["animations"]["idle"]["points"],
        serde_json::json!({"head": [[4, 2], [4, 3]], "neck": [[4, 4], null]})
    );
}

#[test]
fn atlas_scales_frame_points_and_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let output = render_atlas(dir.path(), &creature(r#"[{"points": {"head": [5, 1]}}, {}]"#), 2);
    assert!(output.status.success(), "{output:?}");
    let atlas = atlas_json(dir.path());
    assert_eq!(
        atlas["frames"]["newt_1"]["points"],
        serde_json::json!({"head": [8, 6], "neck": [8, 10]})
    );
    assert_eq!(
        atlas["animations"]["idle"]["points"],
        serde_json::json!({"head": [[10, 2], [8, 6]], "neck": [[8, 8], [8, 10]]})
    );
}

#[test]
fn atlas_refuses_sprite_point_outside_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let source = creature("[]").replace(r#""head": [4, 2]"#, r#""head": [9, 2]"#);
    let output = render_atlas(dir.path(), &source, 1);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("attachment point 'head' at [9, 2] is outside the 8x8 canvas"),
        "{stderr}"
    );
}

#[test]
fn atlas_refuses_override_outside_frame_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let output = render_atlas(dir.path(), &creature(r#"[{"points": {"head": [99, -1]}}, {}]"#), 1);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("animation 'idle': frame 0: attachment point 'head' at [99, -1]"),
        "{stderr}"
    );
    assert!(!dir.path().join("creature.json").exists());
}

#[test]
fn atlas_refuses_overrides_beyond_frame_count() {
    let dir = tempfile::tempdir().unwrap();
    let output =
        render_atlas(dir.path(), &creature(r#"[{}, {}, {"points": {"head": [1, 1]}}]"#), 1);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("frame_metadata has 3 entries but the animation has 2 frames"),
        "{stderr}"
    );
}

#[test]
fn build_refuses_sprite_point_outside_canvas() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("pxl.toml"),
        "[project]\nname = \"points\"\nsrc = \"src\"\nout = \"build\"\n[atlases.characters]\nsources = [\"*.pxl\"]\n",
    )
    .unwrap();
    let bad = [PALETTE.to_string(), sprite("newt_0", 2, r#"{"head": [9, 2]}"#)].join("\n");
    fs::write(dir.path().join("src/newt.pxl"), &bad).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("build")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("attachment point 'head' at [9, 2] is outside the 8x8 canvas"), "{text}");

    // The same project with the point inside the canvas builds and carries it.
    let good = bad.replace("[9, 2]", "[4, 2]");
    fs::write(dir.path().join("src/newt.pxl"), good).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("build")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let atlas: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("build/characters.json")).unwrap())
            .unwrap();
    assert_eq!(atlas["frames"]["newt_0"]["points"], serde_json::json!({"head": [4, 2]}));
}
