# validate

Validate Pixelsrc files for errors and common mistakes.

## Usage

```
pxl validate [OPTIONS] [FILES]...
```

## Arguments

| Argument | Description |
|----------|-------------|
| `[FILES]...` | Files to validate (omit if using `--stdin`) |

## Options

| Option | Description |
|--------|-------------|
| `--stdin` | Read input from stdin |
| `--strict` | Treat warnings as errors |
| `--json` | Output as JSON |
| `--palette-lock NAME` | Reject colors outside a named palette (or `@builtin`) |
| `--palette FROM=TO` | Check a named palette replacement; repeat for multiple swaps |

## Description

The `validate` command checks Pixelsrc files for:
- Syntax errors
- Missing palette references
- Invalid color values
- Undefined tokens in regions
- Invalid shape coordinates
- Invalid `path` syntax, including the parser cause and supported commands (`M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `S/s`, `Q/q`, `T/t`, `A/a`, `Z/z`)
- Other structural issues

By default, the command distinguishes between errors (which cause a non-zero exit) and warnings (informational only). Use `--strict` to treat all issues as errors.

## Examples

<!-- DEMOS cli/validate#valid -->
**Valid File Example**

A properly structured file passes validation without errors.

<div class="demo-source">

```jsonl
{"type": "palette", "name": "valid", "colors": {"_": "#00000000", "x": "#ff0000"}}
{"type": "sprite", "name": "dot", "size": [1, 1], "palette": "valid", "regions": {"x": {"rect": [0, 0, 1, 1], "z": 0}}}
```

</div>

<div class="demo-container" data-demo="valid">
</div>

```bash
pxl validate dot.pxl
# ✓ dot.pxl: valid
```
<!-- /DEMOS -->

<!-- DEMOS cli/validate#error -->
**Validation Error Example**

Files with errors show detailed diagnostic messages.

<div class="demo-source">

```jsonl
{"type": "sprite", "name": "broken", "size": [3, 1], "palette": "missing", "regions": {"x": {"rect": [0, 0, 1, 1], "z": 0}, "y": {"rect": [1, 0, 1, 1], "z": 0}, "z": {"rect": [2, 0, 1, 1], "z": 0}}}
```

</div>

<div class="demo-container" data-demo="error">
</div>

```bash
pxl validate broken.pxl
# error: sprite 'broken' references undefined palette 'missing'
# error: undefined tokens in regions: x, y, z
```
<!-- /DEMOS -->

### Basic validation

```bash
# Validate a single file
pxl validate sprite.pxl

# Validate multiple files
pxl validate *.pxl

# Validate with glob pattern
pxl validate assets/**/*.pxl
```

### Strict mode

```bash
# Fail on any warnings (useful in CI)
pxl validate --strict sprite.pxl
```

### JSON output

```bash
# Get machine-readable output
pxl validate --json sprite.pxl

# Pipe to jq for filtering
pxl validate --json sprite.pxl | jq '.errors'
```

### Stdin input

```bash
# Validate piped content
cat sprite.pxl | pxl validate --stdin

# Validate generated content
pxl scaffold sprite --name test --size 16x16 | pxl validate --stdin
```

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | All files valid (no errors) |
| 1 | Validation errors found |
| 2 | Validation warnings found (only with `--strict`) |

## Common Errors

### Undefined token

```
Error: undefined token 'xyz' in regions
```

The regions reference a token that isn't defined in the palette.

### Invalid shape coordinates

```
Error: rect extends beyond sprite bounds at [10, 0, 5, 5]
```

Shape coordinates must fall within the sprite's defined size.

### Missing palette

```
Error: sprite 'hero' references undefined palette 'colors'
```

The sprite uses a palette that doesn't exist in the file or includes.

## See Also

- [fmt](fmt.md) - Format files for consistent style
- [suggest](suggest.md) - Get fix suggestions for errors
- [explain](explain.md) - Get detailed explanations of objects

## Validate a replacement palette

```bash
pxl validate themes.pxl --palette site_dark=site_light
```

Unknown FROM or TO names fail validation. The replacement must supply every token
used by sprites and their variants, including those referenced by compositions.
Missing tokens are listed by name and cause a nonzero exit, as they do during
rendering. Unused colors in FROM do not require matching entries in TO.

## Locking sprite colors to a palette

Use a palette lock to keep artwork within a shared color set:

```bash
pxl validate art.pxl --palette-lock earth
pxl validate palettes.pxl sprites.pxl --palette-lock earth --json
pxl validate art.pxl --palette-lock @grayscale
```

Define the named palette in the input files (or select a built-in with `@`).
The lock compares resolved RGBA colors, rather than token names or color spelling:
`#abc` and `#AABBCC` are equivalent. Inline palettes, inherited sprites, and
variant overrides are checked, including unused entries in their effective palettes.
CSS variables and palette ramps are resolved before comparison. Fully transparent
colors are allowed; partially transparent colors must match the lock exactly.
Palette swaps requested with `--palette FROM=TO` are applied before the lock check.

For example, this sprite passes `--palette-lock earth`:

```jsonl
{"type":"palette","name":"earth","colors":{"soil":"#aabbcc"}}
{"type":"sprite","name":"tile","size":[1,1],"palette":{"ink":"#ABC"},"regions":{"ink":{"rect":[0,0,1,1]}}}
```

Changing `ink` to `#ff0000` fails with a diagnostic naming the sprite, token,
color, and locked palette. An unknown lock name also fails. These errors produce
a non-zero exit status without requiring `--strict`, and are included in JSON
output with `"valid": false`. Supply all palette and sprite definitions as inputs;
the lock does not load definitions from project imports automatically.
