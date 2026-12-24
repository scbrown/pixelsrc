//! An atlas holds every sprite and variant of its files, under its own name and
//! as `pxl render --sprite` draws it.
use image::RgbaImage;
use std::path::Path;
use std::process::{Command, Output};

const SOURCE: &str = r##"
{type:"palette",name:"p",colors:{r:"#ff0000",b:"#0000ff",g:"#00ff00"}}
{type:"sprite",name:"base",size:[4,2],palette:"p",regions:{r:{rect:[0,0,1,2]},b:{rect:[1,0,2,2]}},
 metadata:{origin:[1,1],boxes:{hit:{x:0,y:0,w:4,h:2}},points:{head:[3,1]}}}
{type:"sprite",name:"mirrored",source:"base",transform:["mirror-h"]}
{type:"sprite",name:"turned",source:"base",transform:["rotate:90"]}
{type:"sprite",name:"patched",extends:"base",regions:{b:{rect:[3,0,1,2]}}}
{type:"sprite",name:"moved",extends:"base",translate:{by:[1,0]}}
{type:"sprite",name:"swapped",source:"base",tokens:{r:"g"}}
{type:"sprite",name:"own",size:[3,1],palette:"p",regions:{r:{rect:[0,0,1,1]}},transform:["mirror-h"]}
{type:"variant",name:"green",base:"base",palette:{r:"#00ff00"}}
{type:"variant",name:"green_token",base:"green",tokens:{b:"g"}}
{type:"variant",name:"green_mirrored",base:"base",palette:{r:"#00ff00"},transform:["mirror-h"]}
{type:"sprite",name:"from_variant",source:"green"}
"##;
const NAMES: [&str; 11] = [
    "base",
    "mirrored",
    "turned",
    "patched",
    "moved",
    "swapped",
    "own",
    "green",
    "green_token",
    "green_mirrored",
    "from_variant",
];

fn pxl(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).current_dir(root).output().unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn run(root: &Path, args: &[&str]) {
    let output = pxl(root, args);
    assert!(output.status.success(), "{args:?}: {}", text(&output));
}

fn project(sources: &str, files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let config = format!(
        "[project]\nname = \"p\"\nsrc = \"src\"\nout = \"build\"\n[atlases.a]\nsources = [{sources}]\n"
    );
    std::fs::write(dir.path().join("pxl.toml"), config).unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    for (name, content) in files {
        std::fs::write(dir.path().join("src").join(name), content).unwrap();
    }
    dir
}

/// The frames of an atlas, with their metadata and their pixels.
fn frames(atlas: &Path) -> serde_json::Map<String, serde_json::Value> {
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(atlas.with_extension("json")).unwrap()).unwrap();
    json["frames"].as_object().unwrap().clone()
}

fn pixels(atlas: &Path, name: &str) -> RgbaImage {
    let frame = &frames(atlas)[name];
    let [x, y, w, h] = ["x", "y", "w", "h"].map(|key| frame[key].as_u64().unwrap() as u32);
    image::imageops::crop_imm(&image::open(atlas).unwrap().to_rgba8(), x, y, w, h).to_image()
}

#[test]
fn every_frame_is_the_rendered_sprite() {
    let dir = project("\"*.pxl\"", &[("s.pxl", SOURCE)]);
    let root = dir.path();
    run(root, &["build", "--strict"]);
    run(root, &["render", "src/s.pxl", "--format", "atlas", "--strict", "-o", "atlas.png"]);

    for atlas in ["build/a.png", "atlas.png"] {
        let atlas = root.join(atlas);
        let mut expected = NAMES.to_vec();
        expected.sort();
        assert_eq!(frames(&atlas).keys().collect::<Vec<_>>(), expected, "{atlas:?}");
        for name in NAMES {
            run(root, &["render", "src/s.pxl", "--sprite", name, "-o", "one.png"]);
            let sprite = image::open(root.join("one.png")).unwrap().to_rgba8();
            assert!(pixels(&atlas, name) == sprite, "{atlas:?}: {name}");
        }
        assert_eq!(pixels(&atlas, "turned").dimensions(), (2, 4));
    }
}

/// A variant only changes colors, so what the base says about its shape holds.
#[test]
fn a_variant_has_the_metadata_of_its_base() {
    let dir = project("\"*.pxl\"", &[("s.pxl", SOURCE)]);
    let root = dir.path();
    run(root, &["build"]);
    run(root, &["render", "src/s.pxl", "--format", "atlas", "-o", "atlas.png"]);
    for atlas in ["build/a.png", "atlas.png"] {
        let frames = frames(&root.join(atlas));
        for field in ["origin", "boxes", "points"] {
            assert!(!frames["base"][field].is_null());
            for name in ["green", "green_token"] {
                assert_eq!(frames[name][field], frames["base"][field], "{atlas}: {name}.{field}");
            }
            // A transform or a new shape moves the pixels these describe.
            for name in ["green_mirrored", "mirrored", "patched"] {
                assert!(frames[name].get(field).is_none(), "{atlas}: {name}.{field}");
            }
        }
    }
}

#[test]
fn a_base_in_another_file_is_found_and_equal_names_stay_apart() {
    let one = r##"{type:"sprite",name:"idle",size:[2,1],palette:{c:"#ff0000"},regions:{c:{rect:[0,0,2,1]}}}"##;
    let two = r##"{type:"sprite",name:"idle",size:[3,1],palette:{c:"#0000ff"},regions:{c:{rect:[0,0,3,1]}}}"##;
    let far = r##"{type:"sprite",name:"far",size:[5,1],palette:{c:"#ff0000"},regions:{c:{rect:[0,0,5,1]}}}"##;
    let derived = r##"{type:"variant",name:"near",base:"far",palette:{c:"#00ff00"}}"##;
    let dir = project(
        "\"one.pxl\", \"two.pxl\", \"derived.pxl\"",
        &[("one.pxl", one), ("two.pxl", two), ("far.pxl", far), ("derived.pxl", derived)],
    );
    run(dir.path(), &["build"]);
    let atlas = dir.path().join("build/a.png");
    for (name, width, color) in [
        ("one:idle", 2, [255, 0, 0, 255]),
        ("two:idle", 3, [0, 0, 255, 255]),
        ("derived:near", 5, [0, 255, 0, 255]),
    ] {
        let frame = pixels(&atlas, name);
        assert_eq!(frame.dimensions(), (width, 1), "{name}");
        assert!(frame.pixels().all(|p| p.0 == color), "{name}");
    }
}

/// An animation may name variants and derived sprites as frames of the atlas.
#[test]
fn a_broken_base_is_reported() {
    let dir = project(
        "\"*.pxl\"",
        &[("s.pxl", r##"{type:"variant",name:"v",base:"missing",palette:{c:"#00ff00"}}"##)],
    );
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(!output.status.success());
    assert!(text(&output).contains("missing"), "{}", text(&output));
}
