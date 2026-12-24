# Python

Install `pixelsrc` with `pip install pixelsrc`. Add `pixelsrc[images]` to use
`RenderResult.to_pil()`, or `pixelsrc[numpy]` for `to_numpy()`.

## Building a document

The builder writes canonical `.pxl` through the native formatter. Keep the file
as the artwork artifact and the script as its generator:

```python
import pixelsrc as px

doc = px.Document()
doc.comment("A gold banner with eight palette animation frames.")
pal = doc.palette("theme", _="transparent", gold="#ffc914", coral="#ff5a1f")
band = doc.sprite("band", size=(32, 8), palette=pal)
band.rect("gold", 0, 0, 32, 8)

scene = doc.composition("banner", size=(640, 56))
for i in range(20):
    scene.place(band, x=i * 32, y=0)

anim = doc.animation("pulse")
for t in range(8):
    frame = band.derive(f"frame_{t}", palette={"gold": f"#{t * 32:02x}c914"})
    anim.frame(frame, ms=80)

doc.check()
doc.save("banner.pxl")
image = doc.render("banner")
assert (image.width, image.height) == (640, 56)
assert px.format_pxl(doc.to_pxl()) == doc.to_pxl()
# With pixelsrc[images]: image.to_pil().save("banner.png")
```

`place()` emits positioned `{sprite, x, y}` layers. Overlapping sprite canvas
rectangles and placements outside the composition canvas raise `ValueError` at
`check()`. Touching edges are allowed; transparent pixels still occupy their
sprite's placement rectangle. Objects referenced by builders must belong to the
same document.

`check()` runs the existing validator and raises `ValueError` for its warnings
and errors, with the object name. This includes undefined palette tokens,
invalid colors, and regions extending beyond the sprite canvas. `save()` and
`to_pxl()` serialize without implicitly running checks; call `check()` first
when you want strict generation.

## Reusing geometry and importing a bitmap

```python
import pixelsrc as px

doc = px.Document()
warm = doc.palette("warm", _="transparent", ink="#ff5a1f")
cool = doc.palette("cool", _="transparent", ink="#367cff")
icon = px.Sprite.from_grid(
    ["{_}{ink}{ink}{_}", "{_}{ink}{ink}{_}", "{ink}{ink}{ink}{ink}"],
    document=doc, name="icon", palette=warm,
)
blue = icon.recolor(cool)
green = icon.derive("green", palette={"ink": "#00cc77"})
doc.check()
doc.save("icons.pxl")
assert doc.render(blue.name).width == 4
assert doc.render(green.name).height == 3
```

`Sprite.from_grid()` merges equal horizontal runs on adjacent rows into rects.
Rows may also be lists of token names or strings of single-character tokens.
`recolor(palette, name=...)` registers a sprite with `source`, while
`derive(name, palette=..., tokens=..., transform=...)` registers a variant.
Neither repeats the base geometry. Generated names default to
`<sprite>_<palette>` for recoloring and `<sprite>_variant` for derivation; pass
explicit names for repeated derivations.

## Region shapes

Use `rect`, `stroke`, `circle`, `ellipse`, `points`, `line`, `polygon`, or `path`
for common shapes. `region(name, **definition)` accepts every existing region
shape and modifier, including `union`, `subtract`, `intersect`, `ring`, `arc`,
`polyline`, derived regions, and constraints. Repeated calls for one name
combine shapes with `union`; keyword modifiers retain their PXL spelling. The name is
the palette token, unless `token="..."` gives another one.

```python
import pixelsrc as px

doc = px.Document()
sprite = doc.sprite("badge", size=(16, 16), palette={"ink": "#ffc914"})
sprite.circle("ink", 8, 8, 5)
sprite.region("ink", rect=[1, 1, 2, 2])
doc.check()
doc.save("badge.pxl")
assert doc.render("badge").width == 16
```

For existing documents, the native `parse`, `validate`, `render`, and `Registry`
APIs remain available alongside the builder.

### Compositions and animations

`Registry` accumulates palettes, sprites, variants, compositions and animations
across `load`, `load_file` and `load_files` calls. Names returned by
`compositions()` and `animations()` are sorted and unique.

```python
reg = pixelsrc.Registry()
reg.load_files(["palettes.pxl", "scenes.pxl"])
scene = reg.render("scene", scale=4)
light = reg.render("scene", palette={"dark": "light"})
for frame, duration_ms in reg.render_frames("walk", scale=4):
    print(frame.width, frame.height, duration_ms)
with open("walk.gif", "wb") as output:
    output.write(reg.render_gif("walk", scale=4))
```

Named rendering resolves compositions, sprites and variants, including nested
compositions and positioned layers. Palette replacements use the CLI `--palette`
semantics and do not mutate the registry. Unknown names raise `ValueError` naming
the kinds searched. Animation methods support frame arrays with the same default
and per-frame durations as `render_to_apng`; GIF uses the CLI encoder, including
its timing precision and loop behavior. Explicit GIF delays must be multiples
of 10 ms between 10 and 655350 ms; uniform delays use CLI quantization.

`render_to_png(source, scale=4)` and `render_to_rgba(source, scale=4)` also support
nearest-neighbor scaling. Scale defaults to 1 and must be between 1 and 255.
