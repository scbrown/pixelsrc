#!/usr/bin/env python3
"""Write the Aseprite import fixtures in this directory (standard library only).

The art is made here, pixel by pixel, so no third-party work is committed.
Each fixture comes with the expected flattened frames as PNG files, computed
independently of the importer, for the import tests to compare against.

    python3 tests/fixtures/aseprite/make_fixtures.py
"""
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))

CLEAR = (0, 0, 0, 0)
GREEN = (58, 107, 53, 255)
DARK = (31, 61, 29, 255)
WHITE = (240, 240, 232, 255)
RED = (220, 40, 40, 255)


def string(text):
    data = text.encode("utf-8")
    return struct.pack("<H", len(data)) + data


def chunk(kind, data):
    return struct.pack("<IH", len(data) + 6, kind) + data


def layer(name, flags=1, kind=0, child_level=0, blend=0, opacity=255):
    data = struct.pack("<HHHHHHB3x", flags, kind, child_level, 0, 0, blend, opacity) + string(name)
    if kind == 2:
        data += struct.pack("<I", 0)
    return chunk(0x2004, data)


def cel_image(layer_index, x, y, w, h, pixels, bpp, opacity=255, compressed=True):
    raw = b"".join(pixels_bytes(p, bpp) for p in pixels)
    head = struct.pack("<HhhBHh5x", layer_index, x, y, opacity, 2 if compressed else 0, 0)
    body = struct.pack("<HH", w, h) + (zlib.compress(raw) if compressed else raw)
    return chunk(0x2005, head + body)


def cel_linked(layer_index, frame, x, y, opacity=255):
    """A linked cel. Aseprite writes the cel's own position and opacity; they
    normally equal the target's, and the decoder honors them when they differ."""
    return chunk(0x2005, struct.pack("<HhhBHh5xH", layer_index, x, y, opacity, 1, 0, frame))


def cel_tilemap(layer_index):
    head = struct.pack("<HhhBHh5x", layer_index, 0, 0, 255, 3, 0)
    body = struct.pack("<HHHIIII10x", 1, 1, 32, 0x1FFFFFFF, 0, 0, 0) + zlib.compress(b"\0\0\0\0")
    return chunk(0x2005, head + body)


def palette(colors):
    data = struct.pack("<III8x", len(colors), 0, len(colors) - 1)
    for r, g, b, a in colors:
        data += struct.pack("<HBBBB", 0, r, g, b, a)
    return chunk(0x2019, data)


def tags(entries):
    data = struct.pack("<H8x", len(entries))
    for name, start, end, direction in entries:
        data += struct.pack("<HHBH6x3Bx", start, end, direction, 0, 0, 0, 0) + string(name)
    return chunk(0x2018, data)


def pixels_bytes(p, bpp):
    if bpp in (32, 16):
        return bytes(p)
    if bpp == 8:
        return bytes([p])
    raise ValueError(bpp)


def frame(duration, chunks):
    body = b"".join(chunks)
    return struct.pack("<IHHH2xI", len(body) + 16, 0xF1FA, len(chunks), duration, len(chunks)) + body


def aseprite(width, height, depth, frames, transparent_index=0, colors=0):
    body = b"".join(frames)
    header = struct.pack(
        "<IHHHHHIHIIB3xHBBhhHH84x",
        len(body) + 128, 0xA5E0, len(frames), width, height, depth,
        1, 100, 0, 0, transparent_index, colors, 1, 1, 0, 0, 16, 16,
    )
    assert len(header) == 128
    return header + body


