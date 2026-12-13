# The Game Developer

You're building a game and need **production-ready assets**. Spritesheets, atlas formats, and smooth integration with your engine.

## Your Workflow

1. Create sprites and animations in Pixelsrc
2. Export to spritesheets or atlas formats
3. Import into your game engine
4. Iterate without breaking references

## Quick Preview

Before exporting, verify your sprites render correctly:

```json5
{
  type: "palette",
  name: "hero",
  colors: {
    _: "transparent",
    outline: "#1A1A2E",
    body: "#4169E1",
    skin: "#FFCC99",
  },
}

{
  type: "sprite",
  name: "hero_idle",
  size: [5, 4],
  palette: "hero",
  regions: {
    outline: {
      union: [
        { rect: [1, 0, 3, 1] },
        { points: [[0, 1], [4, 1]] },
      ],
      z: 0,
    },
    skin: { rect: [1, 1, 3, 1], z: 1 },
    body: {
      union: [
        { rect: [1, 2, 3, 1] },
        { points: [[1, 3], [3, 3]] },
      ],
      z: 0,
    },
  },
}
```

## Spritesheet Export

### Basic Spritesheet

Export an animation as a horizontal strip of frames.

```bash
pxl render characters.pxl -o spritesheet.png --spritesheet
```

The PNG contains the frames side by side. For metadata, use an atlas.

### With Metadata

Pack sprites into a texture atlas with a JSON metadata file alongside the PNG:

```bash
pxl render characters.pxl -o characters.png --format atlas
```

Output:
- `characters.png` - The spritesheet image
- `characters.json` - Frame coordinates and metadata

### Atlas Formats

Pixelsrc supports common game engine formats:

```bash
# Generic JSON (works with most engines)
pxl render sprites.pxl -o atlas.png --format atlas

# Aseprite JSON
pxl render sprites.pxl -o atlas.png --format atlas-aseprite

# Godot, Unity and libGDX
pxl render sprites.pxl -o atlas.png --format atlas-godot
pxl render sprites.pxl -o atlas.png --format atlas-unity
pxl render sprites.pxl -o atlas.png --format atlas-libgdx
```

See [Atlas Formats](../exports/atlas.md) for each format's output files.

## Atlas JSON Structure

The JSON atlas contains everything your engine needs:

```json
{
  "frames": {
    "hero_idle": {
      "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
      "sourceSize": {"w": 16, "h": 16},
      "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16}
    },
    "hero_walk_1": {
      "frame": {"x": 16, "y": 0, "w": 16, "h": 16},
      "sourceSize": {"w": 16, "h": 16},
      "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16}
    }
  },
  "animations": {
    "hero_walk": {
      "frames": ["hero_walk_1", "hero_walk_2", "hero_walk_3", "hero_walk_4"],
      "duration": 100,
      "loop": true
    }
  },
  "meta": {
    "image": "characters.png",
    "size": {"w": 256, "h": 256},
    "scale": 1
  }
}
```

## Engine Integration Examples

### Godot

Load the atlas in GDScript:

```gdscript
var atlas_data = load("res://assets/characters.json")
var texture = load("res://assets/characters.png")

func get_sprite_rect(sprite_name: String) -> Rect2:
    var frame = atlas_data.frames[sprite_name].frame
    return Rect2(frame.x, frame.y, frame.w, frame.h)
```

### Unity

Use with Unity's Sprite Atlas or custom importer:

```csharp
[System.Serializable]
public class PixelsrcAtlas {
    public Dictionary<string, FrameData> frames;
    public Dictionary<string, AnimationData> animations;
}

// Load and create sprites
var json = Resources.Load<TextAsset>("characters");
var atlas = JsonUtility.FromJson<PixelsrcAtlas>(json.text);
```

### Phaser

```javascript
this.load.json('atlas_data', 'assets/characters.json');
this.load.image('atlas_image', 'assets/characters.png');

// In create()
const data = this.cache.json.get('atlas_data');
// Use frame coordinates from data.frames
```

### Love2D

```lua
local json = require("json")
local atlas_data = json.decode(love.filesystem.read("characters.json"))
local atlas_image = love.graphics.newImage("characters.png")

function draw_sprite(name, x, y)
    local frame = atlas_data.frames[name].frame
    local quad = love.graphics.newQuad(
        frame.x, frame.y, frame.w, frame.h,
        atlas_image:getDimensions()
    )
    love.graphics.draw(atlas_image, quad, x, y)
end
```

## Spritesheet Options

### Atlas Packing

Control how sprites are packed into an atlas:

```bash
# Limit the atlas size (extra pages are generated if needed)
pxl render sprites.pxl -o sheet.png --format atlas --max-size 512x512

# With padding between sprites
pxl render sprites.pxl -o sheet.png --format atlas --padding 2

# Power-of-two dimensions (GPU friendly)
pxl render sprites.pxl -o sheet.png --format atlas --power-of-two
```

### Scaling

Export at different scales:

```bash
# 1x for mobile
pxl render sprites.pxl -o sheet_1x.png --spritesheet --scale 1

# 2x for retina
pxl render sprites.pxl -o sheet_2x.png --spritesheet --scale 2
```

## Animation Integration

### Frame Timing

Access animation data from the atlas:

```javascript
const anim = atlas.animations["hero_walk"];
// anim.frames = ["hero_walk_1", "hero_walk_2", ...]
// anim.duration = 100 (ms per frame)
// anim.loop = true
```

### Playing Animations

```javascript
class AnimatedSprite {
    constructor(animData) {
        this.frames = animData.frames;
        this.duration = animData.duration;
        this.loop = animData.loop;
        this.currentFrame = 0;
        this.elapsed = 0;
    }

    update(dt) {
        this.elapsed += dt;
        if (this.elapsed >= this.duration) {
            this.elapsed -= this.duration;
            this.currentFrame++;
            if (this.currentFrame >= this.frames.length) {
                this.currentFrame = this.loop ? 0 : this.frames.length - 1;
            }
        }
    }

    getCurrentFrameName() {
        return this.frames[this.currentFrame];
    }
}
```

## Build Pipeline

### Watch and Rebuild

During development, auto-rebuild on changes (targets, including atlases,
come from `pxl.toml`):

```bash
pxl build --src src/ -o assets/ --watch
```

### Multiple Spritesheets

Organize by category for memory management:

```bash
pxl render src/characters/*.pxl -o assets/characters.png --format atlas
pxl render src/items/*.pxl -o assets/items.png --format atlas
pxl render src/ui/*.pxl -o assets/ui.png --format atlas
```

## Best Practices

### Naming Conventions

Use consistent naming for easy engine integration:

```
hero_idle_1
hero_idle_2
hero_walk_1
hero_walk_2
hero_attack_1
hero_attack_2
```

This allows pattern-based loading: `hero_walk_*` gets all walk frames.

### Separate Source and Output

```
game/
├── sprites/          # Pixelsrc source files (.pxl)
│   ├── characters/
│   └── items/
├── assets/           # Generated output (in .gitignore)
│   ├── characters.png
│   ├── characters.json
│   └── items.png
└── pxl.toml
```

### Stable References

Keep sprite names stable. Your game code references these names—changing them breaks things. Use variants for different versions:

```json
{"type": "sprite", "name": "hero_idle", ...}
{"type": "variant", "name": "hero_idle_v2", "base": "hero_idle", ...}
```

Test `v2` without breaking `hero_idle` references.

## Next Steps

- Set up CI/CD for asset building (see [The Tool Builder](tool-builder.md))
- Learn about animation best practices (see [The Animator](animator.md))
- Export to specific formats (see [Export Formats](../exports/spritesheet.md))
