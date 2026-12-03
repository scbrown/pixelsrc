use std::process::{Command, Output};

const FIXTURE: &str = "tests/fixtures/palette_swap/themes.pxl";
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).output().unwrap()
}
fn success(result: Output) {
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}

#[test]
fn swaps_reach_variants_and_compositions_and_preserve_default_png() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["tile", "variant", "scene"] {
        for (swap, expected) in [(false, "dark.png"), (true, "light.png")] {
            let out = dir.path().join("out.png");
            let mut args = vec!["render", FIXTURE, "--no-project", "-o", out.to_str().unwrap()];
            args.extend(if name == "scene" { vec!["-c", name] } else { vec!["-s", name] });
            if swap {
                args.extend(["--palette", "site_dark=site_light"]);
            }
            success(run(&args));
            assert_eq!(
                std::fs::read(if name == "scene" {
                    out.clone()
                } else {
                    dir.path().join(format!("out_{name}.png"))
                })
                .unwrap(),
                std::fs::read(format!("tests/fixtures/palette_swap/{expected}")).unwrap()
            );
        }
    }
}

#[test]
fn unknown_names_and_missing_tokens_are_errors_in_render_and_validate() {
    for swap in ["unknown=site_light", "site_dark=unknown", "site_dark=incomplete"] {
        for command in ["render", "validate"] {
            let result = run(&[command, FIXTURE, "--palette", swap]);
            assert!(!result.status.success());
            let error = String::from_utf8_lossy(&result.stderr);
            assert!(
                error.contains(if swap.contains("unknown") { "unknown" } else { "accent" }),
                "{error}"
            );
        }
    }
    success(run(&[
        "validate",
        FIXTURE,
        "--palette",
        "site_dark=site_light",
        "--palette",
        "site_light=site_dark",
    ]));
}

#[test]
fn repeated_swaps_are_simultaneous() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.png");
    success(run(&[
        "render",
        FIXTURE,
        "--no-project",
        "-s",
        "tile",
        "-o",
        out.to_str().unwrap(),
        "--palette",
        "site_dark=site_light",
        "--palette",
        "site_light=site_dark",
    ]));
    assert_eq!(
        std::fs::read(dir.path().join("out_tile.png")).unwrap(),
        std::fs::read("tests/fixtures/palette_swap/light.png").unwrap()
    );
}

#[test]
fn atlas_target_uses_palette_table() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::copy(FIXTURE, dir.path().join("src/themes.pxl")).unwrap();
    std::fs::write(
        dir.path().join("pxl.toml"),
        r#"
[project]
name = "themes"
src = "src"
out = "build"
[atlases.light]
sources = ["*.pxl"]
padding = 0
palette = { site_dark = "site_light" }
"#,
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .current_dir(dir.path())
        .arg("build")
        .output()
        .unwrap();
    success(result);
    let image = image::open(dir.path().join("build/light.png")).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(0, 0).0, [221, 238, 255, 255]);
}
