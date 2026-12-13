//! Guard: every `pxl ...` command shown in the book must parse with the real CLI.
//!
//! Extracts `pxl` invocations from fenced code blocks and inline code spans in
//! `docs/book/src/**/*.md` and runs each through the clap definition of the
//! `pxl` binary. A line fails when clap rejects a subcommand, a flag, a
//! combination of flags, or a value. Missing required arguments are
//! tolerated, since examples often show a command without its input file.

use clap::error::ErrorKind;
use clap::CommandFactory;
use pixelsrc::cli::Cli;
use std::fs;
use std::path::{Path, PathBuf};

/// Skip only features absent from this build. LSP is enabled by default.
const FEATURE_GATED_SUBCOMMANDS: &[&str] = &[
    #[cfg(not(feature = "lsp"))]
    "lsp",
    #[cfg(not(feature = "mcp"))]
    "mcp",
];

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

/// One shell line split into pipeline stages, ignoring pipes inside quotes.
/// Scanning stops at an unquoted `#` that starts a word (a shell comment).
struct ShellLine<'a> {
    stages: Vec<&'a str>,
    /// An unescaped backslash outside single quotes ends the line, so the
    /// command continues on the next line. A backslash in a comment, inside
    /// single quotes, or itself escaped (`\\`) does not continue it.
    continues: bool,
}

fn shell_line(cmd: &str) -> ShellLine<'_> {
    let mut stages = Vec::new();
    let mut start = 0;
    let mut quote = None;
    let mut continues = false;
    // `#` starts a comment only at the start of a word: after unescaped
    // whitespace, a pipe, or the start of the line (`a\ #b` is one word).
    let mut word_start = true;
    let mut chars = cmd.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' if quote != Some('\'') => {
                if chars.next().is_none() {
                    continues = true;
                }
                word_start = false;
            }
            q if quote == Some(q) => {
                quote = None;
                word_start = false;
            }
            _ if quote.is_some() => continue,
            '\'' | '"' => {
                quote = Some(c);
                word_start = false;
            }
            '#' if word_start => {
                stages.push(&cmd[start..i]);
                return ShellLine { stages, continues: false };
            }
            '|' => {
                stages.push(&cmd[start..i]);
                start = i + 1;
                word_start = true;
            }
            c => word_start = c.is_whitespace(),
        }
    }
    stages.push(&cmd[start..]);
    ShellLine { stages, continues }
}

/// Collect each pxl stage, ignoring pipes inside quoted arguments and comments.
fn collect_commands(out: &mut Vec<Example>, file: &Path, line: usize, cmd: &str) {
    for stage in shell_line(cmd).stages {
        let stage = stage.trim();
        if stage.starts_with("pxl ") {
            out.push(Example { file: file.to_path_buf(), line, text: stage.to_string() });
        }
    }
}

/// Inline code spans, CommonMark style: a run of N backticks opens a span
/// that the next run of exactly N closes (``` ``a `b` c`` ```). An unmatched
/// run is literal text.
fn code_spans(line: &str) -> Vec<&str> {
    let b = line.as_bytes();
    let run = |mut i: usize| {
        let s = i;
        while i < b.len() && b[i] == b'`' {
            i += 1;
        }
        i - s
    };
    let mut spans = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'`' {
            i += 1;
            continue;
        }
        let n = run(i);
        let open_end = i + n;
        let mut j = open_end;
        i = open_end;
        while j < b.len() {
            if b[j] != b'`' {
                j += 1;
                continue;
            }
            let m = run(j);
            if m == n {
                spans.push(line[open_end..j].trim());
                i = j + m;
                break;
            }
            j += m;
        }
    }
    spans
}

