# extract

Extract a named object together with its transitive dependencies into a standalone
Pixelsrc document:

```bash
pxl extract scene.pxl -c scene > standalone.pxl
pxl extract scene.pxl --name walk --json
```

`-c` / `--name` accepts any named object, including sprites, variants, palettes,
compositions and animations. Dependencies appear before their dependents, and
shared objects appear once. Sprite-map keys and keyframe keys are traversed in
sorted order; layers and animation frames retain their declared order.

Original object text and comments directly above it are retained. A blank line
detaches preceding comments. Palette `@include:path#name` references resolve
relative to their source file; the selected palette is embedded and the referring
sprite is serialized with a local palette reference. Included palette comments
are retained. Name collisions receive a generated local palette name. Built-in
palettes remain built-in references.

`--json` prints an array of `{ "name": "...", "kind": "..." }` objects in the same
order, without source text or other fields. Errors name missing dependencies;
cycles, ambiguous root names and malformed input also fail with exit code 1.
No partial document is printed on failure.

Python callers use `Registry.load_file(path)` (or `load(text)`) followed by
`Registry.closure(name)`, which returns PXL text and raises `ValueError` on failure.
The WASM API exports `closure(text, name)` and `Project.closure(name)`. Use
`Project.load` with supplied source files to resolve includes in a browser.
