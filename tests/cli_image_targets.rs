//! Named image targets share a build and invalidate independently.
use std::process::{Command, Output};
use std::{fs, path::Path};

fn build(root: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).arg("build").current_dir(root).output().unwrap()
}
fn success(output: &Output) {
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/themes.pxl"), include_str!("fixtures/palette_swap/themes.pxl"))
        .unwrap();
    dir
}
const CONFIG: &str = r#"
[project]
name = "images"
src = "src"
out = "build"
[[images]]
composition = "scene"
scale = 3
out = "build/scene.png"
[[images]]
sprite = "tile"
scale = 4
out = "build/tile.png"
[[images]]
composition = "scene"
scale = 6
out = "build/light.png"
palette = { site_dark = "site_light" }
"#;

#[test]
fn builds_three_scales_and_caches_each_target() {
    let dir = project();
    let root = dir.path();
    fs::write(root.join("pxl.toml"), CONFIG).unwrap();
    success(&build(root));
    let mut modified = Vec::new();
    for (name, scale, fixture) in [("scene", 3, "dark"), ("tile", 4, "dark"), ("light", 6, "light")]
    {
        let path = root.join(format!("build/{name}.png"));
        let image = image::open(&path).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (2 * scale, scale));
        let expected =
            image::open(format!("tests/fixtures/palette_swap/{fixture}.png")).unwrap().to_rgba8();
        assert_eq!(
            image,
            image::imageops::resize(
                &expected,
                2 * scale,
                scale,
                image::imageops::FilterType::Nearest
            )
        );
        modified.push(fs::metadata(path).unwrap().modified().unwrap());
    }
    let output = build(root);
    success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("3 skipped"));
    for (i, name) in ["scene", "tile", "light"].iter().enumerate() {
        assert_eq!(
            fs::metadata(root.join(format!("build/{name}.png"))).unwrap().modified().unwrap(),
            modified[i]
        );
    }
    fs::write(root.join("pxl.toml"), CONFIG.replace("scale = 4", "scale = 5")).unwrap();
    let output = build(root);
    success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("2 skipped"));
    assert_eq!(image::open(root.join("build/tile.png")).unwrap().width(), 10);
    assert_eq!(
        fs::metadata(root.join("build/scene.png")).unwrap().modified().unwrap(),
        modified[0]
    );
    // Palette and output-path changes invalidate only their target, even if the old output exists.
    let changed = CONFIG.replace("site_light\" }", "site_dark\" }");
    fs::write(root.join("pxl.toml"), &changed).unwrap();
    success(&build(root));
    fs::write(root.join("pxl.toml"), changed.replace("build/light.png", "build/other.png"))
        .unwrap();
    success(&build(root));
    assert!(root.join("build/other.png").exists());
    fs::write(
        root.join("src/themes.pxl"),
        include_str!("fixtures/palette_swap/themes.pxl").replace("#112233", "#123456"),
    )
    .unwrap();
    let output = build(root);
    success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("3 built, 0 skipped"));
}

#[test]
fn invalid_targets_name_the_output_and_selection() {
    for (config, expected) in [
        (CONFIG.replace("composition = \"scene\"", "composition = \"missing\""), "missing"),
        (CONFIG.replace("scale = 3", "scale = 0"), "scene"),
        (CONFIG.replace("scale = 3", "scale = -1"), "scene"),
        (CONFIG.replace("build/tile.png", "build/scene.png"), "tile"),
        (CONFIG.replace("site_light\" }", "unknown\" }"), "light"),
    ] {
        let dir = project();
        fs::write(dir.path().join("pxl.toml"), config).unwrap();
        let output = build(dir.path());
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{error}");
        assert!(error.contains("image"), "{error}");
    }
}
