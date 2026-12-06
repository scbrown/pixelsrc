# agent

Access structured diagnostics, token completions and grid position information. Run a subcommand with `--help` for its options.

## Usage

Help output from `pxl agent --help`:

```text
Agent-mode validation and diagnostics (for AI/CLI integration)

Usage: pxl agent <COMMAND>

Commands:
  verify       Verify content and return structured diagnostics
  completions  Get token completions at a position
  position     Get grid position information
  help         Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## Example

```bash
pxl agent verify sprite.pxl --strict
```

## verify

```text
Verify content and return structured diagnostics

Usage: pxl agent verify [OPTIONS] [FILE]

Arguments:
  [FILE]  Input file to verify (omit for stdin)

Options:
      --stdin   Read from stdin
      --strict  Treat warnings as errors
  -h, --help    Print help
```

## completions

```text
Get token completions at a position

Usage: pxl agent completions [OPTIONS] [FILE]

Arguments:
  [FILE]  Input file

Options:
      --stdin                  Read from stdin
      --line <LINE>            Line number (1-indexed) [default: 1]
      --character <CHARACTER>  Character position (0-indexed) [default: 0]
  -h, --help                   Print help
```

## position

```text
Get grid position information

Usage: pxl agent position [OPTIONS] --line <LINE> --character <CHARACTER> [FILE]

Arguments:
  [FILE]  Input file

Options:
      --stdin                  Read from stdin
      --line <LINE>            Line number (1-indexed)
      --character <CHARACTER>  Character position (0-indexed)
  -h, --help                   Print help
```
