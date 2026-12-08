# Animation

Animations define sequences of sprites that play over time. Pixelsrc supports two animation formats:

- **CSS Keyframes** (recommended): Percentage-based keyframes with CSS timing functions
- **Frame Array** (legacy): Simple list of sprite names

Both formats support palette cycling, frame tags, and secondary motion (attachments).

---

## CSS Keyframes Format

The CSS keyframes format uses percentage-based keyframes, familiar to web developers and AI models. This is the recommended approach for new animations.

### Syntax

```json5
{
  type: "animation",
  name: "fade_in",
  keyframes: {
    "0%": { sprite: "dot", opacity: 0.0 },
    "50%": { sprite: "dot", opacity: 1.0 },
    "100%": { sprite: "dot", opacity: 0.0 },
  },
  duration: "500ms",
  timing_function: "ease-in-out",
}
```

### Keyframe Fields

| Field | Required | Default | Description |
|-------|----------|---------|-------------|
| `type` | Yes | - | Must be `"animation"` |
| `name` | Yes | - | Unique identifier |
| `keyframes` | Yes | - | Map of percentage keys to keyframe objects |
| `duration` | No | `100` | Total animation duration (ms or CSS time string) |
| `timing_function` | No | `"linear"` | CSS timing function for easing |
| `loop` | No | `true` | Whether animation loops |

### Keyframe Object Fields

Each keyframe can specify any combination of these properties:

