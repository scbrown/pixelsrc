# render

Render sprites from a Pixelsrc file to PNG, GIF, APNG, animated WebP, or atlas formats.

## Usage

```
pxl render [OPTIONS] <INPUT>...
```

## Arguments

| Argument | Description |
|----------|-------------|
| `<INPUT>...` | Input files or directories (`.pxl` or `.jsonl`), loaded in argument order |

## Options

<!-- Options transcribed from `pxl render --help`. -->

| Option | Description |
|--------|-------------|
| `--palette <PALETTE>` | Replace a named palette (repeatable FROM=TO) |
| `-o, --output <OUTPUT>` | Output file or directory (see Output Naming below) |
| `-s, --sprite <SPRITE>` | Only render the sprite with this name |
| `-c, --composition <COMPOSITION>` | Only render the composition with this name |
| `--strict` | Strict mode: treat warnings as errors |
| `--scale <SCALE>` | Scale output by integer factor (1-128, default: 1) |
| `--gif` | Output as animated GIF (requires animation in input) |
| `--apng` | Output as lossless animated PNG with full alpha |
| `--webp` | Output as lossless animated WebP with full alpha |
| `--spritesheet` | Output as spritesheet (horizontal strip of all frames) |
| `--emoji` | Output as emoji art to terminal (for quick preview) |
| `--animation <ANIMATION>` | Select a specific animation by name |
| `--format <FORMAT>` | Output format: atlas, atlas-aseprite, atlas-godot, atlas-unity, atlas-libgdx |
| `--max-size <MAX_SIZE>` | Maximum atlas size (e.g., "512x512", "1024x1024") |
| `--padding <PADDING>` | Padding between sprites in atlas (pixels) [default: 0] |
| `--power-of-two` | Force power-of-two dimensions for atlas |
| `--nine-slice <NINE_SLICE>` | Render nine-slice sprite to target size (e.g., "64x32") Requires sprite to have nine_slice attribute defined |
| `--antialias <ANTIALIAS>` | Apply antialiasing: nearest (passthrough), scale2x, hq2x, hq4x, xbr2x, xbr4x, or aa-blur (Gaussian blur with semantic masking) |
| `--aa-strength <AA_STRENGTH>` | Antialiasing strength 0.0-1.0 (default: 0.5) |
| `--anchor-mode <ANCHOR_MODE>` | Handle anchors during antialiasing: preserve (default, keep crisp), reduce (25% strength), or normal (full strength) |
| `--no-semantic-aa` | Disable semantic awareness (apply antialiasing globally without role-based decisions) |
| `--gradient-shadows` | Enable gradient smoothing for shadow/highlight transitions (DerivesFrom relationships) |
| `--no-project` | Disable project context detection (skip pxl.toml lookup) |
| `--frames <FRAMES>` | Bake a particle system to this many frames (PNG per frame, or a GIF with --gif). Selects the particle by --sprite, or bakes all |
| `--canvas <CANVAS>` | Canvas size for particle baking, "WxH" (default: 32x32) |
| `--origin <ORIGIN>` | Emitter origin for particle baking, "X,Y" (default: bottom-center) |
| `--fps <FPS>` | Frames per second for keyframe animations or baked particle GIFs (default: 10) |
| `-h, --help` | Print help (see a summary with '-h') |

## Output Naming

If `--output` is omitted:
- Single sprite: `{input}_{sprite}.png`
- Multiple sprites: `{input}_{sprite}.png` for each

If `--output` is a file, naming counts the sprites and compositions selected for this invocation:

- Single output: uses the exact filename, including when `--sprite` skips compositions in the input
- Multiple outputs: `{output}_{name}.png` for each sprite or composition

If `--output` ends with `/`:
- Each sprite is written as `{dir}/{sprite}.png`

## Atlas Formats

The `--format` option supports:

| Format | Description |
|--------|-------------|
| `atlas` | Generic JSON atlas |
| `atlas-aseprite` | Aseprite-compatible JSON |
| `atlas-godot` | Godot engine format |
| `atlas-unity` | Unity sprite atlas |
| `atlas-libgdx` | LibGDX texture atlas |

## Examples

<!-- DEMOS cli/render#basic -->
**Basic Render Example**

Render a simple sprite to PNG output.

<div class="demo-source">

```jsonl
{"type": "palette", "name": "simple", "colors": {"_": "#00000000", "b": "#4a90d9", "w": "#ffffff"}}
{"type": "sprite", "name": "icon", "size": [3, 3], "palette": "simple", "regions": {"b": {"union": [{"points": [[1, 0]]}, {"points": [[0, 1], [2, 1]]}, {"points": [[1, 2]]}], "z": 0}, "w": {"points": [[1, 1]], "z": 1}}}
```

</div>

<div class="demo-container" data-demo="basic">
</div>

```bash
pxl render icon.pxl -o icon.png
```
<!-- /DEMOS -->

### Basic rendering

```bash
# Render all sprites to PNG files
pxl render character.pxl

# Render to a specific output file
pxl render character.pxl -o hero.png

# Render a specific sprite
pxl render sprites.pxl --sprite hero -o hero.png
```

### Scaling