fn extract(file: &Path, src: &str) -> Vec<Example> {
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
            let (start, mut cmd) = pending.take().unwrap_or((lineno, String::new()));
            // Scan the line as written: a backslash in a comment, an escaped
            // `\\`, or one followed by a space (`\ `) does not continue it.
            // Join exactly as the shell does: drop only the backslash and the
            // newline, keeping the whitespace on both sides.
            cmd.push_str(if cmd.is_empty() { strip_prompt(raw) } else { raw });
            if shell_line(&cmd).continues {
                cmd.pop();
                pending = Some((start, cmd));
            } else {
                collect_commands(&mut out, file, start, &cmd);
            }
        } else {
            for span in code_spans(raw) {
                collect_commands(&mut out, file, lineno, span);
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
        ErrorKind::UnknownArgument
        | ErrorKind::InvalidSubcommand
        | ErrorKind::InvalidValue
        | ErrorKind::ArgumentConflict
        | ErrorKind::ValueValidation => {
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
        for ex in extract(file, &fs::read_to_string(file).unwrap()) {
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

#[test]
fn guard_checks_pipeline_stages() {
    let src = r#"```bash
$ echo 'x | pxl ignored' | pxl validate --bad-flag | cat
pxl render a.pxl | \
    pxl unknown # | pxl ignored
```
Try `cat a.pxl | pxl validate --stdin`.
"#;
    let examples = extract(Path::new("example.md"), src);
    assert_eq!(examples.len(), 4);
    assert_eq!(examples[0].line, 2);
    assert_eq!(examples[0].text, "pxl validate --bad-flag");
    assert!(rejection(&examples[0].text).is_some());
    assert!(rejection(&examples[1].text).is_none());
    assert!(rejection(&examples[2].text).is_some());
    assert!(rejection(&examples[3].text).is_none());
}

#[test]
fn guard_rejects_conflicts_and_invalid_values() {
    assert!(rejection("pxl render a.pxl --gif --spritesheet").is_some());
    assert!(rejection("pxl render a.pxl --scale nope").is_some());
}

#[test]
fn guard_continues_only_on_an_unescaped_backslash() {
    let src = r#"```bash
# render the sheet \
pxl validate --bad-flag
echo \\
pxl show --bad-flag
echo \<SP>
pxl explain --bad-flag
pxl render a.pxl \
    --scale 2
```
"#
    .replace("<SP>", " ");
    let examples = extract(Path::new("example.md"), &src);
    let texts: Vec<String> =
        examples.iter().map(|e| e.text.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(
        texts,
        [
            "pxl validate --bad-flag",
            "pxl show --bad-flag",
            "pxl explain --bad-flag",
            "pxl render a.pxl --scale 2"
        ]
    );
    assert!(src.contains("echo \\ \n"), "the escaped-space line keeps its trailing space");
    assert_eq!(examples[0].line, 3);
    assert_eq!(examples[1].line, 5);
    assert_eq!(examples[2].line, 7);
    assert_eq!(examples[3].line, 8);
    for ex in &examples[..3] {
        assert!(rejection(&ex.text).is_some(), "{}", ex.text);
    }
}

#[test]
fn guard_reads_double_backtick_spans_and_escaped_hash() {
    let src = r#"Use ``pxl validate --bad-flag`` or ``cat a.pxl | pxl show --bad-flag``.
An unmatched `` run is text, then `pxl explain --bad-flag`.
```bash
echo color\ #fff | pxl validate --bad-flag
echo hi # | pxl validate --bad-flag
```
"#;
    let examples = extract(Path::new("example.md"), src);
    let texts: Vec<&str> = examples.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "pxl validate --bad-flag",
            "pxl show --bad-flag",
            "pxl explain --bad-flag",
            "pxl validate --bad-flag"
        ]
    );
    assert_eq!(examples[3].line, 4);
    for ex in &examples {
        assert!(rejection(&ex.text).is_some(), "{}", ex.text);
    }
}

#[test]
fn guard_joins_continuations_exactly_like_the_shell() {
    // `color\` + newline + `#fff` is the one word `color#fff`, so the pipe is
    // live; with a space before the backslash, `#fff` starts a comment.
    let src = "```bash\necho color\\\n#fff | pxl validate --bad-flag\necho color \\\n#fff | pxl show --bad-flag\n```\n";
    let examples = extract(Path::new("example.md"), src);
    let texts: Vec<&str> = examples.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["pxl validate --bad-flag"]);
    assert_eq!(examples[0].line, 2);
    assert!(rejection(&examples[0].text).is_some());
}
