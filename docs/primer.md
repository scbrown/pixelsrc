# Pixelsrc Primer

A guide for AI systems generating `.pxl` pixel-art source. Write JSON5 objects
(comments, trailing commas and unquoted keys are supported), validate, render,
and inspect the image. Each JSON5 block below is a complete standalone file;
CI validates it and renders every sprite, animation and composition in it.

## Format Quick Reference

### Object Types

| Type | Purpose | Main fields |
|------|---------|-------------|
| `palette` | Named CSS colors | `name`, `colors` |
| `sprite` | Coordinate-based regions | `name`, `size`, `palette`, `regions` |
| `animation` | Frame array or CSS keyframes | `name`, `frames` or `keyframes` |
| `composition` | Layer sprites on a canvas | `name`, `size`, `layers` |
| `variant` | Recolor an existing sprite | `name`, `base`, `palette` |

Tokens are semantic names such as `skin` or `outline`, without braces in region
keys. A region key is its color token; `left_eye: {token: 'eye', ...}` uses another
token and frees the key. `_` conventionally means transparency. Colors accept CSS names and hex
forms such as `#RGB`, `#RGBA`, `#RRGGBB` and `#RRGGBBAA`. A sprite can use an
inline palette or the name of a preceding palette. Explicit `[width, height]`
keeps the canvas predictable.

### Shape Primitives and Compound Regions

Coordinates are pixels. Shapes include `points: [[x,y],...]`, `line: [[x,y],...]`,
`rect: [x,y,w,h]`, `stroke: [x,y,w,h]`, `circle: [cx,cy,r]`,
`ellipse: [cx,cy,rx,ry]`, and `polygon: [[x,y],...]`.

```json5
{type:'sprite',name:'shapes',size:[16,16],palette:{body:'#FFD700',edge:'#333'},regions:{
  body:{union:[{rect:[2,2,6,3]},{circle:[5,6,3]}]},
  edge:{base:{rect:[9,2,5,8]},subtract:[{rect:[10,3,3,6]}]},
}}
{type:'sprite',name:'overlap',size:[8,8],palette:{body:'blue'},regions:{body:{base:{rect:[1,1,6,6]},intersect:[{circle:[4,4,3]}]}}}
```

A polygon paints each corner as the pixel `[x,y]`, so a roof with one point at the
top starts with a one-pixel tip. Add `coverage:'center'` to paint the pixels whose
center is inside instead; corners are then grid points, as in SVG:

```json5
{type:'sprite',name:'roof',size:[16,4],palette:{roof:'brown'},regions:{roof:{polygon:[[8,0],[16,4],[0,4]],coverage:'center'}}}
```

`union` combines shapes; `base` with `subtract` removes shapes; `base` with
`intersect` keeps their overlap. `fill: 'inside(outline)'` fills a named boundary.
`except: ['eye']` removes another region, while `within` and `adjacent-to` declare
validation constraints. Roles (`boundary`, `fill`, `anchor`, `shadow`,
`highlight`) and relationships describe semantic intent.

### Paths

```json5
{type:'sprite',name:'path',size:[8,8],palette:{body:'blue'},regions:{body:{path:'M1,1 L6,1 V6 H1 Z'}}}
```

Paths support `M/m L/l H/h V/v C/c S/s Q/q T/t A/a Z/z`, implicit
repeats and compact SVG numbers (signs, decimals and exponents). Curves are
flattened at 0.25 pixel tolerance; arcs first use a 0.05 pixel cubic approximation.
Each moveto starts an independent subpath. Closed subpaths use SVG's `nonzero`
fill rule; set `fill-rule:"evenodd"` for holes regardless of contour direction.
Boundaries are included, matching pixel-art polygons. Open subpaths draw strokes
with `thickness` (default 1), using the line primitive's square brush and caps.
Invalid paths produce an error-level `invalid_path` diagnostic with the parser's
cause and the supported commands in `validate`, `agent-verify` and the LSP.
Do not interpret a zero-pixel warning as proof that a path parsed successfully.

