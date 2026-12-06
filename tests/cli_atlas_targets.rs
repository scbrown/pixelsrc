//! Atlas and engine targets must write their declared build artifacts.
use std::{fs, path::Path, process::Command};

const CONFIG: &str = r#"
[project]
name = "atlas-test"
src = "src"
out = "build"
[atlases.characters]
sources = ["*.pxl"]
[export.godot]
enabled = true
"#;
const SPRITE: &str = r##"{"type":"sprite","name":"red","size":[1,1],"palette":{"r":"#FF0000"},"regions":{"r":{"points":[[0,0]],"z":0}}}"##;

fn project(source: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("pxl.toml"), CONFIG).unwrap();
    if let Some(source) = source {
        fs::write(dir.path().join("src/red.pxl"), source).unwrap();
    }
    dir
}
fn build(root: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).arg("build").current_dir(root).output().unwrap()
}
fn assert_artifacts(root: &Path) {
    assert!(root.join("build/characters.png").is_file());
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("build/characters.json")).unwrap()).unwrap();
    assert!(metadata["frames"]["red"].is_object());
    let resource = fs::read_to_string(root.join("build/godot/red.tres")).unwrap();
    assert!(resource.contains("AtlasTexture"));
}
#[test]
fn cli_build_writes_atlas_and_godot_resources() {
    let dir = project(Some(SPRITE));
    let output = build(dir.path());
    assert!(output.status.success(), "{:?}", output);
    assert_artifacts(dir.path());
    let output = build(dir.path());
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("2 skipped"));
    fs::remove_file(dir.path().join("build/godot/red.tres")).unwrap();
    assert!(build(dir.path()).status.success());
    assert_artifacts(dir.path());
    fs::write(dir.path().join("src/red.pxl"), SPRITE.replace("red", "blue")).unwrap();
    assert!(build(dir.path()).status.success());
    assert!(dir.path().join("build/godot/blue.tres").is_file());
}
#[test]
fn parallel_build_writes_atlas_and_godot_resources() {
    let dir = project(Some(SPRITE));
    let config = pixelsrc::config::load_config(Some(&dir.path().join("pxl.toml"))).unwrap();
    let context = pixelsrc::build::BuildContext::new(config, dir.path().to_path_buf());
    let result = pixelsrc::build::ParallelBuild::new(context).with_jobs(2).run().unwrap();
    assert!(result.is_success(), "{result:?}");
    assert_artifacts(dir.path());
}
#[test]
fn cli_build_fails_when_declared_atlas_has_no_sources() {
    let dir = project(None);
    assert!(!build(dir.path()).status.success());
}
#[test]
fn cli_build_fails_when_sources_contain_no_sprites() {
    let dir = project(Some(r##"{"type":"palette","name":"colors","colors":{"r":"#FF0000"}}"##));
    assert!(!build(dir.path()).status.success());
}

#[test]
fn export_fails_when_metadata_produces_no_files() {
    use pixelsrc::build::{BuildContext, BuildPipeline, BuildPlan, BuildTarget};
    let dir = project(None);
    fs::create_dir(dir.path().join("build")).unwrap();
    fs::write(
        dir.path().join("build/characters.json"),
        r#"{"image":"characters.png","size":[1,1],"frames":{},"animations":{}}"#,
    )
    .unwrap();
    let config = pixelsrc::config::load_config(Some(&dir.path().join("pxl.toml"))).unwrap();
    let context = BuildContext::new(config, dir.path().to_path_buf());
    let mut plan = BuildPlan::new();
    plan.add_target(BuildTarget::export(
        "characters".into(),
        "godot".into(),
        dir.path().join("build/godot/characters.tres"),
    ));
    let result = BuildPipeline::new(context).build_plan(&plan).unwrap();
    assert_eq!(result.failed_count(), 1);
    assert!(result.failures()[0].status.to_string().contains("did not write"));
}