<!-- DEMOS cli/render#scaled -->
**Scaled Render Example**

Render sprites at larger sizes with integer scaling.

<div class="demo-source">

```jsonl
{"type": "palette", "name": "pixel", "colors": {"_": "#00000000", "p": "#e43b44", "d": "#a82b3a"}}
{"type": "sprite", "name": "heart", "size": [5, 5], "palette": "pixel", "regions": {"p": {"union": [{"points": [[1, 0], [3, 0]]}, {"points": [[0, 1], [2, 1], [4, 1]]}, {"points": [[0, 2], [4, 2]]}, {"points": [[1, 3]]}, {"points": [[2, 4]]}], "z": 0}, "d": {"union": [{"points": [[1, 1], [3, 1]]}, {"rect": [1, 2, 3, 1]}, {"points": [[2, 3]]}], "z": 1}}}
```

</div>

<div class="demo-container" data-demo="scaled">
</div>

```bash
pxl render heart.pxl --scale 4 -o heart_4x.png
```
<!-- /DEMOS -->

```bash
# Scale up 4x (16x16 becomes 64x64)
pxl render character.pxl --scale 4

# Maximum scale factor is 128
pxl render character.pxl --scale 128
```

### Animated output

```bash
# Render animation as GIF
pxl render animation.pxl --gif -o walk.gif

# Render specific animation
pxl render character.pxl --animation walk --gif -o walk.gif

# Render as spritesheet (horizontal strip)
pxl render animation.pxl --spritesheet -o walk-strip.png
```

### Quick preview

```bash
# Preview as emoji in terminal
pxl render character.pxl --emoji
```

### Atlas generation

```bash
# Create a texture atlas
pxl render sprites.pxl --format atlas -o sprites-atlas.png

# Godot-compatible atlas with padding
pxl render sprites.pxl --format atlas-godot --padding 2 -o atlas.png

# Force power-of-two dimensions
pxl render sprites.pxl --format atlas --power-of-two -o atlas.png

# Limit maximum atlas size
pxl render sprites.pxl --format atlas --max-size 512x512 -o atlas.png
```

### Strict mode

```bash
# Fail on any warnings
pxl render character.pxl --strict
```

### Nine-slice rendering

Nine-slice (9-patch) sprites are scalable UI elements where corners stay fixed while
edges and center stretch. The sprite must have a `nine_slice` attribute defined.

```bash
# Render a button sprite stretched to 64x32 pixels
pxl render button.pxl --nine-slice 64x32 -o button_wide.png

# Render at 128x48 for a dialog box
pxl render panel.pxl --nine-slice 128x48 -o panel_large.png
```

The `nine_slice` attribute on the sprite defines the border widths:
```json
{"nine_slice": {"left": 4, "right": 4, "top": 4, "bottom": 4}}
```

See the [format specification](../format/sprite.md) for complete details on the nine-slice format.

## See Also

- [import](import.md) - Convert PNG images to Pixelsrc format
- [show](show.md) - Preview sprites in terminal
- [build](build.md) - Build multiple assets according to project config

## Palette swaps at render time

Keep geometry shared between themes and replace named palettes when rendering:

```bash
pxl render themes.pxl -c scene --palette site_dark=site_light -o light.png
pxl validate themes.pxl --palette site_dark=site_light
```

Repeat `--palette FROM=TO` for several replacements. Swaps are simultaneous, so
`--palette a=b --palette b=a` exchanges two palettes. Variants and composition
layers inherit the swapped colors; explicit variant color overrides still apply.
Unknown source or destination palette names are errors. Both render and validate
reject a replacement missing a used token and list the missing token names.
Unused palette entries need not exist in the replacement. Omitting the option
preserves the original output.

An atlas build target in `pxl.toml` accepts the same mapping:

```toml
[atlases.light]
sources = ["*.pxl"]
palette = { site_dark = "site_light" }
```

Run `pxl build` to render the configured target. Targets with palette swaps are
rebuilt so changes to the mapping cannot reuse stale output.

Embedded callers use `render_named_to_rgba_with_options(source, "scene",
'{"palette":{"site_dark":"site_light"}}')` (WASM), or
`pixelsrc.render(source, "scene", palette={"site_dark": "site_light"})` (Python).
WASM also provides `render_named_to_png_with_options`; Python registries accept
`registry.render("variant", palette={"site_dark": "site_light"})`.

### Lossless animation output

```bash
pxl render animation.pxl --animation walk --apng -o walk.png
pxl render animation.pxl --animation walk --webp -o walk.webp
```

`--gif`, `--apng`, `--webp`, and `--spritesheet` are mutually exclusive. APNG and
WebP preserve eight-bit alpha and millisecond frame delays. For example,
`frame_durations:[15,45]` is valid for these containers; GIF requires per-frame
overrides in 10 ms increments. `loop:true` means infinite playback, while
`loop:false` plays once. Default animation filenames are `{input}_{animation}.png`
for APNG and `{input}_{animation}.webp` for WebP. Scaling and animation selection
work as with GIF. APNG rejects delays its 16-bit fraction cannot represent exactly;
WebP rejects dimensions above 16384 and delays above 16777215 ms.