### Modifiers

```json5
{type:'sprite',name:'modifiers',size:[24,24],palette:{tile:'gold',rim:'black',dot:'red'},regions:{
  tile:{rect:[2,2,4,4],round:1,repeat:[2,2],spacing:[2,2],translate:[1,1]},
  rim:{stroke:[15,2,6,6],round:1,thickness:2},
  dot:{points:[[1,18]],transform:'translate(3, 0)',symmetric:'x'},
}}
```

`round` rounds rectangle/stroke corners; `thickness` widens strokes/lines.
`repeat: [columns,rows]` tiles with a step equal to the shape bounds plus
`spacing: [x,y]`. Unknown fields, and fields with no effect on
their region such as spacing without repeat, are ignored with a warning and are
errors with `--strict`.
Region `transform` accepts exact pixel transforms: integer translation and
positive integer scale, and rotations in multiples of 90 degrees. Unsupported
operations are errors, not approximate rendering. Region `translate: [dx,dy]`
shifts its final pixels; sprite-level `translate` shifts all regions together.
Higher `z` draws over lower `z`; otherwise definition order applies.

### Generated Outlines and Shadows

```json5
{type:'sprite',name:'effects',size:[12,12],palette:{body:'gold',outline:'black',shadow:'#00000080'},regions:{
  body:{rect:[3,3,4,4],z:2},
  outline:{'auto-outline':'body',thickness:1,z:1},
  shadow:{'auto-shadow':'body',offset:[2,2],z:0},
}}
```

`auto-outline` surrounds another region's silhouette; `auto-shadow` offsets its
pixels. Keep their source region defined and nonempty. An outline fills diagonal
corners; add `connectivity:4` to leave them open like a hand-drawn outline.

### Derived Regions

Use `from: 'body'` to derive a new region from another region, keeping the
source intact and choosing a separate palette token and `z`. The source may be
written earlier or later. Unknown names are errors, and regions that name each
other in a circle are reported (`a -> b -> a`). For a reflection about a ground line use
`{from:'body', origin:[0,8], transform:'scaleY(-1)'}`.

```json5
{type:'sprite',name:'derived',size:[16,16],palette:{body:'gold',shadow:'#333'},regions:{
  body:{rect:[4,2,6,6],z:1},
  shadow:{from:'body',origin:[0,8],transform:'scaleY(-0.72) skewX(-27deg)',z:0},
}}
```

One outline round several shapes needs no particular order. Regions are resolved
by name; equal `z` paints in written order, so `both` stays below its sources here:

```json5
{type:'sprite',name:'figure',size:[16,16],palette:{outline:'black',both:'transparent',head:'gold',body:'blue'},regions:{
  outline:{'auto-outline':'both'},
  both:{union:[{from:'head'},{from:'body'}]},
  head:{circle:[7,5,3]},
  body:{rect:[4,8,7,5]},
}}
```

`origin` defaults to `[0,0]` and fixes the transform pivot. Derived regions accept
CSS translate, scale/scaleX/scaleY, rotate, skewX/skewY and matrix functions,
including fractional scales and arbitrary angles. Functions compose in CSS order
(rightmost first). The composed transform is resampled once by inverse mapping
destination integer pixel centers and rounding to the nearest source center
(half ties away from zero), then clipped to the canvas. Singular transforms
produce no pixels. Ordinary regions still require exact integer transforms and
quarter-turn rotations. `auto-shadow` is the translate shorthand, with its
existing `[1,1]` default offset. Numeric inset `from` retains its depth meaning.

### Animation

