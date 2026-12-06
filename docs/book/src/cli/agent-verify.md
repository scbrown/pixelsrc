# agent-verify

Verify content for AI agents and return JSON. Read from stdin or pass `--content`; optional flags include CSS color resolution and animation timing analysis.

## Usage

Help output from `pxl agent-verify --help`:

```text
Verify pixelsrc content for AI agents (returns JSON)

Provides a structured verification API for AI agents with additional features like CSS color resolution and timing function analysis.

Usage: pxl agent-verify [OPTIONS]

Options:
      --stdin
          Read input from stdin (default behavior)

      --content <CONTENT>
          Content to verify (alternative to stdin)

      --strict
          Treat warnings as errors

      --grid-info
          Include grid coordinate info for each sprite

      --suggest-tokens
          Include token suggestions for completion

      --resolve-colors
          Resolve CSS variables and color-mix() to computed hex values

      --analyze-timing
          Analyze timing functions in animations

  -h, --help
          Print help (see a summary with '-h')
```

## Example

```bash
pxl agent-verify --stdin < sprite.pxl
```
