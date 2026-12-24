# `pxl.toml` Configuration Specification

Project-level configuration for pixelsrc build system.

## Overview

The `pxl.toml` file defines how pixelsrc sources are built, packed into atlases,
and exported to various game engine formats.

## Schema

### `[project]` Section (Required)

Core project metadata.

```toml
[project]
name = "my-game"           # Required: Project name
version = "1.0.0"          # Optional: Default "0.1.0"
src = "src/pxl"            # Optional: Source directory, default "src/pxl"
out = "build"              # Optional: Output directory, default "build"
```

| Field | Type | Required | Default | Description |
|-------|------|----------|---------|-------------|
| `name` | string | **Yes** | - | Project identifier |
| `version` | string | No | `"0.1.0"` | Semantic version |
| `src` | path | No | `"src/pxl"` | Source directory for `.pxl` files |
| `out` | path | No | `"build"` | Build output directory |

---

### `[defaults]` Section (Optional)

Default settings applied to all outputs unless overridden.

```toml
[defaults]
scale = 1                  # Default scale factor
padding = 1                # Default padding between sprites
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `scale` | integer | `1` | Default sprite scale factor |
| `padding` | integer | `1` | Default padding in pixels |

---

### `[atlases.<name>]` Sections (Optional)

Define texture atlases for sprite packing.

```toml
[atlases.characters]
sources = [
    "sprites/player/**",
    "sprites/enemies/**"
]
max_size = [1024, 1024]
padding = 2
power_of_two = true

[atlases.environment]
sources = ["sprites/environment/**"]
max_size = [2048, 2048]