```json5
{type:'sprite',name:'dot',size:[8,8],palette:{body:'red'},regions:{body:{rect:[1,1,2,2]}}}
{type:'sprite',name:'tip',size:[1,1],palette:{body:'blue'},regions:{body:{points:[[0,0]]}}}
{type:'animation',name:'hold',frames:['dot','dot'],duration:100,frame_durations:[100,'200ms'],loop:true}
{type:'animation',name:'move',duration:'1s',timing_function:'ease-in-out',keyframes:{
  from:{sprite:'dot',offset:[0,0],opacity:1},
  to:{sprite:'dot',offset:[4,0],opacity:0.5},
},attachments:[{name:'tail',anchor:[1,4],chain:['tip'],delay:1,follow:'position'}]}
```

Frame arrays use `duration` per frame. `frame_durations` supplies exactly one
positive duration or `null` (use the default duration) per frame; it applies to
frame arrays, not CSS keyframes.

CSS keyframes use percentages or `from`/`to`, a total `duration`, and CSS easing.
GIF and spritesheet rendering sample sprite, opacity, offset and supported CSS
transforms. Animation scale factors must be finite and greater than zero, at
most 64 on each axis. The region-transform restrictions above are separate.

Attachments draw a sprite `chain` at an `anchor`, with per-segment frame `delay`,
`z_index` and optional frame-number `keyframes` offsets. Position following uses
the parent's visible bounding-box center, or its CSS animation displacement.
Velocity/rotation following and spring settings (`damping`, `stiffness`) are
unsupported and produce named errors; they are not silently simulated.
Use `pxl render file.pxl --animation move --gif -o move.gif`, or
`--spritesheet --fps 8 -o move.png`.

### Composition

Positioned layers place sprites directly with signed pixel offsets; they do not
need a `sprites` map. Grid layers use a character map, a `sprites` lookup and
`cell_size` (default `[1,1]`). Both can be used in the same composition.

```json5
{type:'sprite',name:'hero',size:[4,4],palette:{body:'gold'},regions:{body:{rect:[0,0,4,4]}}}
{type:'composition',name:'scene',size:[16,16],cell_size:[4,4],sprites:{H:'hero','.':null},layers:[
  {name:'grid',map:['H...','....','....','....']},
  {sprite:'hero',x:8,y:8,opacity:0.75},
]}
```

Layers draw first to last. Transforms run before placement; blend and opacity
apply when placed. Sprites may span multiple cells without warnings. Content
outside the canvas is clipped with a warning (an error under `--strict`).
`cell_size` sets grid spacing, not a limit on sprite dimensions. Render with
`pxl render file.pxl --composition scene -o scene.png`.

Render multiple source files into one shared registry with
`pxl render palettes.pxl sprites.pxl scene.pxl -c scene -o scene.png`.
Inputs load in argument order; directories load `.pxl` and `.jsonl` files
recursively in sorted path order. Parse diagnostics keep the source filename
and line. Without `-o`, output naming uses the first source file.

### Recoloring and Reuse

```json5
{type:'sprite',name:'leaf',size:[4,4],palette:{body:'green'},regions:{body:{polygon:[[0,3],[2,0],[3,3]]}}}
{type:'variant',name:'autumn',base:'leaf',palette:{body:'orange'}}
```

Use semantic token names so palettes can be swapped without changing geometry.
A sprite `source` can reuse another sprite with a palette or transform override.

## Complete Example

Save this as `coin.pxl`:

```json5
{type:'palette',name:'coin',colors:{outline:'#8B6914',gold:'#FFD700',shine:'#FFFACD'}}
{type:'sprite',name:'coin',size:[8,8],palette:'coin',regions:{
  outline:{stroke:[1,1,6,6],round:2},
  gold:{fill:'inside(outline)'},
  shine:{points:[[3,2],[4,3]]},
}}
```

Run `pxl validate coin.pxl`, then `pxl render coin.pxl --sprite coin -o coin.png`.
Inspect the PNG at native scale and enlarged scale; text alone cannot establish
that a drawing looks right.

## Best Practices

### DO

