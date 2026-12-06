//! Build a real tile atlas and verify its Godot TileSet resource.
use std::{fs, process::Command};

#[test]
fn build_tileset_target() {
    let temp = tempfile::tempdir().unwrap();
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/godot_tileset");
    for file in ["pxl.toml", "terrain.jsonl", "project.godot", "verify.gd"] {
        fs::copy(fixture.join(file), temp.path().join(file)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["build", "--force"])
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let resource =
        fs::read_to_string(temp.path().join("build/godot/terrain_tileset.tres")).unwrap();
    assert_eq!(resource, fs::read_to_string(fixture.join("tileset.tres")).unwrap());
    assert!(temp.path().join("build/terrain.png").is_file());
    // Set GODOT_BIN to additionally exercise Godot 4.3+ resource loading and tile placement.
    if let Some(godot) = std::env::var_os("GODOT_BIN") {
        for args in [
            vec!["--headless", "--editor", "--import"],
            vec!["--headless", "--script", "verify.gd", "--quit-after", "60"],
        ] {
            let verifies_tiles = args.contains(&"verify.gd");
            let output = Command::new(&godot)
                .env("XDG_CONFIG_HOME", temp.path().join("config"))
                .env("XDG_CACHE_HOME", temp.path().join("cache"))
                .env("XDG_DATA_HOME", temp.path().join("data"))
                .args(args)
                .args(["--path", temp.path().to_str().unwrap()])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            if verifies_tiles {
                assert!(
                    String::from_utf8_lossy(&output.stdout)
                        .contains("TileSet loaded into TileMapLayer"),
                    "{output:?}"
                );
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!stderr.contains("ERROR"), "{output:?}");
        }
    }
    // Changed options must not reuse a previously successful export.
    let config_path = temp.path().join("pxl.toml");
    let config = fs::read_to_string(&config_path).unwrap().replace("[32, 32]", "[16, 32]");
    fs::write(config_path, config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["build", "--verbose"])
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("must match tile_size"), "{output:?}");
}

#[test]
fn build_tileset_rejects_overflow_atlas() {
    let temp = tempfile::tempdir().unwrap();
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/godot_tileset");
    fs::copy(fixture.join("pxl.toml"), temp.path().join("pxl.toml")).unwrap();
    fs::copy(fixture.join("overflow.jsonl"), temp.path().join("terrain.jsonl")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["build", "--force", "--verbose"])
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("Godot TileSet export requires a single atlas page"),
        "{output:?}"
    );
    assert!(!temp.path().join("build/godot/terrain_tileset.tres").exists());

    // Increasing the page size makes all three tiles exportable.
    let config_path = temp.path().join("pxl.toml");
    let config = fs::read_to_string(&config_path).unwrap().replace("[64, 32]", "[128, 32]");
    fs::write(&config_path, config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .args(["build", "--force"])
        .current_dir(temp.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let resource =
        fs::read_to_string(temp.path().join("build/godot/terrain_tileset.tres")).unwrap();
    assert_eq!(resource.matches("/0 = 0").count(), 3);
}
