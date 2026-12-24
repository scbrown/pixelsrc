# analyze

Analyze Pixelsrc files and extract corpus metrics.

## Usage

```
pxl analyze [OPTIONS] [FILES]...
```

## Arguments

| Argument | Description |
|----------|-------------|
| `[FILES]...` | Files to analyze |

## Options

| Option | Description |
|--------|-------------|
| `--dir <DIR>` | Directory to scan for `.jsonl`/`.pxl` files |
| `-r, --recursive` | Include subdirectories when scanning a directory |
| `--format <FORMAT>` | Output format: `text` or `json` (default: `text`) |
| `-o, --output <OUTPUT>` | Write output to file instead of stdout |

## Description

The `analyze` command reports, across all the files it is given:

- File, sprite, palette, composition, animation and variant counts
- Token frequency: how many visible pixels each token has
- Token co-occurrence: how many sprites show both tokens of a pair
- Token families: tokens that share a name prefix, such as `skin` and `skin_shadow`
- Sprite dimensions (text output only)
- Average number of tokens per named palette

This is useful for understanding a corpus of sprites, training data analysis, or project auditing.

### How tokens are counted

Regions are resolved the way `pxl render` resolves them, including `extends`, `source` and
z-order, and each pixel of the sprite's canvas counts once, for the token on top. The counts
for one sprite match `pxl mask --count`.

- A region that is completely painted over is not counted.
- `_` counts the pixels that no region covers. It is left out of co-occurrence and families.
- `{skin}` and `skin` are the same token.
- Variants are counted but not measured, because they only recolor their base sprite.
- A sprite-level `transform` is not applied.

A sprite with no regions or no size has nothing to count, and a sprite that a later one with
the same name replaces is never drawn. These are reported as `Sprites not measured` in text
and `unmeasured_sprites` in JSON. A file in which nothing parses is listed as failed.

Equal counts are ordered by name, so the same files always give the same report.

## Examples

### Analyze single file

```bash
# Analyze one file
pxl analyze sprite.pxl
```

### Analyze directory

```bash
# Analyze all files in a directory
pxl analyze --dir assets/sprites

# Include subdirectories
pxl analyze --dir assets --recursive
```

### JSON output

```bash
# Get machine-readable output
pxl analyze --dir sprites --format json

# Save to file
pxl analyze --dir sprites --format json -o metrics.json
```

### Analyze multiple files

```bash
# Analyze specific files
pxl analyze player.pxl enemy.pxl items.pxl

# Use glob patterns
pxl analyze *.pxl
```

## Sample Output

Text format, from `pxl analyze examples/coin.pxl`:

```
Pixelsrc Analysis Report
========================
Files analyzed: 1
Total sprites: 1
Total palettes: 1
Total animations: 2

TOKEN FREQUENCY (top 10)
────────────────────────
  gold               38  (59.4%)
  _                  12  (18.8%)
  shadow              5  (7.8%)
  shine               5  (7.8%)
  dark                4  (6.2%)

TOKEN CO-OCCURRENCE (top 5 pairs)
─────────────────────────────────
  dark + gold            1 sprites
  dark + shadow          1 sprites
  dark + shine           1 sprites
  gold + shadow          1 sprites
  gold + shine           1 sprites

DIMENSIONS
──────────
    8x8         1 sprites (100%)

PALETTE PATTERNS
────────────────
  Avg tokens/palette:    5.0
```

JSON format for the same file, with the lists shortened:

```json
{
  "files_analyzed": 1,
  "files_failed": 0,
  "total_sprites": 1,
  "unmeasured_sprites": 0,
  "total_palettes": 1,
  "total_compositions": 0,
  "total_animations": 2,
  "total_variants": 0,
  "unique_tokens": 5,
  "total_token_occurrences": 64,
  "top_tokens": [
    {"token": "gold", "count": 38, "percentage": 59.375},
    {"token": "_", "count": 12, "percentage": 18.75}
  ],
  "co_occurrence": [
    {"token1": "dark", "token2": "gold", "sprites": 1}
  ],
  "token_families": [],
  "avg_palette_size": 5.0
}
```

JSON lists the top 10 tokens, pairs and families. `avg_palette_size` is `null` when the files
define no named palette.

## Use Cases

- **Corpus analysis**: Understand patterns in sprite collections
- **Training data audit**: Verify AI training data quality
- **Project metrics**: Track sprite counts and dimensions
- **Documentation**: Generate statistics for project READMEs

## See Also

- [mask](mask.md) - Token counts and positions for one sprite
- [explain](explain.md) - Detailed explanation of single file
- [validate](validate.md) - Check files for errors
- [diff](diff.md) - Compare two files