- Describe shapes with semantic tokens; use points for deliberate pixel details.
- Define palettes and referenced sprites before consumers.
- Validate and read errors and warnings before rendering. `--strict` also fails
  on warnings. Do not rely on lenient rendering to prove source correctness.
- Use small reusable sprites and draw scene layers from far to near.
- Choose a consistent coordinate projection for isometric scenes.
- Keep changing parameters in your generator (for example Python); source stores
  the resulting pixel-art description.

### DON'T

- Use brace-wrapped tokens as region keys or assume arbitrary SVG paths work.
- Assume every parsed setting affects pixels; read unsupported-setting diagnostics.
- Treat keyframe animation transforms and region transforms as the same grammar.
- Assume a successful render means no content was clipped.

## Commands

`pxl prime --brief` gives a compact guide; `--section format`, `examples` or
`tips` extracts a section. `pxl validate file.pxl --json` returns diagnostics;
`pxl agent-verify < file.pxl` provides agent-oriented verification.
`pxl mask file.pxl --list --json` lists assets, and
`pxl mask file.pxl --sprite coin --count --json` inspects token coverage.
`pxl import image.png -o output.pxl` imports a PNG image.
`pxl import icon.svg --size 32x24 -o icon.pxl` imports SVG geometry, scaled from
its viewBox (or width/height) and snapped to the pixel grid. SVG input is detected
by extension or XML content; omitted `--size` uses the source dimensions.
Fills become palette tokens named by id, then class, then a stable generated name.
Groups preserve document order and inherit fill and transforms (translate, scale,
rotate, matrix). Inline fill styles and CSS color values are supported. Unfilled
strokes become open paths or polylines. Unsupported elements, including gradients,
text, filters, masks, clipPath, use, image, stylesheets, and unknown tags, are
reported individually on stderr; supported content still imports.

### Project Builds

`pxl build` reads `pxl.toml` and builds assets from a source directory. Save the
complete coin example above as `src/pxl/coin.pxl` beside this configuration:

```toml
[project]
name = "coin-example"
src = "src/pxl"
out = "build"

[[images]]
sprite = "coin"
scale = 3
out = "build/coin-small.png"

[[images]]
sprite = "coin"
scale = 6
out = "build/coin-large.png"
```

Run `pxl build` from the directory containing `pxl.toml` to render both targets
in one process. Each `[[images]]` entry selects a `sprite` (including variants)
or a `composition`, a positive integer `scale`, and an `out` path relative to
the project directory. An optional `palette = { FROM = "TO" }` applies the same
simultaneous palette replacements as `pxl render --palette FROM=TO`.
Unchanged targets are skipped; source, scale, palette, or output changes rebuild
the affected target.
`pxl build --dry-run` previews work; `pxl build --watch` rebuilds on changes.

## Workflow

Generate source, validate, render, inspect, then iterate. Inspect silhouettes,
palette discipline, stray pixels and lighting consistently. Prefer small
changes and frequent renders over judging a large source dump without images.


### SVG shape spellings

Array spellings remain supported. SVG attribute objects are equivalent:

| Array form | SVG form |
|---|---|
| `rect: [2,4,12,8], round: 2` | `rect: {x:2, y:4, width:12, height:8, rx:2}` |
| `circle: [5,6,1]` | `circle: {cx:5, cy:6, r:1}` |
| `ellipse: [8,10,5,3]` | `ellipse: {cx:8, cy:10, rx:5, ry:3}` |
| `line: [[12,10],[14,8],[15,9]], thickness: 1` | `polyline: [[12,10],[14,8],[15,9]], "stroke-width": 1` |
| `polygon: [[4,0],[8,0],[6,3]]` | `polygon: "4,0 8,0 6,3"` |

Coordinates and dimensions use the same nonnegative integers as arrays.
Rectangle `rx` is optional and maps to `round`; an explicit region `round`
takes precedence. All other object attributes are required. Unknown attributes
are errors listing the accepted names. Polygon strings accept comma and/or
whitespace separators between coordinate pairs.