def png(path, rows):
    height, width = len(rows), len(rows[0])
    raw = b"".join(b"\0" + b"".join(bytes(p) for p in row) for row in rows)

    def block(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    data = b"\x89PNG\r\n\x1a\n" + block(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    data += block(b"IDAT", zlib.compress(raw)) + block(b"IEND", b"")
    with open(path, "wb") as out:
        out.write(data)


def write(name, data):
    with open(os.path.join(HERE, name), "wb") as out:
        out.write(data)


def newt():
    """8x6 RGBA, 2 frames, 100 ms and 200 ms.

    Layers: body (both frames, frame 2 linked to frame 1), eye (moves),
    hidden (red, invisible: must not appear) and a tag "blink" over both frames.
    """
    w, h = 8, 6
    body = [[CLEAR] * w for _ in range(h)]
    for y in range(2, 5):
        for x in range(1, 7):
            body[y][x] = GREEN
    for x in range(1, 7):
        body[4][x] = DARK
    body_pixels = [p for row in body[2:5] for p in row[1:7]]
    eye = [WHITE]
    hidden = [RED] * 4

    f0 = frame(100, [
        layer("body"), layer("eye"), layer("hidden", flags=0),
        tags([("blink", 0, 1, 0)]),
        cel_image(0, 1, 2, 6, 3, body_pixels, 32),
        cel_image(1, 5, 2, 1, 1, eye, 32, compressed=False),
        cel_image(2, 0, 0, 2, 2, hidden, 32),
    ])
    f1 = frame(200, [
        cel_linked(0, 0, 1, 2),
        cel_image(1, 5, 3, 1, 1, eye, 32),
    ])
    write("newt.aseprite", aseprite(w, h, 32, [f0, f1]))

    for i, (ex, ey) in enumerate([(5, 2), (5, 3)]):
        rows = [row[:] for row in body]
        rows[ey][ex] = WHITE
        png(os.path.join(HERE, "newt_%d.png" % i), rows)


def indexed():
    """4x4 indexed, 1 frame: index 0 is transparent, half-opaque cel opacity is not used."""
    colors = [(0, 0, 0, 0), (58, 107, 53, 255), (240, 240, 232, 255)]
    idx = [0, 1, 1, 0,
           1, 2, 2, 1,
           1, 2, 2, 1,
           0, 1, 1, 0]
    f0 = frame(100, [palette(colors), layer("art"), cel_image(0, 0, 0, 4, 4, idx, 8)])
    write("leaf_indexed.aseprite", aseprite(4, 4, 8, [f0], transparent_index=0, colors=3))
    rows = [[colors[idx[y * 4 + x]] for x in range(4)] for y in range(4)]
    png(os.path.join(HERE, "leaf_indexed_0.png"), rows)


def palette_change():
    """2x2 indexed, 2 frames: index 1 is red on frame 0 and blue from frame 1.

    Frame 1's art is a linked cel moved one pixel right, so it also checks that
    a linked cel keeps its own position while sharing the target's pixels.
    """
    blue = (40, 60, 220, 255)
    idx = [1, 0,
           1, 0]
    f0 = frame(100, [
        palette([(0, 0, 0, 0), RED]), layer("art"),
        cel_image(0, 0, 0, 2, 2, idx, 8),
    ])
    f1 = frame(100, [
        chunk(0x2019, struct.pack("<III8x", 2, 1, 1) + struct.pack("<HBBBB", 0, *blue)),
        cel_linked(0, 0, 1, 0),
    ])
    write("palette_change.aseprite", aseprite(2, 2, 8, [f0, f1], transparent_index=0, colors=2))
    png(os.path.join(HERE, "palette_change_0.png"), [[RED, CLEAR], [RED, CLEAR]])
    png(os.path.join(HERE, "palette_change_1.png"), [[CLEAR, blue], [CLEAR, blue]])


def mul_un8(a, b):
    t = a * b + 0x80
    return ((t >> 8) + t) >> 8


def blend_normal(backdrop, src):
    """Aseprite rgba_blender_normal at full opacity, in integers."""
    if backdrop[3] == 0:
        return src
    if src[3] == 0:
        return backdrop
    sa, ba = src[3], backdrop[3]
    ra = sa + ba - mul_un8(ba, sa)
    # C integer division truncates toward zero.
    ch = [int(backdrop[i] + (src[i] - backdrop[i]) * sa / ra) for i in range(3)]
    return (ch[0], ch[1], ch[2], ra)


def translucent():
    """3x1 RGBA, 2 layers: a half-transparent red cel over x 0..1 and a
    blue cel at cel opacity 128 over x 1..2, overlapping at x 1."""
    red = (255, 0, 0, 128)
    blue = (0, 0, 255, 255)
    f0 = frame(100, [
        layer("under"), layer("over"),
        cel_image(0, 0, 0, 2, 1, [red, red], 32),
        cel_image(1, 1, 0, 2, 1, [blue, blue], 32, opacity=128),
    ])
    write("translucent.aseprite", aseprite(3, 1, 32, [f0]))
    faded = (0, 0, 255, mul_un8(255, mul_un8(128, 255)))
    row = [red, blend_normal(red, faded), blend_normal(CLEAR, faded)]
    png(os.path.join(HERE, "translucent_0.png"), [row])


def link_chain():
    """3x1 RGBA, 3 frames: frame 1 links to frame 0 and frame 2 links to
    frame 1, each moved one pixel right of the previous."""
    px = [GREEN]
    f0 = frame(100, [layer("dot"), cel_image(0, 0, 0, 1, 1, px, 32)])
    f1 = frame(100, [cel_linked(0, 0, 1, 0)])
    f2 = frame(100, [cel_linked(0, 1, 2, 0)])
    write("link_chain.aseprite", aseprite(3, 1, 32, [f0, f1, f2]))
    for i in range(3):
        row = [CLEAR] * 3
        row[i] = GREEN
        png(os.path.join(HERE, "link_chain_%d.png" % i), [row])


def old_palette_chunk(kind, colors):
    """A legacy palette chunk (0x0004 with 8-bit, 0x0011 with 6-bit channels):
    one packet from index 0."""
    data = struct.pack("<HBB", 1, 0, len(colors))
    for rgb in colors:
        data += bytes(rgb)
    return chunk(kind, data)


def legacy_palette():
    """2x1 indexed, palette only in a 6-bit legacy chunk (0x0011)."""
    six = [(0, 0, 0), (63, 32, 0)]
    f0 = frame(100, [old_palette_chunk(0x0011, six), layer("art"), cel_image(0, 0, 0, 2, 1, [0, 1], 8)])
    write("legacy_palette.aseprite", aseprite(2, 1, 8, [f0], transparent_index=0, colors=2))
    scale = lambda v: (v << 2) | (v >> 4)
    orange = tuple(scale(v) for v in six[1]) + (255,)
    png(os.path.join(HERE, "legacy_palette_0.png"), [[CLEAR, orange]])


def grayscale():
    """3x1 grayscale (value, alpha): clear, mid gray, white."""
    px = [(0, 0), (128, 255), (255, 255)]
    f0 = frame(100, [layer("art"), cel_image(0, 0, 0, 3, 1, px, 16)])
    write("grayscale.aseprite", aseprite(3, 1, 16, [f0]))
    png(os.path.join(HERE, "grayscale_0.png"), [[CLEAR, (128, 128, 128, 255), (255, 255, 255, 255)]])


def tilemap():
    """A file with a tilemap layer, which the importer refuses."""
    f0 = frame(100, [layer("tiles", kind=2), cel_tilemap(0)])
    write("tilemap.aseprite", aseprite(4, 4, 32, [f0]))


if __name__ == "__main__":
    newt()
    indexed()
    palette_change()
    translucent()
    link_chain()
    legacy_palette()
    grayscale()
    tilemap()
