//! The guide printed by prime must contain executable, self-contained examples.
use std::process::{Command, Output};

fn blocks(document: &str, language: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = None;
    for line in document.lines() {
        if line == format!("```{language}") {
            assert!(current.is_none());
            current = Some(String::new());
        } else if line == "```" {
            if let Some(block) = current.take() {
                result.push(block);
            }
        } else if let Some(block) = current.as_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }
    assert!(current.is_none(), "unclosed example fence");
    result
}
fn success(output: Output, context: &str) {
    assert!(
        output.status.success(),
        "{context}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn every_primer_format_example_validates_and_renders() {
    for args in [vec!["prime"], vec!["prime", "--brief"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_pxl")).args(&args).output().unwrap();
        assert!(output.status.success());
        let document = String::from_utf8(output.stdout).unwrap();
        let examples = blocks(&document, "json5");
        assert!(!examples.is_empty());
        for (index, text) in examples.iter().enumerate() {
            let dir = tempfile::tempdir().unwrap();
            let input = dir.path().join("example.pxl");
            std::fs::write(&input, text).unwrap();
            let parsed = pixelsrc::parser::parse_stream(text.as_bytes());
            assert!(parsed.warnings.is_empty(), "example {index}: {:?}", parsed.warnings);
            success(
                Command::new(env!("CARGO_BIN_EXE_pxl"))
                    .arg("validate")
                    .arg(&input)
                    .output()
                    .unwrap(),
                text,
            );
            let mut rendered = 0;
            for object in parsed.objects {
                let value = serde_json::to_value(object).unwrap();
                let selector = match value["type"].as_str().unwrap() {
                    "sprite" | "variant" => "--sprite",
                    "composition" => "--composition",
                    "animation" => "--animation",
                    "palette" => continue,
                    kind => panic!("unhandled primer example type {kind}"),
                };
                let animation = selector == "--animation";
                let requires_ms = value["frame_durations"].as_array().is_some_and(|delays| {
                    delays.iter().any(|delay| delay.as_u64().is_some_and(|ms| ms % 10 != 0))
                });
                let path =
                    dir.path().join(if animation && !requires_ms { "out.gif" } else { "out.png" });
                let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
                command
                    .arg("render")
                    .arg(&input)
                    .arg(selector)
                    .arg(value["name"].as_str().unwrap())
                    .arg("-o")
                    .arg(&path);
                if animation {
                    command.arg(if requires_ms { "--apng" } else { "--gif" });
                }
                let output = command.output().unwrap();
                let stdout = String::from_utf8_lossy(&output.stdout);
                let saved: Vec<_> =
                    stdout.lines().filter_map(|line| line.strip_prefix("Saved: ")).collect();
                assert_eq!(saved.len(), 1, "example {index}, asset {}: {stdout}", value["name"]);
                let saved_path = std::path::PathBuf::from(saved[0]);
                assert!(saved_path.starts_with(dir.path()));
                let image = image::open(&saved_path).expect("rendered image must decode");
                assert!(image.width() > 0 && image.height() > 0);
                success(output, text);
                rendered += 1;
            }
            assert!(rendered > 0, "example {index} has nothing to render");
        }
        for config in blocks(&document, "toml") {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(dir.path().join("src/pxl")).unwrap();
            std::fs::write(dir.path().join("pxl.toml"), &config).unwrap();
            let coin = examples.iter().find(|example| example.contains("name:'coin'")).unwrap();
            std::fs::write(dir.path().join("src/pxl/coin.pxl"), coin).unwrap();
            if config.contains("palette = {") {
                // A palette-swap target needs the themes example its mapping names.
                let themes =
                    examples.iter().find(|example| example.contains("name:'site_dark'")).unwrap();
                std::fs::write(dir.path().join("src/pxl/themes.pxl"), themes).unwrap();
            }
            success(
                Command::new(env!("CARGO_BIN_EXE_pxl"))
                    .arg("build")
                    .current_dir(dir.path())
                    .output()
                    .unwrap(),
                "primer project build",
            );
            assert!(dir.path().join("build").is_dir());
        }
    }
}