Polylines are open strokes, with the same joins, caps and clipping as open SVG
paths. `stroke-width` maps to `thickness` (default 1); specifying both is an
error. `pxl fmt` preserves object versus array shapes, polygon strings, and the
`stroke-width` spelling, including inside compound shapes.

## Extracting an object

`pxl extract scene.pxl -c NAME > standalone.pxl` prints the named object and
every dependency in load order, once each. It follows sprite palettes, source
and inheritance, variant and composition bases, sprite maps, positioned/nested
layers, and animation frames, keyframes and sources. Comments immediately above
objects travel with them. Included palettes are embedded, so the result can be
moved and rendered independently. Missing references and cycles are errors.

Use `--json` for names and kinds in the same order. Python exposes
`Registry.closure(name)` after loading source; WASM exposes `closure(text, name)`
and `Project.closure(name)` for projects with supplied include files.

## Palette swaps at render time

Keep geometry shared between themes and replace named palettes when rendering:

```json5
{type:'palette',name:'site_dark',colors:{ink:'#112233',accent:'#AA3322'}}
{type:'palette',name:'site_light',colors:{ink:'#DDEEFF',accent:'#2277AA'}}
{type:'sprite',name:'scene',size:[2,1],palette:'site_dark',regions:{ink:{points:[[0,0]]},accent:{points:[[1,0]]}}}
```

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
[project]
name = "themes-example"
src = "src/pxl"
out = "build"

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

## Python generators

Use `pixelsrc.Document` to build canonical `.pxl` with named palettes, region
sprites, positioned compositions, and timed animation frames. The
[Python guide](book/src/integrations/python.md) contains complete runnable
examples, bitmap rect merging, reuse with source/variants, and validation.

## Lossless animations with alpha

Use APNG or animated WebP when frames need partial transparency or millisecond timing:

```json5
{type:'palette',name:'glow',colors:{x:'#FF880080'}}
{type:'sprite',name:'a',size:[1,1],palette:'glow',regions:{x:{rect:[0,0,1,1]}}}
{type:'sprite',name:'b',size:[1,1],palette:'glow',regions:{x:{rect:[0,0,1,1]}}}
{type:'animation',name:'pulse',frames:['a','b'],frame_durations:[15,45],loop:true}
```

```bash
pxl render pulse.pxl --animation pulse --apng -o pulse.png
pxl render pulse.pxl --animation pulse --webp -o pulse.webp
```

Both formats are lossless, retain full eight-bit alpha, and use the same rendered
frames as GIF. `--gif`, `--apng`, `--webp`, and `--spritesheet` are mutually
exclusive. Per-frame GIF delays must be multiples of 10 ms; APNG/WebP accept
15 ms. `loop:true` plays forever and `loop:false` plays once. Without `-o`,
APNG uses `.png` and WebP uses `.webp`.

WASM exports `render_to_apng(source, "pulse")` and
`render_to_webp(source, "pulse")`, returning encoded bytes (empty on error).
Python exports the same calls, returning `bytes` and raising `ValueError` on
invalid input. These embedded calls render frame-array animations using sprite
or composition names.

Project animation previews select a container in `pxl.toml`:

```toml
[project]
name = "animation-preview"
src = "src/pxl"
out = "build"

[animations]
sources = ["animations/*.pxl"]
preview = true
preview_format = "apng" # "gif" (default), "apng", or "webp"
preview_scale = 1
```

`pxl build` also writes a spritesheet of each animation to
`build/animations/<file>.png` (`<file>_sheet.png` next to an APNG preview).

APNG stores delays as a 16-bit numerator/denominator pair. Durations that cannot
be represented exactly return an error. WebP supports delays up to 16777215 ms;
frame dimensions are limited to 16384 pixels per side. Per-frame source overrides
retain the supported 1–655350 ms range.
