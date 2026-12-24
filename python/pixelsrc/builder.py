"""Build canonical PXL documents using the native formatter and validator."""

import copy
import json
import re
from pathlib import Path

from pixelsrc import _native


def _size(name, size):
    value = tuple(size)
    if len(value) != 2 or any(type(n) is not int or n <= 0 for n in value):
        raise ValueError(f"{name}: size must contain two positive integers")
    return value


class Palette:
    """A named palette belonging to a document."""

    def __init__(self, document, name, colors):
        self.document = document
        self.name = name
        self.colors = dict(colors)

    def _object(self):
        return dict(type="palette", name=self.name, colors=self.colors)


class Sprite:
    """A sprite with fluent region methods and geometry-preserving reuse."""

    def __init__(self, document, name, size, palette, **fields):
        self.document = document
        self.name = name
        self.size = _size(name, size)
        self.palette = palette
        self.regions = {}
        self.fields = fields

    def region(self, name, /, **shape):
        """Add any existing PXL region shape, compound operation or modifier.

        The name is also the palette token of the region, unless ``token`` gives one.
        Repeated names are combined with ``union``. Use hyphenated PXL modifier
        names through a dictionary, for example ``**{'auto-outline': 'body'}``.
        Geometry and palette checks run in :meth:`Document.check`.
        """
        if "source" in self.fields or self.fields.get("type") == "variant":
            raise ValueError(f"{self.name}: derived sprites cannot add regions")
        name = name.strip("{}")
        shape = copy.deepcopy(shape)
        if name in self.regions:
            old = self.regions[name]
            tokens = [part.pop("token") for part in (old, shape) if "token" in part]
            shape = {"union": [old, shape]}
            if tokens:
                shape["token"] = tokens[-1]
        self.regions[name] = shape
        return self

    def rect(self, name, /, x, y, width, height, **modifiers):
        """Add a filled rectangle in pixel coordinates."""
        return self.region(name, rect=[x, y, width, height], **modifiers)

    def points(self, name, /, coordinates, **modifiers):
        """Add individual pixels."""
        return self.region(name, points=coordinates, **modifiers)

    def line(self, name, /, coordinates, **modifiers):
        """Add a connected line through pixel coordinates."""
        return self.region(name, line=coordinates, **modifiers)

    def polygon(self, name, /, coordinates, **modifiers):
        """Add a filled polygon."""
        return self.region(name, polygon=coordinates, **modifiers)

    def circle(self, name, /, cx, cy, radius, **modifiers):
        """Add a filled circle."""
        return self.region(name, circle=[cx, cy, radius], **modifiers)

    def ellipse(self, name, /, cx, cy, rx, ry, **modifiers):
        """Add a filled ellipse."""
        return self.region(name, ellipse=[cx, cy, rx, ry], **modifiers)

    def stroke(self, name, /, x, y, width, height, **modifiers):
        """Add a rectangular outline."""
        return self.region(name, stroke=[x, y, width, height], **modifiers)

    def path(self, name, /, data, **modifiers):
        """Add an SVG path."""
        return self.region(name, path=data, **modifiers)

    @classmethod
    def from_grid(cls, rows, *, document, name, palette):
        """Register a sprite from equal-width token rows.

        Rows may be sequences of token names or strings of single-character
        tokens. Braced PXL token strings are also accepted. Equal horizontal
        runs on adjacent rows merge into rectangles; no grid is emitted.
        """
        rows = [re.findall(r"\{([^{}]+)\}", row) if isinstance(row, str) and "{" in row
                else list(row) for row in rows]
        if not rows or not rows[0] or any(len(row) != len(rows[0]) for row in rows):
            raise ValueError(f"{name}: grid must be nonempty and rectangular")
        sprite = document.sprite(name, size=(len(rows[0]), len(rows)), palette=palette)
        rectangles = []
        active = {}
        for y, row in enumerate(rows):
            next_active = {}
            x = 0
            while x < len(row):
                token = row[x].strip("{}")
                end = x + 1
                while end < len(row) and row[end].strip("{}") == token:
                    end += 1
                key = (token, x, end - x)
                if key in active:
                    rectangle = active[key]
                    rectangle[3] += 1
                else:
                    rectangle = [x, y, end - x, 1]
                    rectangles.append((token, rectangle))
                next_active[key] = rectangle
                x = end
            active = next_active
        for token, rectangle in rectangles:
            sprite.rect(token, *rectangle)
        return sprite

    def recolor(self, palette, *, name=None):
        """Register a source sprite with a different palette, without geometry."""
        return self.document.sprite(
            name or f"{self.name}_{getattr(palette, 'name', 'recolor')}",
            size=self.size, palette=palette, source=self.name,
        )

    def derive(self, name=None, *, palette=None, tokens=None, transform=None):
        """Register a variant with palette overrides, token remapping or transforms."""
        fields = dict(type="variant", base=self.name, tokens=dict(tokens or {}))
        if transform is not None:
            fields["transform"] = copy.deepcopy(transform)
        derived = Sprite(self.document, name or f"{self.name}_variant", self.size,
                         dict(palette or {}), **fields)
        return self.document._add(derived)

    def _effective(self, seen=None):
        seen = set() if seen is None else seen
        if self.name in seen:
            raise ValueError(f"{self.name}: cyclic source reference")
        seen.add(self.name)
        base_name = self.fields.get("source", self.fields.get("base"))
        inherited_colors = {}
        tokens = {shape.get("token", name) for name, shape in self.regions.items()}
        if base_name:
            base = self.document._objects.get(base_name)
            if not isinstance(base, Sprite):
                raise ValueError(f"{self.name}: missing source sprite {base_name}")
            inherited_colors, tokens = base._effective(seen)
        palette = self.palette
        if isinstance(palette, str):
            palette = self.document._objects.get(palette)
            if not isinstance(palette, Palette):
                raise ValueError(f"{self.name}: missing palette {self.palette}")
        colors = palette.colors if isinstance(palette, Palette) else dict(palette)
        if self.fields.get("type") == "variant":
            colors = dict(inherited_colors, **colors)
        remap = self.fields.get("tokens", {})
        tokens = {remap.get(token, token) for token in tokens}
        return colors, tokens

    def _check(self):
        colors, tokens = self._effective()
        missing = tokens - colors.keys() - {"_"}
        if missing:
            raise ValueError(f"{self.name}: Undefined token(s) {', '.join(sorted(missing))}")

    def _object(self):
        palette = self.palette.name if isinstance(self.palette, Palette) else self.palette
        result = dict(type="sprite", name=self.name, size=self.size, palette=palette)
        result.update(self.fields)
        if result["type"] == "variant":
            result.pop("size")
        elif "source" not in result:
            result["regions"] = self.regions
        return result


