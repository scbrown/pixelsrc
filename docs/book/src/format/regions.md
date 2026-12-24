# Regions & Shapes

Regions define the visual structure of a sprite using geometric primitives. Each region is a named area that takes the color of a palette token.

## Overview

```json5
{
  type: "sprite",
  name: "hero",
  size: [16, 16],
  palette: "hero",
  regions: {
    outline: { stroke: [0, 0, 16, 16] },
    skin: { fill: "inside(outline)", y: [4, 12] },
    eye: { points: [[5, 6]], symmetric: "x" }
  }
}
```

Unlike the legacy grid format, regions scale with semantic complexity rather than pixel count. A 64x64 sprite takes the same space as an 8x8 sprite if they have similar structure.

### Names and tokens

The name of a region is also its palette token: `skin` above has the color of the
palette entry `skin`. Set `token` to give the region another entry, which leaves
the name free. Several regions can then share one color:

```json5
{
  type: "sprite",
  name: "face",
  size: [8, 8],
  palette: { skin: "#ffcc99", eye: "#333333" },
  regions: {
    skin: { rect: [0, 0, 8, 8] },
    left_eye: { token: "eye", points: [[2, 3]] },
    right_eye: { token: "eye", points: [[5, 3]] }
  }
}
```

- References between regions, such as `fill: "inside(left_eye)"`, `except`, `from`,
  `within` and the `remove` list of an `extends` sprite, use the name.
- Palettes, the `palette` and `tokens` of a [variant](variant.md), `pxl mask` and
  `pxl draw` use the token.
- A token that the palette does not have is reported by its own name and drawn in
  magenta, like a region name that is not in the palette.

## Shape Primitives

### Points

Individual pixels at specific coordinates.

```json5
eye: { points: [[2, 3], [5, 3]] }
```

### Line

Bresenham line between points.

```json5
mouth: { line: [[3, 6], [5, 6]] }

// Multiple segments
crack: { line: [[0, 0], [2, 3], [4, 2]] }
```

Optional: `thickness` (default: 1)

A line uses a square brush of exactly `thickness` pixels along its Bresenham
centreline, including end caps and polyline joins. Odd widths are centred;
even widths place the extra pixel toward negative x/y. For example, a horizontal
line from `[2, 4]` to `[5, 4]` with thickness 3 covers x=1..6 and y=3..5.
Thickness 0 produces no pixels. Thickness 1 preserves the original centreline.
The same rule applies to lines nested inside compound regions. Rendering clips
the result at the canvas boundary after region modifiers and z-ordering.

### Rectangle

Filled rectangle.

```json5
body: { rect: [2, 4, 12, 8] }  // [x, y, width, height]
```

Optional: `round` (corner radius)

`round: r` cuts each corner along a quarter circle of radius `r`, centred
`r - 1/2` pixels in from the corner pixel; pixels whose centre falls outside it
are not painted. The radius is clamped to `min(r, width/2, height/2)`, so a
large value gives the roundest corner that fits. `round: 0` or `1` leaves the
rectangle square.

```json5
panel: { rect: [0, 0, 8, 6], round: 2 }
// .######.
// ########
// ########
// ########
// ########
// .######.
```

### Stroke

Rectangle outline (unfilled).

```json5
outline: { stroke: [0, 0, 16, 16] }
```

Optional: `thickness`, `round`

With `round`, the outline follows the rounded rectangle (same radius rule) and
keeps its `thickness`:

```json5
frame: { stroke: [0, 0, 8, 8], round: 4 }
// ..####..
// .#....#.
// #......#
// #......#
// #......#
// #......#
// .#....#.
// ..####..
```

### Ellipse

Filled ellipse.

```json5
head: { ellipse: [8, 4, 6, 4] }  // [cx, cy, rx, ry]
```

### Circle

Shorthand for equal-radius ellipse.

```json5
dot: { circle: [4, 4, 2] }  // [cx, cy, r]
```

### Polygon

Filled polygon from vertices.

```json5
hair: {
  polygon: [[4, 0], [12, 0], [14, 4], [2, 4]]
}
```

Optional: `coverage`, which says what a corner `[x, y]` is and so which pixels
the polygon covers.

- `"corners"` (default): a corner is the pixel `[x, y]`, and every corner is
  painted. A polygon from 0 to 16 is 17 pixels wide. A roof with one point at the
  top therefore starts with a row of one pixel, which looks like a spike when the
  sides are flatter than 45 degrees. A slanted edge that falls between two pixels
  is rounded toward the corner it starts from, so listing the corners the other
  way round can move it by a pixel.
