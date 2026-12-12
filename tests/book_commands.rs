//! Guard: every `pxl ...` command shown in the book must parse with the real CLI.
//!
//! Extracts `pxl` invocations from fenced code blocks and inline code spans in
//! `docs/book/src/**/*.md` and runs each through the clap definition of the
//! `pxl` binary. A line fails when clap rejects a subcommand, a flag, or a
//! value from a fixed set (e.g. `--antialias`). Missing required arguments are
//! tolerated, since examples often show a command without its input file.

use clap::error::ErrorKind;
use clap::CommandFactory;
use pixelsrc::cli::Cli;
use std::fs;
use std::path::{Path, PathBuf};

/// Commands documented in the book that clap cannot see in a default build.
/// `lsp` and `mcp` sit behind cargo features; their pages state the gate.
const FEATURE_GATED_SUBCOMMANDS: &[&str] = &["lsp", "mcp"];

fn book_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/book/src")
}

fn markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.path());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            markdown_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
}

/// A `pxl` command line found in the book, with its source location.
struct Example {
    file: PathBuf,
    line: usize,
    text: String,
}

fn strip_prompt(line: &str) -> &str {
    let t = line.trim_start();
    t.strip_prefix("$ ").unwrap_or(t)
}

fn extract(file: &Path) -> Vec<Example> {
    let src = fs::read_to_string(file).unwrap();
    let mut out = Vec::new();
    let mut in_fence = false;
    // Untagged and `text` fences hold program output and usage synopses
    // (`pxl palettes <COMMAND>`, `pxl 0.1.0`), not commands to run.
    let mut check_fence = false;
    let mut pending: Option<(usize, String)> = None;

    for (idx, raw) in src.lines().enumerate() {
        let lineno = idx + 1;
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            if in_fence {
                let lang = trimmed.trim_start_matches(['`', '~']).trim();
                check_fence = !lang.is_empty() && lang != "text";
            }
            pending = None;
            continue;
        }
        if in_fence {
            if !check_fence {
                continue;
            }
            if let Some((start, mut acc)) = pending.take() {
                let body = raw.trim();
                if let Some(rest) = body.strip_suffix('\\') {
                    acc.push(' ');
                    acc.push_str(rest);
                    pending = Some((start, acc));
                } else {
                    acc.push(' ');
                    acc.push_str(body);
                    out.push(Example { file: file.to_path_buf(), line: start, text: acc });
                }
                continue;
            }
            let cmd = strip_prompt(raw);
            if cmd.starts_with("pxl ") {
                let cmd = cmd.trim_end();
                if let Some(rest) = cmd.strip_suffix('\\') {
                    pending = Some((lineno, rest.to_string()));
                } else {
                    out.push(Example {
                        file: file.to_path_buf(),
                        line: lineno,
                        text: cmd.to_string(),
                    });
                }
            }
        } else {
            // Inline code spans: `pxl ...`
            let mut rest = raw;
            while let Some(start) = rest.find("`pxl ") {
                let after = &rest[start + 1..];
                let Some(end) = after.find('`') else { break };
                out.push(Example {
                    file: file.to_path_buf(),
                    line: lineno,
                    text: after[..end].to_string(),
                });
                rest = &after[end + 1..];
            }
        }
    }
    out
}

/// Rewrite usage placeholders so they parse as ordinary arguments: `<name>`
/// becomes a value and optional `[OPTIONS]`-style groups are dropped.
fn fill_placeholders(cmd: &str) -> String {
    let mut out = String::new();
    let mut rest = cmd;
    while let Some(c) = rest.chars().next() {
        let close = match c {
            '<' => '>',
            '[' => ']',
            _ => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            }
        };
        let at_word_start = out.is_empty() || out.ends_with(' ') || out.ends_with('=');
        match rest.find(close) {
            Some(end) if at_word_start && !rest[1..end].contains(' ') && end > 1 => {
                if c == '<' {
                    out.push('1');
                }
                rest = &rest[end + 1..];
            }
            _ => {
                out.push(c);
                rest = &rest[1..];
            }
        }
    }
    out
}

