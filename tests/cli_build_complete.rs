//! `pxl build` leaves nothing out: a changed setting rebuilds what it affects, engine
//! files cover every atlas page, animations get their sheet, and a setting that has
//! no effect is reported (an error with `--strict`).
use image::Rgba;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::{Command, Output};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const PROJECT: &str = "[project]\nname = \"p\"\nsrc = \"src\"\nout = \"build\"\n";

fn sprite(name: &str, [r, g, b, _]: [u8; 4], size: u32) -> String {
    format!(
        r##"{{"type":"sprite","name":"{name}","size":[{size},{size}],"palette":{{"c":"#{r:02X}{g:02X}{b:02X}"}},"regions":{{"c":{{"rect":[0,0,{size},{size}]}}}}}}"##
    ) + "\n"
}

fn colors() -> String {
    sprite("red", RED, 2) + &sprite("green", GREEN, 2) + &sprite("blue", BLUE, 2)
}

fn blink(name: &str) -> String {
    format!(
        r#"{{"type":"animation","name":"{name}","frames":["red","green","blue"],"duration":100}}"#
    ) + "\n"
}

fn project(config: &str, files: &[(&str, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pxl.toml", &format!("{PROJECT}{config}"));
    for (name, content) in files {
        write(dir.path(), &format!("src/{name}"), content);
    }
    dir
}

fn write(root: &Path, name: &str, content: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn pxl(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pxl")).args(args).current_dir(root).output().unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn build(root: &Path) -> String {
    let output = pxl(root, &["build"]);
    assert!(output.status.success(), "{}", text(&output));
    text(&output)
}

/// Every built file by its path. The manifest holds build times, so not that one.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.join("build")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if !path.ends_with(".pxl-manifest.json") {
                let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

fn json(root: &Path, name: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap()
}

/// The color of the top left pixel of each cell, row by row.
fn cells(root: &Path, name: &str, cell: u32) -> Vec<Vec<[u8; 4]>> {
    let sheet = image::open(root.join(name)).unwrap_or_else(|e| panic!("{name}: {e}")).to_rgba8();
    (0..sheet.height() / cell)
        .map(|y| (0..sheet.width() / cell).map(|x| sheet.get_pixel(x * cell, y * cell).0).collect())
        .collect()
}

// --- A changed setting

#[test]
fn a_changed_atlas_padding_moves_the_sprites_without_force() {
    let config = "[atlases.items]\nsources = [\"*.pxl\"]\npadding = 1\n";
    let dir = project(config, &[("colors.pxl", colors())]);
    build(dir.path());
    assert_eq!(json(dir.path(), "build/items.json")["size"], serde_json::json!([8, 2]));

    write(dir.path(), "pxl.toml", &format!("{PROJECT}{}", config.replace("= 1", "= 3")));
    build(dir.path());
    assert_eq!(json(dir.path(), "build/items.json")["size"], serde_json::json!([12, 2]));
    assert!(build(dir.path()).contains("0 built"), "nothing changed, so nothing is built");
}

#[test]
fn every_changed_setting_builds_the_same_files_as_a_clean_build() {
    let base = "[defaults]\nscale = 1\npadding = 2\n\
        [atlases.items]\nsources = [\"*.pxl\"]\nmax_size = [64, 64]\npower_of_two = false\n\
        [animations]\nsources = [\"animations/*.pxl\"]\npreview = true\npreview_scale = 1\n\
        preview_format = \"gif\"\nsheet_layout = \"horizontal\"\n\
        [export.godot]\nenabled = true\nresource_path = \"res://a\"\n\
        [export.unity]\nenabled = true\npixels_per_unit = 16\nfilter_mode = \"point\"\n\
        generate_meta = true\ngenerate_json = true\n\
        [export.libgdx]\nenabled = true\n";
    for (old, new) in [
        ("scale = 1\npadding", "scale = 2\npadding"),
        ("padding = 2", "padding = 5"),
        ("max_size = [64, 64]", "max_size = [6, 6]"),
        ("power_of_two = false", "power_of_two = true"),
        ("preview_scale = 1", "preview_scale = 3"),
        ("\"gif\"", "\"webp\""),
        ("\"gif\"", "\"apng\""),
        ("\"horizontal\"", "\"vertical\""),
        ("\"horizontal\"", "\"grid\""),
        ("res://a", "res://b"),
        ("pixels_per_unit = 16", "pixels_per_unit = 32"),
        ("\"point\"", "\"bilinear\""),
    ] {
        assert!(base.contains(old), "{old}");
        let sources =
            [("colors.pxl", colors()), ("animations/blink.pxl", blink("blink") + &colors())];
        let dir = project(base, &sources);
        build(dir.path());
        let before = files(dir.path());

        write(dir.path(), "pxl.toml", &format!("{PROJECT}{}", base.replace(old, new)));
        build(dir.path());
        let incremental = files(dir.path());
        std::fs::remove_dir_all(dir.path().join("build")).unwrap();
        build(dir.path());
        let clean = files(dir.path());

        assert_ne!(before, clean, "{new} changes nothing");
        for (name, content) in &clean {
            assert!(incremental.get(name) == Some(content), "{new}: {name} is out of date");
        }
    }
}

#[test]
fn unity_writes_only_the_files_that_are_switched_on() {
    let unity = "[atlases.items]\nsources = [\"*.pxl\"]\n[export.unity]\nenabled = true\n";
    for (setting, kept, left_out) in [
        ("generate_meta = false\n", "build/unity/items.asset", "build/unity/items.png.meta"),
        ("generate_json = false\n", "build/unity/items.png.meta", "build/unity/items.asset"),
    ] {
        let dir = project(&format!("{unity}{setting}"), &[("colors.pxl", colors())]);
        build(dir.path());
        assert!(dir.path().join(kept).is_file(), "{setting}");
        assert!(!dir.path().join(left_out).exists(), "{setting}");
    }
    let nothing = format!("{unity}generate_meta = false\ngenerate_json = false\n");
    let output = pxl(project(&nothing, &[("colors.pxl", colors())]).path(), &["build"]);
    assert!(!output.status.success());
    assert!(text(&output).contains("export.unity writes nothing"), "{}", text(&output));
}

#[test]
fn a_changed_palette_in_another_file_rebuilds_the_atlas_and_the_sheet() {
    let palette =
        |color: &str| format!(r#"{{"type":"palette","name":"p","colors":{{"c":"{color}"}}}}"#);
    let dot = r#"{"type":"sprite","name":"dot","size":[1,1],"palette":"p","regions":{"c":{"rect":[0,0,1,1]}}}"#;
    let anim = r#"{"type":"animation","name":"still","frames":["dot"]}"#;
    let dir = project(
        "[atlases.items]\nsources = [\"dot.pxl\"]\n[animations]\nsources = [\"animations/*.pxl\"]\n",
        &[
            ("palette.pxl", palette("#FF0000")),
            ("dot.pxl", dot.to_string()),
            ("animations/still.pxl", anim.to_string()),
        ],
    );
    for (color, pixel) in [("#FF0000", RED), ("#0000FF", BLUE)] {
        write(dir.path(), "src/palette.pxl", &palette(color));
        build(dir.path());
        assert_eq!(cells(dir.path(), "build/items.png", 1), [[pixel]]);
        assert_eq!(cells(dir.path(), "build/animations/still.png", 1), [[pixel]]);
    }
}

#[test]
fn a_changed_dependency_rebuilds_the_atlas() {
    let palette =
        |color: &str| format!(r#"{{"type":"palette","name":"p","colors":{{"c":"{color}"}}}}"#);
    let dot = r#"{"type":"sprite","name":"dot","size":[1,1],"palette":"p","regions":{"c":{"rect":[0,0,1,1]}}}"#;
    let shared = tempfile::tempdir().unwrap();
    write(shared.path(), "pxl.toml", "[project]\nname = \"shared\"\nsrc = \"src\"\n");
    write(shared.path(), "src/colors.pxl", &palette("#FF0000"));
    let config = format!(
        "[dependencies]\nshared = {{ path = '{}' }}\n[atlases.items]\nsources = [\"*.pxl\"]\n",
        shared.path().display()
    );
    let dir = project(&config, &[("dot.pxl", dot.to_string())]);
    let installed = pxl(dir.path(), &["install"]);
    assert!(installed.status.success(), "{}", text(&installed));
    for (color, pixel) in [("#FF0000", RED), ("#0000FF", BLUE)] {
        write(shared.path(), "src/colors.pxl", &palette(color));
        build(dir.path());
        assert_eq!(cells(dir.path(), "build/items.png", 1), [[pixel]]);
    }
}

// --- Atlases with several pages

/// 25 sprites, four on a page. More sprites than the page is wide.
fn many_pages() -> tempfile::TempDir {
    let sprites: String =
        (0..25).map(|i| sprite(&format!("s{i:02}"), [i as u8 * 10, 0, 0, 255], 8)).collect();
    project(
        "[atlases.items]\nsources = [\"*.pxl\"]\nmax_size = [20, 20]\n\
         [export.godot]\nenabled = true\n[export.unity]\nenabled = true\n\
         [export.libgdx]\nenabled = true\n",
        &[("sprites.pxl", sprites)],
    )
}

/// The page image and the position of every sprite, from the atlas metadata.
fn frames(root: &Path) -> BTreeMap<String, (String, u64, u64)> {
    let first = json(root, "build/items.json");
    let pages: Vec<String> = serde_json::from_value(first["pages"].clone()).unwrap();
    assert_eq!(pages[0], "items.json");
    let mut found = BTreeMap::new();
    for page in pages {
        let page = json(root, &format!("build/{page}"));
        for (name, frame) in page["frames"].as_object().unwrap() {
            let image = page["image"].as_str().unwrap().to_string();
            let place = (image, frame["x"].as_u64().unwrap(), frame["y"].as_u64().unwrap());
            assert!(found.insert(name.clone(), place).is_none(), "{name} is on two pages");
        }
    }
    found
}

#[test]
fn engine_files_cover_every_page_of_an_atlas() {
    let dir = many_pages();
    build(dir.path());
    let frames = frames(dir.path());
    assert_eq!(frames.len(), 25);
    let pages: BTreeSet<&String> = frames.values().map(|(image, _, _)| image).collect();
    assert_eq!(pages.len(), 7);

    let libgdx = std::fs::read_to_string(dir.path().join("build/libgdx/items.atlas")).unwrap();
    // A blank line starts a new page: first its image, then its regions.
    let libgdx: BTreeMap<&str, &str> =
        libgdx.split("\n\n").map(|p| p.split_once('\n').unwrap()).collect();
    assert_eq!(libgdx.len(), 7);

    for (name, (image, x, y)) in &frames {
        let godot =
            std::fs::read_to_string(dir.path().join(format!("build/godot/{name}.tres"))).unwrap();
        assert!(godot.contains(&format!("/{image}\"")), "{name}: {godot}");
        assert!(godot.contains(&format!("Rect2({x}, {y}, 8, 8)")), "{name}: {godot}");

        assert!(
            libgdx[image.as_str()].contains(&format!("{name}\n  rotate: false\n  xy: {x}, {y}\n"))
        );

        let asset = json(dir.path(), &format!("build/unity/{}", image.replace(".png", ".asset")));
        assert_eq!(asset["texture"], image.as_str());
        assert!(asset["sprites"].as_array().unwrap().iter().any(|s| s["name"] == name.as_str()));
        let meta = std::fs::read_to_string(dir.path().join(format!("build/unity/{image}.meta")));
        assert!(meta.unwrap().contains(&format!("name: {name}\n")));
    }
}

#[test]
fn a_change_on_a_later_page_reaches_the_engine_files() {
    let dir = many_pages();
    build(dir.path());
    let old = files(dir.path());
    // Only the last sprite, on the last page, gets smaller.
    let source = std::fs::read_to_string(dir.path().join("src/sprites.pxl")).unwrap();
    let source: Vec<&str> = source.lines().filter(|line| !line.contains("s24")).collect();
    let source = source.join("\n") + "\n" + &sprite("s24", BLUE, 5);
    write(dir.path(), "src/sprites.pxl", &source);
    build(dir.path());
    let new = files(dir.path());
    assert_eq!(old["build/items.json"], new["build/items.json"]);
    for name in ["build/godot/s24.tres", "build/unity/items_6.asset", "build/libgdx/items.atlas"] {
        assert_ne!(old[name], new[name], "{name} is out of date");
    }
}

#[test]
fn one_page_has_no_page_list() {
    let dir = project("[atlases.items]\nsources = [\"*.pxl\"]\n", &[("c.pxl", colors())]);
    build(dir.path());
    assert!(json(dir.path(), "build/items.json").get("pages").is_none());
}

#[test]
fn a_page_does_not_overwrite_another_atlas() {
    let config = "[atlases.a]\nsources = [\"*.pxl\"]\nmax_size = [3, 3]\n\
                  [atlases.a_1]\nsources = [\"*.pxl\"]\n";
    let dir = project(config, &[("c.pxl", colors())]);
    let output = pxl(dir.path(), &["build"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("a_1"), "{}", text(&output));
}

// --- Animation sheets

#[test]
fn an_animation_target_writes_its_sheet_in_the_chosen_layout() {
    // `animations/**` is the default and what the documentation shows. The frames
    // are in another file, as in the projects that `pxl init` creates.
    for (layout, expected) in [
        ("", vec![vec![RED, GREEN, BLUE]]),
        ("sheet_layout = \"horizontal\"", vec![vec![RED, GREEN, BLUE]]),
        ("sheet_layout = \"vertical\"", vec![vec![RED], vec![GREEN], vec![BLUE]]),
        ("sheet_layout = \"grid\"", vec![vec![RED, GREEN], vec![BLUE, [0; 4]]]),
    ] {
        let dir = project(
            &format!(
                "[defaults]\nscale = 2\n[animations]\nsources = [\"animations/**\"]\n{layout}\n"
            ),
            &[("colors.pxl", colors()), ("animations/deep/walk.pxl", blink("walk"))],
        );
        build(dir.path());
        assert_eq!(cells(dir.path(), "build/animations/walk.png", 4), expected, "{layout}");
    }
}

#[test]
fn keyframes_and_palette_cycles_have_sheets_too() {
    let fade = r#"{"type":"animation","name":"fade","duration":200,"keyframes":{"0%":{"sprite":"red"},"50%":{"sprite":"blue"}}}"#;
    let cycle = r##"{"type":"sprite","name":"lamp","size":[1,1],"palette":{"a":"#FF0000","b":"#0000FF"},"regions":{"a":{"rect":[0,0,1,1]}}}
{"type":"animation","name":"cycle","frames":["lamp"],"palette_cycle":[{"tokens":["a","b"]}]}"##;
    let dir = project(
        "",
        &[
            ("colors.pxl", colors()),
            ("animations/fade.pxl", fade.to_string()),
            ("animations/cycle.pxl", cycle.to_string()),
        ],
    );
    build(dir.path());
    assert_eq!(cells(dir.path(), "build/animations/fade.png", 2), [[RED, BLUE]]);
    let lamp = cells(dir.path(), "build/animations/cycle.png", 1);
    assert_eq!(BTreeSet::from_iter(&lamp[0]), BTreeSet::from([&RED, &BLUE]));
}

#[test]
fn every_animation_of_a_target_has_a_sheet_and_a_preview() {
    let dir = project(
        "[animations]\npreview = true\n",
        &[
            ("colors.pxl", colors()),
            ("animations/hero.pxl", blink("walk") + &blink("run")),
            ("animations/a/slime.pxl", blink("hop")),
            ("animations/b/slime.pxl", blink("melt")),
        ],
    );
    build(dir.path());
    for name in ["hero/walk", "hero/run", "slime/hop", "slime/melt"] {
        assert_eq!(cells(dir.path(), &format!("build/animations/{name}.png"), 2).len(), 1);
        assert!(dir.path().join(format!("build/animations/{name}.gif")).is_file(), "{name}");
    }
}

#[test]
fn an_apng_preview_and_the_sheet_are_two_files() {
    let dir = project(
        "[animations]\npreview = true\npreview_format = \"apng\"\n",
        &[("animations/walk.pxl", blink("walk") + &colors())],
    );
    build(dir.path());
    let preview = std::fs::read(dir.path().join("build/animations/walk.png")).unwrap();
    assert!(preview.windows(4).any(|chunk| chunk == b"acTL"));
    assert_eq!(cells(dir.path(), "build/animations/walk_sheet.png", 2), [[RED, GREEN, BLUE]]);
}

#[test]
fn an_animation_that_cannot_be_drawn_fails_the_build() {
    let dir = project("", &[("animations/walk.pxl", blink("walk"))]);
    let output = pxl(dir.path(), &["build"]);
    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("red"), "{}", text(&output));
}

#[test]
fn new_projects_build_their_atlases_sheets_and_previews() {
    for (preset, expected) in [
        ("animator", &["animations/walk.png", "animations/walk.gif"][..]),
        ("game", &["sprites.png", "ui.png", "animations/player.png", "animations/player.gif"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        assert!(pxl(dir.path(), &["init", "p", "--preset", preset]).status.success());
        let root = dir.path().join("p");
        build(&root);
        for name in expected {
            assert!(root.join("build").join(name).is_file(), "{preset}: {name}");
        }
    }
}

// --- Settings without effect

/// Every build reports `needle`, and a strict build fails on it.
fn assert_reported(dir: &tempfile::TempDir, needle: &str) {
    for _ in 0..2 {
        let report = build(dir.path());
        assert!(report.contains(needle), "{needle}: {report}");
    }
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(!output.status.success(), "{needle}: {}", text(&output));
    assert!(text(&output).contains(needle), "{needle}: {}", text(&output));
}

#[test]
fn a_setting_without_effect_is_reported() {
    let atlas = "[atlases.items]\nsources = [\"*.pxl\"]\n";
    for (config, needle) in [
        (format!("{atlas}nine_slice = true\n"), "nine_slice"),
        (format!("{atlas}antialias = {{ enabled = true }}\n"), "antialias"),
        (format!("{atlas}[defaults.antialias]\nenabled = true\n"), "antialias"),
        (format!("{atlas}[export.generic]\nenabled = false\n"), "export.generic"),
        (format!("{atlas}[export.generic]\natlas_format = \"xml\"\n"), "atlas_format"),
        (format!("{atlas}[export.godot]\nenabled = true\natlas_format = \"x\"\n"), "atlas_format"),
        (format!("{atlas}[export.unity]\nenabled = true\natlas_format = \"x\"\n"), "atlas_format"),
        (format!("{atlas}[export.libgdx]\nenabled = true\natlas_format = \"x\"\n"), "atlas_format"),
        ("[animations]\nsources = [\"none/*.pxl\"]\n".to_string(), "none/*.pxl"),
    ] {
        let dir = project(&config, &[("colors.pxl", colors())]);
        assert_reported(&dir, needle);
    }
}

#[test]
fn settings_that_ask_for_what_happens_anyway_are_not_reported() {
    let config = "[atlases.items]\nsources = [\"*.pxl\"]\nnine_slice = false\n\
        [defaults.antialias]\nenabled = false\n\
        [export.generic]\nenabled = true\natlas_format = \"json\"\n\
        [export.godot]\nenabled = true\natlas_format = \"godot\"\n\
        [export.unity]\nenabled = true\natlas_format = \"unity\"\n\
        [export.libgdx]\nenabled = true\natlas_format = \"libgdx\"\n";
    let dir = project(config, &[("colors.pxl", colors())]);
    let output = pxl(dir.path(), &["build", "--strict"]);
    assert!(output.status.success(), "{}", text(&output));
    assert!(!text(&output).contains("Warning"), "{}", text(&output));
}

#[test]
fn an_animation_that_the_engine_files_leave_out_is_reported() {
    let atlas = "[atlases.items]\nsources = [\"*.pxl\"]\n";
    for (engine, off) in [
        ("[export.godot]\nenabled = true\n", "sprite_frames = false\nanimation_player = false\n"),
        ("[export.unity]\nenabled = true\n", "generate_anim = false\n"),
    ] {
        let source = [("colors.pxl", colors() + &blink("walk"))];
        assert_reported(&project(&format!("{atlas}{engine}"), &source), "walk");
        let dir = project(&format!("{atlas}{engine}{off}"), &source);
        assert!(!build(dir.path()).contains("walk"));
    }
}

#[test]
fn a_sprite_that_is_too_large_for_the_atlas_is_reported() {
    let dir = project(
        "[atlases.items]\nsources = [\"*.pxl\"]\nmax_size = [8, 8]\n",
        &[("c.pxl", colors() + &sprite("giant", RED, 9))],
    );
    assert_reported(&dir, "giant");
}

#[test]
fn an_animation_file_without_an_animation_is_reported() {
    let dir = project("", &[("animations/parts.pxl", colors())]);
    assert_reported(&dir, "parts.pxl");
}

#[test]
fn sheets_have_the_pixels_of_their_frames() {
    let dir = project("", &[("animations/walk.pxl", blink("walk") + &colors())]);
    build(dir.path());
    let sheet = image::open(dir.path().join("build/animations/walk.png")).unwrap().to_rgba8();
    assert_eq!(sheet.dimensions(), (6, 2));
    assert!(sheet
        .enumerate_pixels()
        .all(|(x, _, pixel)| { *pixel == Rgba([RED, GREEN, BLUE][x as usize / 2]) }));
}