- `"center"`: a corner is a point of the pixel grid, the top left corner of the
  pixel `[x, y]`, as in SVG. A pixel is painted when its center is inside the
  polygon or on its edge (even-odd). A polygon from 0 to 16 is 16 pixels wide,
  like `rect: [0, 0, 16, 4]`; the winding does not matter and a symmetric polygon
  gives a symmetric picture. A tip narrower than a pixel paints nothing.

```json5
roof: { polygon: [[8, 0], [16, 4], [0, 4]], coverage: "center" }
```

```
"corners" (default)          "center"
........#........            .......##........
......#####......            .....######......
....#########....            ...##########....
..#############..            .##############..
#################            .................
```

`coverage` applies to `polygon` only, also inside a compound region.

> **Tip**: Keep polygons simple (3-5 vertices). Complex polygons with 6+ vertices may cause fill artifacts. Use `union` of simpler shapes instead.

### Path

SVG path syntax with absolute (uppercase) and relative (lowercase) commands.

```json5
complex: {
  path: "M2,0 L6,0 L8,2 L8,6 L6,8 L2,8 L0,6 L0,2 Z"
}
```

**Supported commands:**
- `M x,y` - Move to
- `L x,y` - Line to
- `H x` - Horizontal line to
- `V y` - Vertical line to
- `C` / `S` - Cubic Bézier / smooth cubic
- `Q` / `T` - Quadratic Bézier / smooth quadratic
- `A` - Elliptical arc
- `Z` - Close path

Repeated coordinates implicitly repeat the command; extra pairs after `M` are
lines. Compact signs, decimal points and exponents follow SVG number syntax.
Curves flatten at 0.25 pixel tolerance; arcs first approximate cubics within
0.05 pixel. Each `M` starts a separate subpath. Closed subpaths use the `nonzero`
fill rule by default; `fill-rule: "evenodd"` also supports holes. Boundaries are
included in the pixel fill. Open subpaths draw strokes using `thickness`
(default 1), with the same square brush and caps as `line`.

### Fill

Flood fill inside a boundary.

```json5
skin: { fill: "inside(outline)" }
```

Optional: `seed: [x, y]` selects an enclosed starting pixel. If omitted, the
renderer chooses an enclosed pixel near the boundary's bounding-box centre,
including for concave shapes. A seed on the boundary, outside the canvas or
connected to the exterior produces a warning and an empty fill. Open boundaries
have no enclosed interior and also warn. Nested fills in compound operations wait
for their referenced boundary.

A numeric `seed: 42` remains a jitter seed; it does not choose a fill coordinate.
Rust callers constructing `RegionDef` use `RegionSeed::Random(42)` or
`RegionSeed::Fill([x, y])` instead of a bare integer. Existing `.pxl` numeric
seeds remain compatible.

## Compound Operations

### Union

Combine multiple shapes.

```json5
hair: {
  union: [
    { rect: [2, 0, 12, 2] },
    { rect: [0, 2, 16, 2] }
  ]
}
```

### Subtract

Remove shapes from a base.

```json5
face: {
  base: { rect: [2, 4, 12, 8] },
  subtract: [
    { points: [[5, 6], [10, 6]] }  // eye holes
  ]
}
```

Or using token references:

```json5
skin: {
  fill: "inside(outline)",
  except: ["eye", "mouth"]
}
```

### Intersect

Keep only overlapping area.

```json5
visor: {
  intersect: [
    { rect: [2, 4, 12, 4] },
    { fill: "inside(helmet)" }
  ]
}
```

## Modifiers

### Symmetry

Auto-mirror across axis.

```json5
eye: {
  points: [[4, 6]],
  symmetric: "x"  // mirrors to [11, 6] for 16-wide sprite
}
```

**Values:**
- `"x"` - Horizontal mirror (around canvas center)
- `"y"` - Vertical mirror (around canvas center)
- `"xy"` - Both axes (4-way symmetry)
- `8` - Mirror around specific x-coordinate

### Range Constraints

Limit region to specific rows or columns.

```json5
hair: {
  fill: "inside(outline)",
  y: [0, 4]  // rows 0-4 inclusive
}

"left-arm": {
  fill: "inside(outline)",
  x: [0, 8]  // columns 0-8 inclusive
}
```

`x: [min, max]` and `y: [min, max]` are inclusive column and row bounds. They
clip the rasterized shape after `repeat` and `jitter`, and before `except`,
`symmetric` and `translate`; pixels outside the bounds are dropped. A bound past
the canvas edge clamps to it rather than erroring. To limit to a single column
or row, give the same value twice, for example `x: [3, 3]`.