class Composition:
    """A canvas of positioned sprites or nested compositions."""

    def __init__(self, document, name, size):
        self.document = document
        self.name = name
        self.size = _size(name, size)
        self.layers = []

    def place(self, sprite, x, y):
        """Place an object; overlapping canvas rectangles are errors at check()."""
        if type(x) is not int or type(y) is not int:
            raise ValueError(f"{self.name}: placement coordinates must be integers")
        self.document._reference(sprite, self.name)
        self.layers.append(dict(sprite=sprite.name, x=x, y=y))
        return self

    def _object(self):
        return dict(type="composition", name=self.name, size=self.size, layers=self.layers)

    def _check(self):
        rectangles = []
        for layer in self.layers:
            sprite = self.document._objects[layer["sprite"]]
            x, y = layer["x"], layer["y"]
            w, h = sprite.size
            if x < 0 or y < 0 or x + w > self.size[0] or y + h > self.size[1]:
                raise ValueError(f"{self.name}: placement {sprite.name} is outside its canvas")
            for left, top, right, bottom in rectangles:
                if x < right and left < x + w and y < bottom and top < y + h:
                    raise ValueError(f"{self.name}: overlapping placement of {sprite.name}")
            rectangles.append((x, y, x + w, y + h))


class Animation:
    """An ordered animation with per-frame millisecond durations."""

    def __init__(self, document, name, loop=True):
        self.document = document
        self.name = name
        self.loop = loop
        self.frames = []
        self.durations = []

    def frame(self, sprite, *, ms=100):
        """Append a sprite frame and its positive duration."""
        self.document._reference(sprite, self.name)
        if not isinstance(sprite, Sprite) or type(ms) is not int or ms <= 0:
            raise ValueError(f"{self.name}: frame requires a sprite and positive integer ms")
        self.frames.append(sprite.name)
        self.durations.append(ms)
        return self

    def _object(self):
        return dict(type="animation", name=self.name, frames=self.frames,
                    frame_durations=self.durations, loop=self.loop)


class Document:
    """An ordered collection of PXL objects, ready to save, check or render."""

    def __init__(self):
        self._objects = {}
        self._entries = []

    def _add(self, obj):
        if not isinstance(obj.name, str) or not obj.name or obj.name in self._objects:
            raise ValueError(f"{obj.name}: object name must be nonempty and unique")
        self._objects[obj.name] = obj
        self._entries.append(obj)
        return obj

    def _reference(self, obj, owner):
        if getattr(obj, "document", None) is not self or self._objects.get(obj.name) is not obj:
            raise ValueError(f"{owner}: referenced object must belong to this document")

    def palette(self, name, colors=None, **tokens):
        """Register colors from a mapping and/or token keyword arguments."""
        return self._add(Palette(self, name, dict(colors or {}, **tokens)))

    def sprite(self, name, *, size, palette, **fields):
        """Register a sprite; add geometry with rect() or region()."""
        if isinstance(palette, Palette):
            self._reference(palette, name)
        return self._add(Sprite(self, name, size, palette, **fields))

    def composition(self, name, *, size):
        """Register a positioned composition."""
        return self._add(Composition(self, name, size))

    def animation(self, name, *, loop=True):
        """Register a frame animation."""
        return self._add(Animation(self, name, loop))

    def comment(self, text):
        """Append a comment, safely splitting multiline text into line comments."""
        self._entries.append("\n".join("// " + line for line in str(text).splitlines()))
        return self

    def to_pxl(self):
        """Emit canonical PXL using the existing native formatter."""
        source = "\n".join(entry if isinstance(entry, str) else json.dumps(entry._object())
                           for entry in self._entries)
        return _native.format_pxl(source)

    def check(self):
        """Raise ValueError with object names for builder or native diagnostics.

        Native warnings are errors here, including missing tokens and clipped
        regions. The complete document is validated in definition order.
        """
        source = []
        names = []
        for obj in self._objects.values():
            if isinstance(obj, (Sprite, Composition)):
                obj._check()
            source.append(json.dumps(obj._object()))
            names.append(obj.name)
        issues = _native.validate("\n".join(source))
        if issues:
            messages = []
            for issue in issues:
                match = re.match(r"line (\d+):", issue)
                index = int(match[1]) - 1 if match else -1
                name = names[index] if 0 <= index < len(names) else "document"
                messages.append(f"{name}: {issue}")
            raise ValueError("\n".join(messages))
        return self

    def save(self, path):
        """Write UTF-8 canonical PXL to a path."""
        Path(path).write_text(self.to_pxl(), encoding="utf-8")

    def render(self, name):
        """Render a named sprite, variant or composition with the native bindings."""
        return _native.render(self.to_pxl(), name)
