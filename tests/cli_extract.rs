//! Dependency extraction end-to-end contract.
use pixelsrc::registry::{closure_text, ObjectRegistry};
use std::path::Path;
use std::process::{Command, Output};
const FIXTURE: &str = "tests/fixtures/extract/scene.pxl";

fn extract(input: &Path, name: &str, json: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pxl"));
    cmd.arg("extract").arg(input).args(["-c", name]);
    if json {
        cmd.arg("--json");
    }
    cmd.output().unwrap()
}

#[test]
fn exact_text_order_comments_and_diamond() {
    let result = extract(Path::new(FIXTURE), "reel", false);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let text = String::from_utf8(result.stdout).unwrap();
    assert_eq!(text, include_str!("fixtures/extract/expected.pxl"));
    let parsed = pixelsrc::parse_stream(text.as_bytes());
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert_eq!(parsed.objects.len(), 11);
    assert!(!text.contains("unused"));
    let mut registry = ObjectRegistry::new();
    registry.load(&std::fs::read_to_string(FIXTURE).unwrap(), Path::new(FIXTURE)).unwrap();
    assert_eq!(closure_text(&registry.closure("reel").unwrap()), text);
}

#[test]
fn json_has_only_names_and_kinds_in_load_order() {
    let result = extract(Path::new(FIXTURE), "reel", true);
    assert!(result.status.success());
    let actual: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let expected = [
        ("red", "palette"),
        ("dot", "sprite"),
        ("left", "sprite"),
        ("right", "variant"),
        ("pair", "composition"),
        ("nested", "composition"),
        ("scene", "composition"),
        ("blue", "palette"),
        ("blue_dot", "sprite"),
        ("walk", "animation"),
        ("reel", "animation"),
    ];
    assert_eq!(
        actual,
        serde_json::Value::Array(
            expected
                .iter()
                .map(|(name, kind)| serde_json::json!({"name":name,"kind":kind}))
                .collect()
        )
    );
}

#[test]
fn extracted_scene_renders_identically_after_moving_it() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("extracted.pxl");
    let result = extract(Path::new(FIXTURE), "scene", false);
    assert!(result.status.success());
    std::fs::write(&input, result.stdout).unwrap();
    for (source, output) in
        [(Path::new(FIXTURE), "original.png"), (input.as_path(), "extracted.png")]
    {
        let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
            .arg("render")
            .arg(source)
            .args(["-c", "scene", "--strict", "-o"])
            .arg(dir.path().join(output))
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    }
    assert_eq!(
        image::open(dir.path().join("original.png")).unwrap().to_rgba8(),
        image::open(dir.path().join("extracted.png")).unwrap().to_rgba8()
    );
}

#[test]
fn missing_dependencies_and_cycles_are_errors_without_partial_output() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("broken.pxl");
    for (text, missing) in [
        (r#"{type:"sprite",name:"root",source:"absent"}"#, "absent"),
        (r#"{type:"sprite",name:"root",palette:"absent"}"#, "absent"),
        (r#"{type:"sprite",name:"root",palette:"@include:absent.pxl#p"}"#, "absent.pxl"),
        (r#"{type:"animation",name:"root",frames:["absent"]}"#, "absent"),
        (r#"{type:"composition",name:"root",sprites:{},layers:[{sprite:"absent"}]}"#, "absent"),
        (r#"{type:"sprite",name:"root",source:"root"}"#, "cycle"),
    ] {
        std::fs::write(&input, text).unwrap();
        let result = extract(&input, "root", false);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(missing), "{:?}", result);
    }
}

#[test]
fn inheritance_and_keyframes_are_followed_and_blank_lines_detach_comments() {
    let text = "// Detached\n\n{type:'sprite',name:'dot',palette:{x:'#ff0000'}}\n/* Attached\n * multi-line */\n{type:'sprite',name:'copy',extends:'dot'}\n{type:'animation',name:'anim',keyframes:{'0%':{sprite:'copy'}}}\n";
    let mut registry = ObjectRegistry::new();
    registry.load(text, Path::new("memory.pxl")).unwrap();
    let closure = registry.closure("anim").unwrap();
    assert_eq!(
        closure.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        ["dot", "copy", "anim"]
    );
    let text = closure_text(&closure);
    assert!(!text.contains("Detached"));
    assert!(text.contains("/* Attached\n * multi-line */\n{type:'sprite'"));
}

#[test]
fn included_palette_name_collision_is_renamed_and_shared_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("colors.pxl"),
        "// External red\n{type:'palette',name:'p',colors:{x:'#ff0000'}}\n",
    )
    .unwrap();
    let text = "{type:'palette',name:'p',colors:{x:'#0000ff'}}\n{type:'sprite',name:'a',palette:'@include:colors.pxl#p'}\n{type:'sprite',name:'b',palette:'@include:colors.pxl#p'}\n{type:'composition',name:'scene',sprites:{A:'a',B:'b'},layers:[]}\n";
    let mut registry = ObjectRegistry::new();
    registry.load(text, &dir.path().join("scene.pxl")).unwrap();
    let closure = registry.closure("scene").unwrap();
    assert_eq!(closure.iter().filter(|o| o.kind == "palette").count(), 1);
    assert_eq!(closure.len(), 4);
    let extracted = closure_text(&closure);
    let parsed = pixelsrc::parse_stream(extracted.as_bytes());
    assert!(parsed.warnings.is_empty());
    assert!(extracted.contains("// External red\n"));
    assert!(!extracted.contains("#0000ff"));
    assert!(!extracted.contains("@include"));
}

#[test]
fn virtual_relative_includes_and_builtin_palettes() {
    let mut registry = ObjectRegistry::new();
    registry.supply_files([(
        std::path::PathBuf::from("colors.pxl"),
        "{type:'palette',name:'p',colors:{}}".into(),
    )]);
    registry
        .load("{type:'sprite',name:'s',palette:'@include:../colors#p'}", Path::new("art/scene.pxl"))
        .unwrap();
    assert_eq!(registry.closure("s").unwrap().len(), 2);
    registry
        .load("{type:'sprite',name:'builtin',palette:'@gameboy'}", Path::new("art/scene.pxl"))
        .unwrap();
    assert_eq!(registry.closure("builtin").unwrap().len(), 1);
}

#[test]
fn parser_retains_multiline_comments_and_handles_single_quoted_braces() {
    let text = "/* A block\n\n * with a blank line */\n{type:'sprite',name:'braces',palette:{x:'#ff0000'},metadata:{note:'} // still a string'}}\n";
    let parsed = pixelsrc::parse_stream(text.as_bytes());
    assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
    assert_eq!(parsed.objects.len(), 1);
    let mut registry = ObjectRegistry::new();
    registry.load(text, Path::new("memory.pxl")).unwrap();
    assert_eq!(closure_text(&registry.closure("braces").unwrap()), text);
    assert!(registry.load("/* Unterminated", Path::new("bad.pxl")).is_err());
}