```json5
band: { rect: [0, 0, 8, 4], x: [2, 5], y: [1, 2] }
// ........
// ..####..
// ..####..
// ........
```

### Containment Validation

Validate that region stays within another.

```json5
pupil: {
  points: [[4, 6]],
  within: "eye"  // pxl validate checks this
}
```

The region must stay inside the bounding box of its target.

Note: `within` is a validation constraint checked after all regions are resolved. It's distinct from `fill: "inside(X)"` which is a pixel-affecting operation.

### Adjacency Validation

Ensure region touches or overlaps another; diagonal neighbors count.

```json5
shadow: {
  fill: "inside(outline)",
  "adjacent-to": "skin",
  y: [10, 14]
}
```

### Z-Order

Regions paint from lowest to highest z. Equal-z regions retain their source
definition order, so with no z or role overrides, the last overlapping region
wins. Semantic roles still supply their existing default z values.

Region definitions use an ordered map throughout parsing, inheritance and
rendering. Extending a sprite retains inherited region positions; replacing a
region keeps its position, adding a new region appends it, and removal preserves
remaining positions. Rust callers use `indexmap::IndexMap<String, RegionDef>`
instead of `HashMap` for region maps. Palettes and rasterized-pixel lookups keep
their existing types.

```json5
detail: {
  points: [[8, 8]],
  z: 100  // renders on top
}
```

## Transform Modifiers

### Repeat

Tile a shape.

```json5
bricks: {
  rect: [0, 0, 4, 2],
  repeat: [8, 16],
  spacing: [1, 1],
  "offset-alternate": true
}
```

`repeat: [columns, rows]` copies the resolved shape on a grid. The step between
copies is the shape's bounding box plus `spacing: [x, y]` (default `[0, 0]`), so
the brick above repeats every 5 pixels across and every 3 down. With
`"offset-alternate": true`, every odd row shifts right by half a step, as in
brickwork. Copies are clipped to the canvas like any other pixels; the validator
reports clipped pixels. `spacing` and `offset-alternate` have no effect without
`repeat` and are reported as ignored.

### Geometric Transform

Rotate, translate, scale or mirror a region's shape.

```json5
sword: {
  line: [[0, 0], [0, 8]],
  transform: "rotate(90deg) translate(12, 4)"
}
```

`transform` is a space-separated sequence of operations applied left to right
to the region's rasterized pixels:

- `translate(x, y)` or `translate(x)` - move by whole pixels
- `scale(n)` or `scale(x, y)` - positive integer factors, nearest-neighbour
- `rotate(angle)` - `deg` or `rad`; positive is clockwise
- `flip-x`, `flip-y` - mirror across the pivot column or row

**Rotation must be a multiple of 90deg.** Arbitrary rotation is lossy in pixel
art, so pixelsrc never resamples: any other angle (radians count when within
1e-9 of a multiple of pi/2) is an `invalid_transform` error in `pxl validate`
and makes `pxl render` fail. A non-integer scale or offset, a zero scale, or an
unknown operation is the same error.

Every operation acts about one fixed pivot: the top-left pixel of the region's
bounding box before the transform. The pivot pixel stays put under `rotate`,
`scale` and `flip`, so order matters. The sword above is a vertical line from
(0, 0); `rotate(90deg)` lays it along row 0 to the left of the pivot (x 0 to -8),
and `translate(12, 4)` then moves it to x 4..12 on row 4. Written the other way
round, `translate(12, 4) rotate(90deg)` would rotate the moved line about
(0, 0) and leave it off the canvas.

`transform` applies to the resolved shape (after `union`, `base`/`subtract` and
`intersect`), before `repeat`, `jitter`, the `x`/`y` range limits, `except`,
`symmetric` and the `translate` field.

### Jitter

Controlled randomness.

```json5
grass: {
  points: [[0, 15], [4, 15], [8, 15], [12, 15]],
  jitter: { y: [-2, 0] },
  seed: 42
}
```

`jitter: { x: [min, max], y: [min, max] }` moves each element by a whole-pixel
offset drawn from the inclusive range; either axis may be omitted. An element is
one tile when `repeat` is set, otherwise one point of a `points` region,
otherwise the whole shape. Offsets come from `seed` (default `0`), so the same
seed always gives the same picture, and a different seed gives a different one.
Jitter applies after `repeat` and before `except`, `symmetric` and `translate`.

### Fields that have no effect

A region field that cannot change the pixels is never dropped silently. The
region still renders, and both `pxl render` and `pxl validate` warn; with
`--strict` the warning is an error. This includes regions nested inside
`union`, `base`, `subtract` or `intersect`.