| Field | Description |
|-------|-------------|
| `sprite` | Sprite name to display at this keyframe |
| `opacity` | Opacity from 0.0 (transparent) to 1.0 (opaque) |
| `offset` | Position offset `[x, y]` in pixels |
| `transform` | CSS transform string (e.g., `"rotate(45deg)"`) — see [Transforms](transforms.md#css-transforms-keyframe-animations) |

### Percentage Keys

Keyframe keys are percentages of the total animation duration:

- `"0%"` - Start of animation
- `"50%"` - Halfway through
- `"100%"` - End of animation
- `"from"` - Alias for `"0%"`
- `"to"` - Alias for `"100%"`

### Duration Format

Duration accepts both raw milliseconds and CSS time strings:

```json5
duration: 500        // 500 milliseconds
duration: "500ms"    // 500 milliseconds
duration: "1s"       // 1000 milliseconds
duration: "0.5s"     // 500 milliseconds
```

### Timing Functions

The `timing_function` field accepts CSS easing functions:

| Function | Description |
|----------|-------------|
| `linear` | Constant speed (default) |
| `ease` | Smooth acceleration and deceleration |
| `ease-in` | Slow start, fast end |
| `ease-out` | Fast start, slow end |
| `ease-in-out` | Slow start and end |
| `cubic-bezier(x1,y1,x2,y2)` | Custom bezier curve |
| `steps(n, position)` | Discrete steps |

### Examples

**Fade in animation:**

```json5
{
  type: "animation",
  name: "fade_in",
  keyframes: {
    from: { sprite: "dot", opacity: 0.0 },
    to: { sprite: "dot", opacity: 1.0 },
  },
  duration: "1s",
  timing_function: "ease",
}
```

**Walk cycle with opacity:**

```json5
{
  type: "animation",
  name: "fade_walk",
  keyframes: {
    "0%": { sprite: "walk_1", opacity: 0.0 },
    "50%": { sprite: "walk_2", opacity: 1.0 },
    "100%": { sprite: "walk_1", opacity: 0.0 },
  },
  duration: "500ms",
  timing_function: "ease-in-out",
}
```

**Rotating animation:**

```json5
{
  type: "animation",
  name: "spin",
  keyframes: {
    "0%": { sprite: "star", transform: "rotate(0deg)" },
    "100%": { sprite: "star", transform: "rotate(360deg)" },
  },
  duration: 1000,
  timing_function: "linear",
}
```

---

## Frame Array Format (Legacy)

The frame array format provides a simple list of sprite names. Use this for straightforward frame-by-frame animations.

### Syntax

```json5
{
  type: "animation",
  name: "walk",
  frames: ["walk_1", "walk_2", "walk_3", "walk_4"],
  duration: 100,
  loop: true,
}
```

### Fields

| Field | Required | Default | Description |
|-------|----------|---------|-------------|
| `type` | Yes | - | Must be `"animation"` |
| `name` | Yes | - | Unique identifier |
| `frames` | Yes | - | Array of sprite names in order |
| `duration` | No | 100 | Milliseconds per frame |
| `loop` | No | true | Whether animation loops |

### Per-frame timing

Frame arrays may supply `frame_durations`, with exactly one entry per frame:

```json5
{ type: "animation", name: "speech", frames: ["open", "closed", "open"],
  duration: 100, frame_durations: [40, null, "250ms"] }
```

This writes GIF delays of 40ms, 100ms and 250ms. A `null` entry uses the uniform
`duration` (100ms by default). Omit `frame_durations` to preserve existing uniform
timing. Values accept raw milliseconds or CSS time strings and must resolve to
1–655350ms. Zero, malformed values, out-of-range values or a length mismatch fail
with a `frame_durations` diagnostic. GIF delays round down to 10ms with a 10ms
minimum. This field applies to frame arrays, including composition frames; it
cannot be combined with CSS keyframes, source animations or palette cycling.
Spritesheets retain the frame images but carry no timing metadata.
Rust callers using an exhaustive `Animation` literal add `frame_durations: None`
to retain uniform timing, or use `..Default::default()` for optional fields.

## Frame References

Frames reference **sprites or compositions** by name. They must be defined earlier in the file:

```json5
{ type: "palette", name: "hero", colors: { ... } }
{ type: "sprite", name: "idle_1", size: [8, 8], palette: "hero", regions: { ... } }
{ type: "sprite", name: "idle_2", size: [8, 8], palette: "hero", regions: { ... } }
{ type: "animation", name: "idle", frames: ["idle_1", "idle_2"], duration: 500 }
```

### Compositions as Frames

Animations can reference compositions, enabling layered character animation. This is useful when you want to animate individual body parts (arm, eyes, mouth) while keeping the base body static:

```json
// Layer sprites
{"type": "sprite", "name": "body", ...}
{"type": "sprite", "name": "arm_down", ...}
{"type": "sprite", "name": "arm_wave1", ...}
{"type": "sprite", "name": "arm_wave2", ...}

// Compositions combining body + arm positions
{"type": "composition", "name": "char_pose1", "size": [32, 48], "cell_size": [32, 48],
  "sprites": {"B": "body", "A": "arm_down"},
  "layers": [{"map": ["B"]}, {"map": ["A"]}]}

{"type": "composition", "name": "char_pose2", "size": [32, 48], "cell_size": [32, 48],
  "sprites": {"B": "body", "A": "arm_wave1"},
  "layers": [{"map": ["B"]}, {"map": ["A"]}]}

{"type": "composition", "name": "char_pose3", "size": [32, 48], "cell_size": [32, 48],
  "sprites": {"B": "body", "A": "arm_wave2"},
  "layers": [{"map": ["B"]}, {"map": ["A"]}]}

// Animation using compositions as frames
{"type": "animation", "name": "wave", "frames": ["char_pose1", "char_pose2", "char_pose3", "char_pose2"], "duration": 200}
```

This approach avoids duplicating the body sprite for each animation frame.

## Palette Cycling

Animate by rotating palette colors instead of changing sprites. This classic technique creates efficient water, fire, and energy effects.

```json5
{
  type: "animation",
  name: "waterfall",
  sprite: "water_static",
  palette_cycle: {
    tokens: ["water1", "water2", "water3", "water4"],
    fps: 8,
    direction: "forward",
  },
}
```

### Palette Cycle Fields

| Field | Required | Default | Description |
|-------|----------|---------|-------------|
| `sprite` | Yes* | - | Single sprite to cycle (*required if no `frames`) |
| `palette_cycle` | Yes | - | Cycle definition object or array |
| `palette_cycle.tokens` | Yes | - | Ordered list of tokens to rotate |
| `palette_cycle.fps` | No | 10 | Frames per second for cycling |
| `palette_cycle.direction` | No | `"forward"` | `"forward"` or `"reverse"` |

### Multiple Cycles

Run several palette cycles simultaneously:

```json5
{
  palette_cycle: [
    { tokens: ["water1", "water2", "water3"], fps: 8 },
    { tokens: ["glow1", "glow2"], fps: 4 },
  ],
}
```

## Frame Tags

Mark frame ranges with semantic names for game engine integration:

```json5
{
  type: "animation",
  name: "player",
  frames: ["idle1", "idle2", "run1", "run2", "run3", "run4", "jump", "fall"],
  fps: 10,
  tags: {
    idle: { start: 0, end: 1, loop: true },
    run: { start: 2, end: 5, loop: true },
    jump: { start: 6, end: 6, loop: false },
    fall: { start: 7, end: 7, loop: false },
  },
}
```

### Tag Fields

| Field | Required | Default | Description |
|-------|----------|---------|-------------|
| `tags` | No | - | Map of tag name to tag definition |
| `tags.{name}.start` | Yes | - | Starting frame index (0-based) |
| `tags.{name}.end` | Yes | - | Ending frame index (inclusive) |
| `tags.{name}.loop` | No | true | Whether this segment loops |
| `tags.{name}.fps` | No | inherit | Override FPS for this tag |

Tags allow game engines to play specific sub-animations by name.

## Per-Frame Metadata

Define hitboxes and metadata that vary across frames:

```json5
{
  type: "animation",
  name: "attack",
  frames: ["attack_1", "attack_2", "attack_3"],
  frame_metadata: [
    { boxes: { hit: null } },
    { boxes: { hit: { x: 20, y: 8, w: 20, h: 16 } } },
    { boxes: { hit: { x: 24, y: 4, w: 24, h: 20 } } },
  ],
}
```

Frame 1 has no hitbox (`null`), while frames 2 and 3 have active hit regions.

Attachment points work the same way. Each frame takes the points of its frame
sprite; a `points` entry in `frame_metadata` moves a point for that frame, and
`null` hides it:

```json5
{
  type: "animation",
  name: "idle",
  frames: ["newt_idle_0", "newt_idle_1"],
  frame_metadata: [
    {},
    { points: { head: [16, 7], neck: null } },
  ],
}
```

`pxl render --format atlas` resolves this into one track per point on the
animation, with `null` on frames where the point is hidden or undefined:

```json
"animations": {
  "idle": {
    "frames": ["newt_idle_0", "newt_idle_1"],
    "fps": 4,
    "points": { "head": [[16, 6], [16, 7]], "neck": [[16, 12], null] }
  }
}
```

## Secondary Motion (Attachments)

Animate attached elements like hair, capes, or tails that follow the parent animation with configurable delay:

```json5
{
  type: "animation",
  name: "hero_walk",
  frames: ["walk_1", "walk_2", "walk_3", "walk_4"],
  duration: 100,
  attachments: [
    {
      name: "hair",
      anchor: [12, 4],
      chain: ["hair_1", "hair_2", "hair_3"],
      delay: 1,
      follow: "position",
    },
    {
      name: "cape",
      anchor: [8, 8],
      chain: ["cape_top", "cape_mid", "cape_bottom"],
      delay: 2,
      follow: "position",
      z_index: -1,
    },
  ],
}
```

### Attachment Fields

| Field | Required | Default | Description |
|-------|----------|---------|-------------|
| `attachments` | No | - | Array of attachment definitions |
| `attachments[].name` | Yes | - | Identifier for this attachment |
| `attachments[].anchor` | Yes | - | Attachment point `[x, y]` on parent sprite |
| `attachments[].chain` | Yes | - | Array of sprite names forming the chain |
| `attachments[].delay` | No | 1 | Frame delay between chain segments |
| `attachments[].follow` | No | `"position"` | Position following; other modes produce a diagnostic |
| `attachments[].damping` | No | - | Reserved physics setting; explicitly rejected by rendering |
| `attachments[].stiffness` | No | - | Reserved physics setting; explicitly rejected by rendering |
| `attachments[].z_index` | No | 0 | Render order (negative = behind parent) |

Attachment sprites are drawn at `anchor` within the parent canvas, in chain
order. Their sprite coordinates supply each segment's local shape; the renderer
does not add automatic segment spacing. Position following uses changes in the
parent's visible bounding-box center relative to its first frame. Transparent
parent frames retain the last observed position. Segment zero follows the current
sample; segment `n` follows `n * delay` frames earlier, clamped to frame zero.

For explicit placement, set `keyframes` to frame-index keys with offset values:
`keyframes: {"0": {offset: [0, 0]}, "4": {offset: [8, 0]}}`. Offsets interpolate
linearly, replace inferred parent movement, and use the same per-segment delay.
A missing initial offset defaults to zero; the last offset holds.

Negative `z_index` draws behind the parent; zero and positive values draw in
front. Ties preserve declaration order. Content outside the parent canvas clips,
and output `--scale` scales attachment sprites, anchors and offsets together.
This applies to frame arrays and sampled CSS keyframe animations, for both GIF
and spritesheet output. Velocity/rotation following and spring physics are
retained in the parsed model for compatibility but are explicitly diagnosed;
they never silently degrade to position following.

### Follow Modes

| Mode | Behavior |
|------|----------|
| `position` | Chain follows parent position directly |
| `velocity` | Not rendered; validation and rendering diagnose this setting |
| `rotation` | Not rendered; validation and rendering diagnose this setting |

## Duration vs FPS

You can specify timing using either `duration` (ms per frame) or `fps` (frames per second):

```json5
{ type: "animation", name: "fast", frames: [...], duration: 50 }
{ type: "animation", name: "fast", frames: [...], fps: 20 }
```

Both examples create the same 20 FPS animation.

## Complete Example

A blinking light with fade effect:

```json5
// Light sprites
{
  type: "palette",
  name: "blink",
  colors: {
    _: "transparent",
    on: "#FFFF00",
    off: "#888800",
  },
}

{
  type: "sprite",
  name: "light_on",
  size: [4, 4],
  palette: "blink",
  regions: {
    on: {
      union: [
        { rect: [1, 0, 2, 1] },
        { rect: [0, 1, 4, 2] },
        { rect: [1, 3, 2, 1] },
      ],
    },
  },
}

{
  type: "sprite",
  name: "light_off",
  size: [4, 4],
  palette: "blink",
  regions: {
    off: {
      union: [
        { rect: [1, 0, 2, 1] },
        { rect: [0, 1, 4, 2] },
        { rect: [1, 3, 2, 1] },
      ],
    },
  },
}

// Fade animation
{
  type: "animation",
  name: "blink_fade",
  keyframes: {
    "0%": { sprite: "light_on", opacity: 1.0 },
    "50%": { sprite: "light_off", opacity: 0.5 },
    "100%": { sprite: "light_on", opacity: 1.0 },
  },
  duration: "1s",
  timing_function: "ease-in-out",
}
```

## Rendering Animations

```bash
# Render as animated GIF
pxl render animation.pxl -o output.gif

# Render as spritesheet
pxl render animation.pxl --format spritesheet -o sheet.png

# Preview with onion skinning
pxl show animation.pxl --onion 2
```

---

## Migrating from Frames to Keyframes

Converting from the legacy frame array format to CSS keyframes is straightforward:

### Basic Migration

**Before (frames format):**

```json5
{
  type: "animation",
  name: "walk",
  frames: ["walk_1", "walk_2", "walk_3", "walk_4"],
  duration: 100,
  loop: true,
}
```

**After (keyframes format):**

```json5
{
  type: "animation",
  name: "walk",
  keyframes: {
    "0%": { sprite: "walk_1" },
    "25%": { sprite: "walk_2" },
    "50%": { sprite: "walk_3" },
    "75%": { sprite: "walk_4" },
  },
  duration: "400ms",
  loop: true,
}
```

### Key Differences

| Aspect | Frames Format | Keyframes Format |
|--------|--------------|------------------|
| Timing | `duration` is per-frame | `duration` is total animation time |
| Structure | Flat sprite array | Percentage-keyed objects |
| Properties | Sprite only | Sprite, opacity, offset, transform |
| Easing | N/A | `timing_function` for interpolation |

### Migration Steps

1. **Calculate total duration**: Multiply per-frame duration by frame count
   - 4 frames × 100ms = 400ms total

2. **Convert to percentages**: Divide frame index by total frames
   - Frame 0 → 0%
   - Frame 1 → 25% (1/4)
   - Frame 2 → 50% (2/4)
   - Frame 3 → 75% (3/4)

3. **Wrap sprites in keyframe objects**: `"walk_1"` becomes `{ sprite: "walk_1" }`

4. **Add timing function** (optional): Use `timing_function: "linear"` for frame-accurate timing

### When to Migrate

Migrate to keyframes when you need:

- **Opacity changes**: Fade effects between frames
- **Position offsets**: Screen shake, bouncing
- **Transforms**: Rotation, scaling effects
- **CSS timing**: Easing curves for smoother motion

Keep using frames format for:

- Simple frame-by-frame animations with no interpolation
- Quick prototypes
- Backwards compatibility with existing files
