//! Every source file we ship as an example must pass `pxl validate --strict`.
//!
//! Files are found by walking the directories below, so a new example is
//! checked without being listed here. An intended exception is a named entry
//! in `EXCEPTIONS` with a reason; an entry that no longer matches anything
//! fails the test, so the list cannot go stale.

use pixelsrc::validate::Validator;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Directories whose `.pxl` and `.jsonl` files are meant to be copied.
const SHIPPED_DIRS: &[&str] = &["examples", "docs/assets", "website/public/examples"];

/// (file, issue type, start of the issue's context or message, reason)
type Exception = (&'static str, &'static str, &'static str, &'static str);

const CLIPPED: &str = "the art runs past the canvas edge and is clipped there";
const SPARE_COLOR: &str = "the palette keeps a color that no sprite uses";
const NEGATIVE_SCALE: &str =
    "shows the documented flip by negative scale, which keyframes do not support yet";

const FLIP: &str = "examples/demos/css/transforms/flip.jsonl";
const HEAD: &str = "examples/iso-prototype/reference-head.pxl";
const FACE: &str = "examples/iso-prototype/simple-face.pxl";

const EXCEPTIONS: &[Exception] = &[
    (FLIP, "range_validation", "animation 'flip_horizontal'", NEGATIVE_SCALE),
    (FLIP, "range_validation", "animation 'flip_vertical'", NEGATIVE_SCALE),
    (FLIP, "range_validation", "animation 'flip_both'", NEGATIVE_SCALE),
    (FLIP, "range_validation", "animation 'mirror_walk'", NEGATIVE_SCALE),
    (
        "examples/demos/css/transforms/translate.jsonl",
        "range_validation",
        "animation 'slide_down'",
        "shows the documented translateY(), which keyframes do not support yet",
    ),
    (
        "examples/demos/palette_cycling/ping_pong.jsonl",
        "unused_token",
        "palette \"glow_pal\"",
        "only the palette cycle uses these colors, and the check looks at regions",
    ),
    ("examples/banner_pxl.jsonl", "unused_token", "palette \"banner\"", SPARE_COLOR),
    (
        "examples/demos/composition/background_fill.jsonl",
        "unused_token",
        "palette \"bg_pal\"",
        SPARE_COLOR,
    ),
    (
        "examples/demos/composition/blend_modes.jsonl",
        "unused_token",
        "palette \"blend_demo_pal\"",
        SPARE_COLOR,
    ),
    (
        "examples/demos/composition/multi_sprite.jsonl",
        "unused_token",
        "palette \"scene_pal\"",
        SPARE_COLOR,
    ),
    (
        "examples/demos/composition/positioning.jsonl",
        "unused_token",
        "palette \"pos_pal\"",
        SPARE_COLOR,
    ),
    ("examples/nested_ui.jsonl", "unused_token", "palette \"ui_pal\"", SPARE_COLOR),
    (
        "examples/demos/antialias/config.jsonl",
        "out_of_canvas",
        "sprite \"config_overrides\"",
        CLIPPED,
    ),
    (HEAD, "out_of_canvas", "sprite \"hair_curly\"", CLIPPED),
    (HEAD, "out_of_canvas", "sprite \"beard_sailor\"", CLIPPED),
    (
        HEAD,
        "unused_token",
        "palette \"head_pal_redhead\"",
        "a full recolor of the head palette, but only the bare head uses it",
    ),
    (FACE, "out_of_canvas", "sprite \"simple_sailor_beard\"", CLIPPED),
    (FACE, "unused_token", "palette \"face_pal\"", SPARE_COLOR),
    (
        "examples/iso-prototype/vault-dweller-large.pxl",
        "out_of_canvas",
        "sprite \"vault-dweller-large\"",
        CLIPPED,
    ),
    (
        "examples/iso-prototype/vault-dweller-speaking.pxl",
        "out_of_canvas",
        "sprite \"vault-dweller-speaking\"",
        CLIPPED,
    ),
    ("examples/jeff_goldblum_popart.pxl", "unused_token", "palette \"goldblum-pop\"", SPARE_COLOR),
    (
        "examples/skull/skull.pxl",
        "out_of_canvas",
        "sprite \"skull_cranium\"",
        "the light mask reaches past the canvas; the outline bounds the skull",
    ),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "pxl" || e == "jsonl") {
            out.push(path);
        }
    }
}

#[test]
fn shipped_examples_pass_strict_validation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut problems = Vec::new();
    let mut used = BTreeSet::new();

    for dir in SHIPPED_DIRS {
        let mut files = Vec::new();
        sources(&root.join(dir), &mut files);
        assert!(!files.is_empty(), "no examples found in {dir}");
        files.sort();
        for path in files {
            let file = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            // One validator per file, as when a reader validates a copied file.
            let mut validator = Validator::new();
            validator.validate_file(&path).unwrap_or_else(|e| panic!("{file}: {e}"));
            for issue in validator.into_issues() {
                let kind = issue.issue_type.to_string();
                let about = issue.context.as_deref().unwrap_or(&issue.message);
                let exception = EXCEPTIONS
                    .iter()
                    .position(|e| e.0 == file && e.1 == kind && about.starts_with(e.2));
                if let Some(index) = exception {
                    used.insert(index);
                } else {
                    problems.push(format!(
                        "{file}:{}: {kind}: {} ({about})",
                        issue.line, issue.message
                    ));
                }
            }
        }
    }

    for (index, (file, kind, about, reason)) in EXCEPTIONS.iter().enumerate() {
        if !used.contains(&index) {
            problems.push(format!(
                "{file}: remove the unused exception for {kind}, {about} ({reason})"
            ));
        }
    }
    assert!(problems.is_empty(), "shipped examples have issues:\n{}", problems.join("\n"));
}

const REPEATED_KEY: &str = r##"{ type: "palette", name: "p", colors: { _: "transparent", a: "#ff0000" } }
{ type: "sprite", name: "dot", size: [2, 1], palette: "p", regions: {
  a: { points: [[0, 0]] },
  a: { points: [[1, 0]] },
} }
"##;

/// Render a sprite with a repeated region key; also report if a file was written.
fn render_repeated_key(strict: bool) -> (Output, bool) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("repeated.pxl");
    let output = dir.path().join("dot.png");
    fs::write(&input, REPEATED_KEY).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pxl"));
    command.arg("render").arg(&input).arg("-o").arg(&output);
    if strict {
        command.arg("--strict");
    }
    let result = command.output().unwrap();
    (result, output.exists())
}

#[test]
fn render_warns_about_repeated_region_key() {
    let (result, rendered) = render_repeated_key(false);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success() && rendered, "{stderr}");
    assert!(stderr.starts_with("Warning: "), "{stderr}");
    assert!(stderr.contains("Duplicate region key 'a' in sprite 'dot', using latest"), "{stderr}");
}

#[test]
fn strict_render_refuses_repeated_region_key() {
    let (result, rendered) = render_repeated_key(true);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success() && !rendered, "{stderr}");
    assert!(stderr.contains("Error: "), "{stderr}");
    assert!(stderr.contains("Duplicate region key 'a' in sprite 'dot', using latest"), "{stderr}");
}