/// Split a command line into words, honoring simple quoting, and stop at the
/// first shell operator, redirection, or comment.
fn words(cmd: &str) -> Vec<String> {
    let cmd = fill_placeholders(cmd);
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has_word = false;
    for c in cmd.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    has_word = true;
                }
                ' ' | '\t' => {
                    if has_word {
                        words.push(std::mem::take(&mut cur));
                        has_word = false;
                    }
                }
                '|' | ';' | '&' | '>' | '<' => {
                    // `2>` and `1>`: the fd number is not an argument.
                    if c == '>' && has_word && cur.chars().all(|d| d.is_ascii_digit()) {
                        has_word = false;
                    }
                    break;
                }
                '#' if !has_word => break,
                _ => {
                    cur.push(c);
                    has_word = true;
                }
            },
        }
    }
    if has_word {
        words.push(cur);
    }
    words
}

/// Returns a description of why clap rejects `cmd`, or `None` if it parses
/// (or fails only for reasons an abbreviated example is allowed to have).
fn rejection(cmd: &str) -> Option<String> {
    // Shell variables (`--frame $i`) stand for a value the reader supplies.
    let argv: Vec<String> =
        words(cmd).into_iter().map(|w| if w.contains('$') { "1".to_string() } else { w }).collect();
    if argv.len() < 2 || argv[0] != "pxl" {
        return None;
    }
    if FEATURE_GATED_SUBCOMMANDS.contains(&argv[1].as_str()) {
        return None;
    }
    let err = Cli::command().try_get_matches_from(&argv).err()?;
    // Prose like "the way `pxl render --sprite` does" names a flag without
    // its value; that is not a broken command.
    if err.kind() == ErrorKind::InvalidValue && argv.last().is_some_and(|w| w.starts_with('-')) {
        return None;
    }
    match err.kind() {
        ErrorKind::UnknownArgument | ErrorKind::InvalidSubcommand | ErrorKind::InvalidValue => {
            let msg = err.to_string();
            let first = msg.lines().next().unwrap_or("").trim().to_string();
            Some(first)
        }
        _ => None,
    }
}

#[test]
fn book_pxl_commands_parse() {
    let mut files = Vec::new();
    markdown_files(&book_dir(), &mut files);
    assert!(!files.is_empty(), "no book pages found");

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut checked = 0;
    let mut failures = Vec::new();
    for file in &files {
        for ex in extract(file) {
            checked += 1;
            if let Some(why) = rejection(&ex.text) {
                let rel = ex.file.strip_prefix(root).unwrap_or(&ex.file);
                failures.push(format!("{}:{}: `{}`\n    {}", rel.display(), ex.line, ex.text, why));
            }
        }
    }
    assert!(checked > 100, "expected many pxl examples in the book, found {checked}");
    assert!(
        failures.is_empty(),
        "{} of {} book command examples are rejected by the CLI:\n{}",
        failures.len(),
        checked,
        failures.join("\n")
    );
}

#[test]
fn guard_rejects_unknown_flags_and_subcommands() {
    assert!(rejection("pxl render a.pxl --spritesheet --atlas json").is_some());
    assert!(rejection("pxl grid sprite.pxl").is_some());
    assert!(rejection("pxl render a.pxl --antialias nope").is_some());
    assert!(rejection("pxl show a.pxl --name hero").is_some());
    assert!(rejection("pxl render a.pxl -o out.png --scale 4").is_none());
    assert!(rejection("pxl render a.pxl --format atlas | jq .").is_none());
    assert!(rejection("pxl render").is_none());
    assert_eq!(
        words("pxl render a.pxl --scale 4 > log"),
        ["pxl", "render", "a.pxl", "--scale", "4"]
    );
    assert_eq!(words("pxl validate a.pxl 2>&1"), ["pxl", "validate", "a.pxl"]);
    assert!(rejection("pxl show a.pxl --animation walk --frame $i").is_none());
    assert!(rejection("pxl palettes show gameboy").is_none());
    assert!(rejection("pxl build [OPTIONS]").is_none());
    assert!(rejection("pxl render -c <name>").is_none());
    assert!(rejection("pxl render --sprite").is_none());
    assert!(rejection("pxl build src/ -o dist/").is_some());
}
