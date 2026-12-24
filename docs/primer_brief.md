# Pixelsrc Quick Reference

Write JSON5 `.pxl` objects with named regions and pixel coordinates. Validate,
render and inspect the image. The example is a complete standalone file.

```json5
{type:'sprite',name:'coin',size:[8,8],palette:{gold:'#FFD700',shine:'#FFFACD'},regions:{gold:{rect:[1,1,6,6],round:1},shine:{points:[[2,2]]}}}
{type:'composition',name:'scene',size:[16,16],layers:[{sprite:'coin',x:4,y:4}]}
{type:'animation',name:'bounce',duration:'400ms',keyframes:{from:{sprite:'coin'},to:{offset:[0,2]}}}
```

## Shapes and Modifiers

Use `rect`, `stroke`, `points`, `line`, `circle`, `ellipse`, `polygon` or `path`.
Paths support `M/m L/l H/h V/v C/c S/s Q/q T/t A/a Z/z`, compact numbers and repeats.
`coverage: 'center'` fills a polygon without the one-pixel tip at a single top point.
Closed subpaths use `fill-rule:"nonzero"` (or `"evenodd"`); open paths use `thickness`.
Curves flatten at 0.25 pixel tolerance. Invalid paths report their parser cause.
A region key is its color token, or set `token: 'eye'` to give the region any name.
Compound regions use `union`, or `base` with `subtract`/`intersect`.
`from: 'body'` copies a region written earlier or later; to outline several shapes,
use `both: {union: [{from: 'head'}, {from: 'body'}]}` as the source, written before them.
`fill: 'inside(outline)'` fills a named boundary. `auto-outline` surrounds a
source region (`connectivity: 4` leaves its corners open); `auto-shadow` offsets it. `round` rounds corners and `thickness`
widens strokes/lines. `repeat: [2,2]` plus `spacing: [1,1]` tiles shapes.
`translate: [dx,dy]` shifts pixels. Region `transform` uses exact integer
translations/scales and quarter-turn rotations. Higher `z` draws on top.

## Animation and Scenes

Frame arrays use `frames: ['coin','coin']`, `duration: 100` and optional
`frame_durations: [100,'200ms']`. CSS keyframes interpolate offset, opacity and
supported transforms over total duration. Scale factors must satisfy `0 < s <= 64`.
Keyframe `regions: {jaw: {translate: [0, 3]}}` animate one region inside the
sprite (`translate`, `opacity`, `transform`, `token`); dependents re-resolve per frame.
Position-following attachment chains support anchors, frame delays and explicit
offsets; velocity/rotation following and spring settings are errors.

Positioned composition layers use `{sprite:'coin',x:4,y:4}` with signed pixel
offsets; no `sprites` map is needed. Grid layers instead use `sprites`, `map`
and `cell_size`. Layers draw in order; off-canvas content is clipped.

## Commands

`pxl validate file.pxl` checks errors; add `--strict` to fail on warnings too.
`pxl render file.pxl --sprite coin -o coin.png` renders a sprite.
Use `--composition scene` for a scene, or `--animation bounce --gif` for GIF.
`--spritesheet --fps 8` samples an animation into a sheet.
`pxl build` reads source/output settings from `pxl.toml`; `--watch` rebuilds.
`pxl prime` gives the full guide, including a project configuration example.

Use semantic tokens (`skin`, `outline`), define palettes and sprites before their users,
keep generators' parameters outside the format, and inspect every rendered PNG.
