//! The same input always builds the same files, and two atlases that would write
//! the same Godot resource are reported (an error with `--strict`).
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Output};

const RED: &str = r##"{"type":"sprite","name":"red","size":[4,2],"palette":{"r":"#FF0000"},"regions":{"r":{"rect":[0,0,4,2]}}}"##;

/// A project with one atlas per `(name, source glob)` pair and a Godot export.
fn project(atlases: &[(&str, &str)], files: &[(&str, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write_config(dir.path(), atlases);
    for (name, content) in files {
        let path = dir.path().join("src").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dir
}

fn write_config(root: &Path, atlases: &[(&str, &str)]) {
    let mut config = String::from(
        "[project]\nname = \"p\"\nsrc = \"src\"\nout = \"build\"\n[export.godot]\nenabled = true\n",
    );
    for (name, sources) in atlases {
        config += &format!("[atlases.{name}]\nsources = [\"{sources}\"]\n");
    }
    std::fs::write(root.join("pxl.toml"), config).unwrap();
}

fn pxl(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).current_dir(root).output().unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

/// Every built file by its path. The manifest holds build times, so not that one.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.ends_with(".pxl-manifest.json") {
                let name = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// Which atlas image a Godot texture resource points at.
fn atlas_of(root: &Path, sprite: &str) -> String {
    let resource =
        std::fs::read_to_string(root.join(format!("build/godot/{sprite}.tres"))).unwrap();
    let path = resource.split("path=\"").nth(1).unwrap().split('"').next().unwrap();
    path.rsplit('/').next().unwrap().to_string()
}

#[test]
fn twelve_builds_write_the_same_files() {
    let sprites: String =
        (0..8).map(|i| RED.replace("\"red\"", &format!("\"s{i}\"")) + "\n").collect();
    let dir = project(&[("zeta", "*.pxl"), ("alpha", "*.pxl")], &[("s.pxl", sprites)]);
    let mut first = None;
    for run in 0..12 {
        let _ = std::fs::remove_dir_all(dir.path().join("build"));
        let output = pxl(dir.path(), &["build"]);
        assert!(output.status.success(), "{}", text(&output));
        // The first atlas in name order has the resource, wherever pxl.toml lists it.
        assert_eq!(atlas_of(dir.path(), "s0"), "alpha.png", "build {run}");
        let built = files(&dir.path().join("build"));
        assert!(*first.get_or_insert_with(|| built.clone()) == built, "build {run} differs");
    }
}

#[test]
fn twelve_rendered_atlases_are_the_same_in_every_format() {
    let sprites: String =
        (0..8).map(|i| RED.replace("\"red\"", &format!("\"s{i}\"")) + "\n").collect();
    for format in ["atlas", "atlas-aseprite", "atlas-godot", "atlas-unity", "atlas-libgdx"] {
        let dir = project(&[], &[("s.pxl", sprites.clone())]);
        std::fs::create_dir(dir.path().join("out")).unwrap();
        let mut first = None;
        for run in 0..12 {
            let args = ["render", "src/s.pxl", "--format", format, "-o", "out/a.png"];
            let output = pxl(dir.path(), &args);
            assert!(output.status.success(), "{}", text(&output));
            let built = files(&dir.path().join("out"));
            assert!(
                *first.get_or_insert_with(|| built.clone()) == built,
                "{format} run {run} differs"
            );
        }
    }
}

#[test]
fn a_name_clash_is_a_warning_on_every_build_and_an_error_with_strict() {
    let dir = project(&[("a", "*.pxl"), ("b", "*.pxl")], &[("s.pxl", RED.to_string())]);
    for _ in 0..2 {
        let output = pxl(dir.path(), &["build"]);
        assert!(output.status.success(), "{}", text(&output));
        for part in ["'a'", "'b'", "godot/red.tres"] {
            assert!(text(&output).contains(part), "{part}: {}", text(&output));
        }
    }
    // Also after a lenient build that left nothing to rebuild.
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("godot/red.tres"), "{}", text(&output));

    write_config(dir.path(), &[("a", "*.pxl")]);
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(output.status.success(), "{}", text(&output));
}

#[test]
fn an_incremental_build_matches_a_clean_one_when_a_clash_comes_or_goes() {
    let blue = RED.replace("red", "blue").replace("#FF0000", "#0000FF");
    let both = format!("{RED}\n{blue}\n");
    let atlases = [("a", "a.pxl"), ("b", "b.pxl")];
    let dir = project(&atlases, &[("a.pxl", both.clone()), ("b.pxl", RED.to_string())]);
    for (a_source, owner) in [(&both, "a.png"), (&blue, "b.png"), (&both, "a.png")] {
        std::fs::write(dir.path().join("src/a.pxl"), a_source).unwrap();
        let output = pxl(dir.path(), &["build"]);
        assert!(output.status.success(), "{}", text(&output));
        assert_eq!(atlas_of(dir.path(), "red"), owner);
        let incremental = files(&dir.path().join("build"));

        std::fs::remove_dir_all(dir.path().join("build")).unwrap();
        assert!(pxl(dir.path(), &["build"]).status.success());
        assert!(incremental == files(&dir.path().join("build")), "differs from a clean build");
    }
}

#[test]
fn parallel_builds_follow_the_same_rule() {
    let dir = project(&[("a", "*.pxl"), ("b", "*.pxl")], &[("s.pxl", RED.to_string())]);
    for _ in 0..10 {
        let _ = std::fs::remove_dir_all(dir.path().join("build"));
        let config = pixelsrc::config::load_config(Some(&dir.path().join("pxl.toml"))).unwrap();
        let context = pixelsrc::build::BuildContext::new(config, dir.path().to_path_buf());
        let result = pixelsrc::build::ParallelBuild::new(context).with_jobs(4).run().unwrap();
        assert!(result.is_success(), "{result:?}");
        assert_eq!(result.all_warnings().len(), 1, "{result:?}");
        assert_eq!(atlas_of(dir.path(), "red"), "a.png");
    }
}

#[test]
fn two_sprites_with_one_name_in_an_atlas_are_reported() {
    let blue = RED.replace("#FF0000", "#0000FF");
    let dir =
        project(&[("a", "**/*.pxl")], &[("x/hero.pxl", RED.to_string()), ("y/hero.pxl", blue)]);
    let output = pxl(dir.path(), &["build"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("two sprites named 'hero:red'"), "{}", text(&output));
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(!output.status.success(), "{}", text(&output));
}
