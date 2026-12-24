# pixelsrc roadmap

Last updated 2026-12-24. Dates are targets and will move.

pixelsrc is a text format for pixel art that people can read and language models can
write reliably. The aim is that a model gets a valid `.pxl` file right on the first
attempt, that you can read the same file and picture the result, and that a changed
sprite makes a diff you can review. The compiler stays a thin layer between text and
pixels: it is not an image editor and does not replace Aseprite. The full version is in
[VISION.md](docs/VISION.md).

## Timeline

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="docs/assets/roadmap/timeline-phone.svg">
    <img src="docs/assets/roadmap/timeline.svg" width="960" alt="Pixelsrc roadmap, December 2026 to May 2027. Now, December: release 0.15, builds that skip nothing, and a share picture that loads. Next, January: animations in engine files. February: an AI guide that knows your role. Later, March: export to Tiled and CSS. April: tile edges that match. May: import that names what it sees. The picture is a pixel-art landscape from a snowy night to a spring dawn. A small painter with a brush walks across it and turns a blueprint into the finished scene.">
  </picture>
</p>

The scene is drawn with pixelsrc. The painter walks over a blueprint and leaves the
finished picture behind, but there is only one drawing: both are the same source
([timeline.pxl](docs/assets/roadmap/timeline.pxl))
rendered with two palettes.

## Already here

**Shapes with names.** You write `outline`, `gold` and `shine`; the compiler finds the pixels. [Format](docs/spec/format.md)

<img src="docs/assets/readme/coin-24x.png" width="120" alt="A gold pixel-art coin with a dark outline and two shine pixels">

**Animation.** Frames, keyframes and timing, saved as GIF, APNG, WebP or a spritesheet. [This skull](examples/skull/README.md) is text too.

<img src="examples/skull/skull_talking.gif" width="160" alt="A pixel-art skull moving its jaw as if talking">

**New colors without redrawing.** `--palette paint=plan` turns the scene above into its blueprint. [Rendering](docs/book/src/cli/render.md)

<img src="docs/assets/roadmap/scene-paint.png" width="720" alt="The timeline scene in full color">
<img src="docs/assets/roadmap/scene-plan.png" width="720" alt="The same scene as a blue blueprint with light outlines">

**Atlases for game engines.** `pxl build` packs sprites and writes files for Godot, Unity and libGDX. [Atlas formats](docs/book/src/exports/atlas.md)

<img src="docs/assets/roadmap/atlas.png" width="720" alt="The objects from the timeline packed into one atlas image">

**Import.** Turn a PNG, SVG or Aseprite file into `.pxl` text you can edit. Left: an SVG. Right: the imported sprite. [Import](docs/book/src/cli/import.md)

<img src="docs/assets/roadmap/badge.svg" width="120" alt="A smooth round badge with a lightning bolt, as SVG"> <img src="docs/assets/roadmap/badge.png" width="120" alt="The same badge as 32 by 32 pixel art">

**A web editor.** Write on the left, see the sprite on the right, with nothing to install. [Try it](https://scbrown.github.io/pixelsrc/)

<img src="docs/assets/demos/web-editor-after.png" width="560" alt="The web editor with the source of a hero sprite and its preview">

## Now: December 2026

| Area | What you will notice | Where |
|---|---|---|
| Release 0.15 | Outlines can leave their corners open, and a misspelled region field is reported instead of being ignored. | [#154](https://github.com/scbrown/pixelsrc/pull/154), [#152](https://github.com/scbrown/pixelsrc/pull/152) |
| Godot files | Building twice gives the same files. Recolored variants are packed into the atlas, and two regions can share one color. Merged, and part of the next release. | [#153](https://github.com/scbrown/pixelsrc/pull/153) |
| Complete builds | A changed setting such as the atlas `padding` takes effect without `--force`, engine files cover every page of a large atlas, and every animation gets its spritesheet. A setting that has no effect is reported. Part of the next release. | [settings](docs/book/src/reference/config.md#settings-without-effect), [code](src/build/) |
| Share picture | A link to the web editor shows a picture in chats and posts. | [web editor](docs/book/src/integrations/web-editor.md) |

## Next: January and February 2027

| Area | What you will notice | Where |
|---|---|---|
| Engine animations, January | `pxl build` writes your animations into the Godot and Unity files. Today those files hold only the sprites, and the build tells you which animations it left out. | [backlog](docs/BACKLOG.md#animations-in-engine-files) |
| AI guide, February | `pxl prime` tells a model which features suit you, from a quick sketch to a game build. | [plan](docs/plan/persona-integration.md), [roles](docs/personas.md) |

## Later: March to May 2027

| Area | What you will notice | Where |
|---|---|---|
| Tiled and CSS, March | Export a tileset that opens in the Tiled map editor, or a spritesheet with ready CSS classes. | [backlog](docs/BACKLOG.md#game-engine-integration) |
| Tile edges, April | Say what a tile's edge connects to, and find out when two neighbors do not fit. | [backlog](docs/BACKLOG.md#edge-constraints-for-tiling) |
| Import with names, May | An imported picture gets regions called `sword` and `helmet` instead of `c3` and `c7`. | [plan](docs/plan/phase-semantic-import.md) |

## Open questions

These are not decided. Ideas are welcome in an [issue](https://github.com/scbrown/pixelsrc/issues).

- **Tile edges:** should a mismatch be an error or only a hint? How should corners work,
  where four tiles meet? ([backlog](docs/BACKLOG.md#edge-constraints-for-tiling))
- **Import with names:** models trained on photos may not understand pixel art. Is a
  ready-made model good enough, and how large may it be?
  ([plan](docs/plan/phase-semantic-import.md#open-questions))
- **Notes inside a file:** should `.pxl` have a place for author, license and intent, or
  does that stay outside the format? ([backlog](docs/BACKLOG.md#metadata--frontmatter))

## How this page is kept

The plans above do not set dates; the months here are our best guess at an order. A pull
request that finishes something on this page updates the page too. The timeline's labels
are in [render-roadmap.py](scripts/render-roadmap.py), and `just roadmap-assets` redraws it.