[atlases.ui]
sources = ["ui/**"]
max_size = [512, 512]
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `sources` | array[glob] | **Required** | Glob patterns for sprite sources |
| `max_size` | [u32, u32] | `[1024, 1024]` | Maximum atlas dimensions |
| `padding` | integer | from `[defaults]` | Padding between sprites |
| `power_of_two` | boolean | `false` | Constrain to power-of-two dimensions |
| `nine_slice` | boolean | `false` | No effect yet, see [Settings Without Effect](#settings-without-effect) |

An atlas holds every sprite and variant that its source files define, under its own
name and at its real size, including sprites that others only use as a base. With
more than one source file the frames are named `file:sprite`. Two sprites with the
same frame name are a warning, or an error in strict mode; the last one is used.

Sprites that do not fit on one page of `max_size` go to further pages:
`characters.png`, `characters_1.png` and so on, each with its own `.json` file. The
first one then lists them all: `"pages": ["characters.json", "characters_1.json"]`.
Engine files cover all pages. A page that would overwrite another atlas, such as one
named `characters_1`, fails the build.

---

### `[animations]` Section (Optional)

Animation output configuration.

```toml
[animations]
sources = ["animations/**"]
preview = true
preview_scale = 2
sheet_layout = "horizontal"
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `sources` | array[glob] | `["animations/**"]` | Glob patterns for animation files |
| `preview` | boolean | `false` | Generate an animated preview of each animation |
| `preview_format` | string | `"gif"` | Preview format: `"gif"`, `"apng"`, `"webp"` |
| `preview_scale` | integer | `1` | Scale factor for previews |
| `sheet_layout` | string | `"horizontal"` | Layout: `"horizontal"`, `"vertical"`, `"grid"` |

A source file `walk.pxl` with one animation gives the spritesheet
`animations/walk.png`, drawn at the `scale` of `[defaults]`. If there are several
animations, each has its own sheet: `animations/hero/walk.png`,
`animations/hero/run.png`. Previews are next to the sheets. An APNG preview is also
a `.png` file, so with `preview_format = "apng"` the sheet is `walk_sheet.png`.

Frames can come from any file of the project. Definitions in the same file as the
animation come first. Keyframes are sampled at 10 frames per second. A `"grid"` has
as many columns as rows, or one more. An animation that cannot be drawn fails the
build.

---

### `[export.<format>]` Sections (Optional)

Format-specific export configurations.

#### Generic JSON Export

```toml
[export.generic]
enabled = true
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | boolean | `true` | The `.json` file of an atlas is always written |
| `atlas_format` | string | `"json"` | Only the default is supported |

#### Godot Export

```toml
[export.godot]
enabled = true
resource_path = "res://assets/sprites"
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | boolean | `false` | Enable Godot export |
| `atlas_format` | string | `"godot"` | Only the default is supported |
| `resource_path` | string | `"res://assets/sprites"` | Godot resource path |
| `animation_player` | boolean | `true` | Animations are not exported yet, see [Settings Without Effect](#settings-without-effect) |
| `sprite_frames` | boolean | `true` | As `animation_player` |

All atlases write their sprite resources to `godot/<sprite>.tres`. If two atlases
have a sprite of the same name, the resource shows the one in the atlas whose name
comes first in alphabetical order, and every build warns about the clash. With
`strict = true` or `pxl build --strict` the clash is an error. The same input
always builds the same files, in a clean, incremental or parallel build.

#### Unity Export

```toml
[export.unity]
enabled = false
pixels_per_unit = 16
filter_mode = "point"
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | boolean | `false` | Enable Unity export |
| `atlas_format` | string | `"unity"` | Only the default is supported |
| `pixels_per_unit` | integer | `16` | PPU setting |
| `filter_mode` | string | `"point"` | Filter: `"point"`, `"bilinear"` |
| `generate_json` | boolean | `true` | Write `unity/<page>.asset`, sprite data as JSON |
| `generate_meta` | boolean | `true` | Write `unity/<page>.png.meta`, the texture import settings |
| `generate_anim` | boolean | `true` | Animations are not exported yet, see [Settings Without Effect](#settings-without-effect) |

Each page of an atlas has its own files.

#### libGDX Export

```toml
[export.libgdx]
enabled = false
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | boolean | `false` | Enable libGDX export |
| `atlas_format` | string | `"libgdx"` | Only the default is supported |

---

### `[validate]` Section (Optional)

Validation settings for the build process.

```toml
[validate]
strict = true
unused_palettes = "warn"
missing_refs = "error"
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `strict` | boolean | `false` | Treat warnings as errors; `pxl build --strict` does the same for one build |
| `unused_palettes` | string | `"warn"` | `"error"`, `"warn"`, `"ignore"` |
| `missing_refs` | string | `"error"` | `"error"`, `"warn"`, `"ignore"` |

---

### `[watch]` Section (Optional)

Watch mode configuration.

```toml
[watch]
debounce_ms = 100
clear_screen = true
```

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `debounce_ms` | integer | `100` | Debounce delay in milliseconds |
| `clear_screen` | boolean | `true` | Clear terminal between rebuilds |

---

## Settings Without Effect

A setting that `pxl build` cannot carry out is a warning on every build, and an
error in strict mode:

- `nine_slice = true` on an atlas, `antialias` with `enabled = true`
- `export.generic.enabled = false`, because the `.json` file is always written
- an `atlas_format` other than the default of its section
- `sprite_frames`, `animation_player` or `generate_anim` when a source file of the
  atlas has animations. Engine files hold only the sprites; set these settings to
  `false` to build without the animations.
- `[animations]` `sources` that match no file, or a file without an animation
- a sprite that does not fit into `max_size` together with its padding

---

## Validation Rules

### Required Fields
- `project.name` must be a non-empty string

### Type Constraints
- `max_size` dimensions must be positive integers
- `scale` must be a positive integer
- `padding` must be a non-negative integer
- `debounce_ms` must be a non-negative integer
- `pixels_per_unit` must be a positive integer

### Enum Values
- `sheet_layout`: `"horizontal"` | `"vertical"` | `"grid"`
- `filter_mode`: `"point"` | `"bilinear"`
- `unused_palettes`, `missing_refs`: `"error"` | `"warn"` | `"ignore"`

### Path Resolution
- All paths are relative to the `pxl.toml` location
- Glob patterns use standard glob syntax (`*`, `**`, `?`). `sprites/**` matches all
  `.pxl` and `.jsonl` files below `sprites`, at any depth.
- Source paths must exist during build

---

## Config Resolution Order

1. **CLI flags** override config values
2. **Config file** overrides defaults
3. **Built-in defaults** for unspecified values

```bash
# Uses pxl.toml
pxl build

# Override output dir
pxl build --out dist/

# Override specific atlas
pxl build --atlas characters --max-size 512x512
```

---

## Minimal Example

```toml
[project]
name = "my-game"
```

Uses defaults for everything else. Equivalent to:

```toml
[project]
name = "my-game"
version = "0.1.0"
src = "src/pxl"
out = "build"

[defaults]
scale = 1
padding = 1
```

---

## Full Example

```toml
[project]
name = "pixel-adventure"
version = "1.0.0"
src = "src/pxl"
out = "build"

[defaults]
scale = 1
padding = 1

[atlases.characters]
sources = [
    "sprites/player/**",
    "sprites/enemies/**"
]
max_size = [1024, 1024]
padding = 2
power_of_two = true

[atlases.environment]
sources = ["sprites/environment/**"]
max_size = [2048, 2048]

[atlases.ui]
sources = ["ui/**"]
max_size = [512, 512]

[animations]
sources = ["animations/**"]
preview = true
preview_scale = 2
sheet_layout = "horizontal"

[export.godot]
enabled = true
resource_path = "res://assets/sprites"

[export.unity]
enabled = false

[export.generic]
enabled = true

[validate]
strict = true
unused_palettes = "warn"
missing_refs = "error"

[watch]
debounce_ms = 100
clear_screen = true
```

---

## Error Messages

### Missing Required Fields

```
Error: pxl.toml missing required field 'project.name'
```

### Invalid Types

```
Error: pxl.toml: 'atlases.characters.max_size' must be [width, height], got "1024"
```

### Invalid Enum Values

```
Error: pxl.toml: 'validate.unused_palettes' must be "error", "warn", or "ignore", got "skip"
```

### Path Not Found

```
Warning: pxl.toml: 'atlases.characters.sources' pattern 'sprites/player/**' matches no files
```