- **Unknown fields**, such as a misspelled name, are reported as
  `Unknown region field '<name>' was ignored` by the renderer and as
  `unknown_field` by the validator. `pxl fmt` keeps them.
- **Known fields that do not apply to the region** are reported as
  `Region field '<name>' is not supported and was ignored` by the renderer and
  as `ignored_modifier` by the validator:

| Field | Applies only to |
|---|---|
| `spacing`, `offset-alternate` | a region with `repeat` |
| `thickness` | `line`, `polyline`, `stroke`, `auto-outline`, and a `path` with an open subpath |
| `round` | `rect`, `stroke` |
| `fill-rule` | `path` |
| `coverage` | `polygon` |
| `offset` | `auto-shadow` |
| `origin` | a region derived with `from: "name"` |
| `to`, numeric `from` | `inset` |
| `connectivity` | `inset`, `auto-outline` |
| `seed` | a number needs `jitter`, `[x, y]` needs `fill` |
| `token`, `z`, `role`, `within`, `adjacent-to` | a named region, not one nested in a compound |

A region draws one shape. A second shape field, or a compound operation next to
a shape, is reported as well, for example `circle alongside rect`. A `jitter`
without `x` or `y`, a `symmetric` other than `"x"`, `"y"` or `"xy"`, and a
region-level `antialias` also have no effect and are reported.

## Regions Made from Other Regions

