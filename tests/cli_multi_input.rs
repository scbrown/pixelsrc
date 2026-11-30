use std::{path::Path, process::Command};

fn render(inputs: &[&Path], output: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .args(inputs)
        .args(["--no-project", "-c", "scene", "-o"])
        .arg(output)
        .output()
        .unwrap()
}
const PALETTE: &str = r##"{type:"palette",name:"p",colors:{x:"#ff0000"}}"##;
const SPRITE: &str =
    r#"{type:"sprite",name:"dot",size:[1,1],palette:"p",regions:{x:{rect:[0,0,1,1]}}}"#;
const SCENE: &str = r#"{type:"composition",name:"scene",size:[1,1],layers:[{sprite:"dot"}]}"#;

#[test]
fn multiple_files_and_directories_share_a_registry_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.pxl");
    let b = dir.path().join("b.jsonl");
    let c = dir.path().join("c.pxl");
    std::fs::write(&a, PALETTE).unwrap();
    std::fs::write(&b, format!("{SPRITE}\n{SCENE}")).unwrap();
    std::fs::write(&c, PALETTE.replace("#ff0000", "#0000ff")).unwrap();
    for (inputs, expected) in [
        (vec![a.as_path(), b.as_path(), c.as_path()], [0, 0, 255, 255]),
        (vec![c.as_path(), b.as_path(), a.as_path()], [255, 0, 0, 255]),
        (vec![dir.path()], [0, 0, 255, 255]),
    ] {
        let output = dir.path().join("out.png");
        let result = render(&inputs, &output);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(image::open(output).unwrap().to_rgba8().get_pixel(0, 0).0, expected);
    }
}

#[test]
fn parse_errors_keep_the_original_file_and_line() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.pxl");
    let b = dir.path().join("broken.pxl");
    std::fs::write(&a, PALETTE).unwrap();
    std::fs::write(&b, "\n{type:'sprite',name:'bad',size:'wrong'}").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pxl"))
        .arg("render")
        .args([&a, &b])
        .arg("--strict")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    assert!(stderr.contains("broken.pxl:line 2"), "{stderr}");
    assert!(!stderr.contains("unexpected argument"), "{stderr}");
}

#[test]
fn includes_resolve_relative_to_the_declaring_source() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let a = dir.path().join("scene.pxl");
    let b = sub.join("dot.pxl");
    std::fs::write(&a, SCENE).unwrap();
    std::fs::write(sub.join("palette.pxl"), PALETTE).unwrap();
    std::fs::write(&b, SPRITE.replace("palette:\"p\"", "palette:\"@include:palette.pxl#p\""))
        .unwrap();
    let result = render(&[&a, &b], &dir.path().join("out.png"));
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("Warning"));
}

#[test]
fn missing_files_and_empty_directories_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    for input in [dir.path().to_path_buf(), dir.path().join("missing.pxl")] {
        let result = render(&[&input], &dir.path().join("out.png"));
        assert!(!result.status.success());
        assert!(!dir.path().join("out.png").exists());
    }
}

#[test]
fn missing_includes_only_affect_selected_sprites_and_follow_strictness() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let good = dir.path().join("good.pxl");
    let bad = sub.join("bad.pxl");
    std::fs::write(&good, format!("{PALETTE}\n{SPRITE}")).unwrap();
    std::fs::write(
        &bad,
        SPRITE
            .replace("name:\"dot\"", "name:\"bad\"")
            .replace("palette:\"p\"", "palette:\"@include:missing.pxl#p\""),
    )
    .unwrap();
    let all = sub.join("all.pxl");
    std::fs::write(
        &all,
        format!("{PALETTE}\n{SPRITE}\n{}", std::fs::read_to_string(&bad).unwrap()),
    )
    .unwrap();
    for inputs in [vec![&good, &bad], vec![&all]] {
        for selected in ["dot", "bad"] {
            for strict in [false, true] {
                let output = dir.path().join(format!("{selected}-{strict}.png"));
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_pxl"));
                cmd.arg("render")
                    .args(&inputs)
                    .args(["--no-project", "-s", selected, "-o"])
                    .arg(&output);
                if strict {
                    cmd.arg("--strict");
                }
                let result = cmd.output().unwrap();
                let stderr = String::from_utf8_lossy(&result.stderr);
                assert_eq!(
                    result.status.success(),
                    !(selected == "bad" && strict),
                    "{selected}/{strict}: {stderr}"
                );
                assert_eq!(output.exists(), result.status.success());
                if selected == "dot" {
                    assert!(!stderr.contains("missing.pxl"), "{stderr}");
                    assert_eq!(
                        image::open(&output).unwrap().to_rgba8().get_pixel(0, 0).0,
                        [255, 0, 0, 255]
                    );
                } else {
                    assert!(stderr.contains("missing.pxl"), "{stderr}");
                    assert!(stderr.contains("sub"), "{stderr}");
                    assert!(
                        stderr.contains(if strict { "Error:" } else { "Warning:" }),
                        "{stderr}"
                    );
                }
            }
        }
    }
}
