use std::io::Write;
use std::process::{Command, Output, Stdio};

fn validate(source: &str, lock: &str, stdin: bool) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("art.pxl");
    std::fs::write(&path, source).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
    command.args(["validate", "--json", "--palette-lock", lock]);
    if stdin {
        let mut child = command
            .arg("--stdin")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(source.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    } else {
        command.arg(path).output().unwrap()
    }
}

const PASS: &str = include_str!("fixtures/palette_lock/passing.pxl");

#[test]
fn matching_colors_pass_for_file_and_stdin() {
    for stdin in [false, true] {
        let out = validate(PASS, "earth", stdin);
        assert!(
            out.status.success(),
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn outside_colors_fail() {
    for stdin in [false, true] {
        let out = validate(include_str!("fixtures/palette_lock/failing.pxl"), "earth", stdin);
        assert!(!out.status.success());
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["valid"], false);
        assert!(json["errors"][0]["message"].as_str().unwrap().contains("tile"));
    }
}

#[test]
fn unknown_lock_fails_even_without_sprites() {
    let out = validate("", "missing", false);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("Unknown palette lock"));
}

#[test]
fn variants_and_inherited_sprites_are_checked() {
    let source = format!(
        "{PASS}\n{}\n{}",
        r#"{"type":"sprite","name":"child","extends":"tile"}"#,
        r##"{"type":"variant","name":"bright","base":"child","palette":{"ink":"#ff0000"}}"##
    );
    let out = validate(&source, "earth", false);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("bright"));
}

#[test]
fn builtin_palette_and_css_variables_are_supported() {
    let source = r##"{"type":"palette","name":"local","colors":{"--ink":"#000","ink":"var(--ink)"}}
{"type":"sprite","name":"tile","size":[1,1],"palette":"local","regions":{"ink":{"rect":[0,0,1,1]}}}"##;
    let out = validate(source, "@grayscale", false);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn unused_colors_and_partial_alpha_are_checked() {
    for color in ["#ff0000", "#aabbcc80"] {
        let source =
            PASS.replace("\"ink\":\"#ABC\"", &format!("\"ink\":\"#ABC\",\"unused\":\"{color}\""));
        let out = validate(&source, "earth", false);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("unused"));
    }
}

#[test]
fn lock_uses_all_input_files_and_checks_after_swaps() {
    let dir = tempfile::tempdir().unwrap();
    let palettes = dir.path().join("palettes.pxl");
    let sprites = dir.path().join("sprites.pxl");
    std::fs::write(
        &palettes,
        r##"{"type":"palette","name":"earth","colors":{"ink":"#aabbcc"}}
{"type":"palette","name":"red","colors":{"ink":"#ff0000"}}"##,
    )
    .unwrap();
    std::fs::write(&sprites, r#"{"type":"sprite","name":"tile","size":[1,1],"palette":"earth","regions":{"ink":{"rect":[0,0,1,1]}}}"#).unwrap();
    let run = |swap| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
        command.args(["validate", "--json", "--palette-lock", "red"]).arg(&palettes).arg(&sprites);
        if swap {
            command.args(["--palette", "earth=red"]);
        }
        command.output().unwrap()
    };
    assert!(!run(false).status.success());
    let out = run(true);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}