`from: "name"` copies the pixels of another region, optionally through a
[transform](https://github.com/scbrown/pixelsrc/blob/main/docs/spec/format.md#derived-regions). The region it names may be written
earlier or later. An outline round two shapes needs no particular order:

```json5
{
  type: "sprite",
  name: "figure",
  size: [16, 16],
  palette: { outline: "#000000", both: "#00000000", head: "#ffcc99", body: "#4169e1" },
  regions: {
    outline: { "auto-outline": "both" },
    both: { union: [{ from: "head" }, { from: "body" }] },
    head: { circle: [7, 5, 3] },
    body: { rect: [4, 8, 7, 5] },
  },
}
```

`both` is written before `head` and `body`, so they are painted on top of it; see
[Region Resolution Order](#region-resolution-order).

## Auto-Generation

### Inset bands

`inset: "glyph"` selects pixels inside another region according to their depth
from its boundary. `from` is inclusive (default 0); `to` is exclusive (omitted
means all deeper pixels). The outermost pixel layer has depth 0. Connectivity
is 8 by default; set `connectivity: 4` for cardinal-neighbor distance. Holes and
every disconnected component contribute boundaries.

```json5
regions: {
  glyph: { rect: [0, 0, 9, 9] },
  line1: { inset: "glyph", from: 0, to: 2, z: 1 },
  line2: { inset: "glyph", from: 2, to: 4, z: 1 },
  core: { inset: "glyph", from: 4, connectivity: 8, z: 1 },
}
```

These bands are disjoint and remain subsets of `glyph`; an open-ended range
also provides an inward shrink. Source regions can be declared later and inset
references work inside compound regions. Missing sources, invalid connectivity
and reversed ranges are diagnosed. The operation does not change its source or
depend on canvas clipping.

### Auto-Outline

Generate a silhouette outline around another region. The source region is
dilated outward and the source is subtracted, leaving a band `thickness` pixels
wide that surrounds it. Give the outline a lower `z` than its source so the
source draws on top.

```json5
regions: {
  outline: { "auto-outline": "body", thickness: 1, z: 0 },
  body:    { rect: [3, 3, 4, 4], z: 1 },
}
```

`thickness` defaults to `1`. The source must be defined and non-empty; if it is
missing the region resolves to zero pixels and the validator flags it.

`connectivity` selects which neighbors the outline takes. The default, `8`, also
takes the diagonal ones, so convex corners are filled. `4` takes only the
neighbors above, below, left and right, so the corners stay open, as in most
hand-drawn outlines:

```json5
outline: { "auto-outline": "body", connectivity: 4 }
```

```
connectivity: 8 (default)    connectivity: 4
#####                        .###.
#ooo#                        #ooo#
#ooo#                        #ooo#
#ooo#                        #ooo#
#####                        .###.
```

With a `thickness` above `1` the corners of a 4-connected outline are cut as a
diagonal staircase. Any other value is reported and the default is used.

An outline that leaves the canvas is clipped, and `pxl validate` reports it. If
that is intended, for example on a tile that joins its neighbor at the edge,
limit the outline to the canvas with the `x` and `y` ranges:

```json5
// 16x16 tile whose body touches the left and right edges
outline: { "auto-outline": "body", x: [0, 15] }
```

### Auto-Shadow

Generate drop shadow.

```json5
shadow: {
  "auto-shadow": "body",
  offset: [1, 1]
}
```

### Background

Shorthand to fill all unoccupied pixels.

```json5
_: "background"
```

## Region Resolution Order

Regions are processed in three steps:

1. **Shape resolution** follows the names. A region is worked out after every
   region it names in `from`, `fill`, `except`, `inset`, `auto-outline` or
   `auto-shadow`, also inside compound operations. The named region may be written
   earlier or later. Regions that do not depend on each other keep the written order.

2. **Painting** follows `z`, and the written order where `z` is equal. Naming a
   region does not change what is painted on top: a copy or a shadow written before
   its source lies below it, one written after it lies above it.

3. **Validation**: `pxl validate` checks the constraints (`within`, `adjacent-to`).
   These can reference any region.

```json5
regions: {
  skin: { fill: "inside(outline)" },         // OK: outline is worked out first
  outline: { stroke: [0, 0, 16, 16] },
  pupil: { points: [[6, 7]], within: "eye" }, // OK: within is validation-only
  eye: { rect: [5, 6, 2, 2] }
}
```

Regions that need each other can not be worked out. The circle is reported with
the names in it:

```json5
regions: {
  a: { from: "b" },  // ERROR: regions refer to each other in a circle: a -> b -> a
  b: { from: "a" }
}
```

A circle of `from` alone is an error. A circle through another reference, such as
two regions that are `except` each other, is a warning and an error with
`--strict`; one of the references in it is then ignored.

## Visual Reference

Here's how common shapes map to coordinates:

```
CIRCLE: circle: [cx, cy, r]
Example: circle: [16, 12, 8]

       0   4   8  12  16  20  24  28  32
     4 │         ●●●●●●●               │  ← radius 8
     8 │       ●●       ●●             │
    12 │      ●    (16,12)  ●          │  ← center
    16 │       ●●       ●●             │
    20 │         ●●●●●●●               │

RECTANGLE: rect: [x, y, w, h]
Example: rect: [8, 16, 16, 8]

       0   4   8  12  16  20  24  28  32
    16 │        ████████████████       │  ← y=16 (top)
    20 │        ████████████████       │
    24 │        ████████████████       │  ← y=24 (top + height)
               ↑               ↑
             x=8            x=24 (x + width)

POLYGON (Triangle): polygon: [[16,4], [4,28], [28,28]]

       0   4   8  12  16  20  24  28  32
     4 │               ▲ (16,4)        │  ← tip
    12 │             █████             │
    20 │           █████████           │
    28 │ (4,28)  █████████████ (28,28) │  ← base

COMBINED: Skull silhouette (circle + rect + polygon)

       0   4   8  12  16  20  24  28  32
     4 │         ●●●●●●●               │
     8 │       ●●●●●●●●●●●             │  ← circle (cranium)
    12 │      ●●●●●●●●●●●●●            │
    16 │       ●●●●●●●●●●●             │
    20 │        ████████████████       │
    24 │        ████████████████       │  ← rect (mid-face)
    28 │        ████████████████       │
    32 │         ██████████████        │
    36 │          ████████████         │  ← polygon (jaw taper)
```

> **Design tip**: Start with 2-3 basic shapes (circle + rect + polygon) for silhouettes. Get proportions right before adding detail.

## Rings and arcs

`ring: [cx, cy, outer_radius, inner_radius]` produces a circle minus its inner
disk, using the same pixel-art rounding as `circle`. At the horizontal center
line each side is `outer_radius - inner_radius` pixels thick. An inner radius
of zero produces a filled disk. Equal radii produce an empty ring.

`arc: [cx, cy, outer_radius, inner_radius, start_deg, end_deg]` selects a sector
of that ring. Angles increase clockwise in screen coordinates from the positive
x axis. The start ray is included and the end ray excluded. End angles wrap
through zero; a sweep of at least 360 degrees in either direction produces the
full ring, and equal angles produce an empty region. Inner radius zero gives
a pie slice, including its center for a nonempty sweep.

```json5
{ type: "sprite", name: "turn", size: [17, 17], palette: { band: "#ffc91480" },
  regions: { band: { arc: [8, 8, 7, 5, 0, 90] } } }
```

Centers and radii are integers, outer radius must be positive, and
`0 <= inner <= outer`. Angles must be finite. Invalid values produce named
validation errors, including inside compound regions without an explicit canvas.
Rings and arcs support the same compound operations and modifiers as circles.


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
