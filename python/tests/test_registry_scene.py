"""Registry scenes and animations agree with the command-line renderer."""
import io
import os
import shutil
import subprocess

import pixelsrc
import pytest
from PIL import Image

SOURCE = '''{type:"palette",name:"p",colors:{x:"#ff0000",y:"#00ff00"}}
{type:"palette",name:"blue",colors:{x:"#0000ff",y:"#ffffff"}}
{type:"sprite",name:"a",size:[2,1],palette:"p",regions:{x:{points:[[0,0]]},y:{points:[[1,0]]}}}
{type:"variant",name:"v",base:"a",palette:{x:"#0000ff"}}
{type:"composition",name:"inner",size:[4,2],layers:[{sprite:"a",x:1,y:1}]}
{type:"composition",name:"outer",size:[6,4],layers:[{sprite:"inner",x:1,y:1}]}
{type:"composition",name:"other",size:[4,2],layers:[{sprite:"v",x:1,y:1}]}
{type:"animation",name:"walk",frames:["inner","other"],duration:100,frame_durations:[null,200],loop:true}
'''


def registry(source=SOURCE):
    reg = pixelsrc.Registry()
    reg.load(source)
    return reg


@pytest.fixture
def cli():
    command = os.environ.get("PIXELSRC_CLI") or shutil.which("pxl")
    if command is None:
        pytest.skip("Set PIXELSRC_CLI to a built pxl binary for CLI parity tests")
    return command


@pytest.mark.parametrize("scale", [1, 4])
def test_composition_matches_cli(cli, tmp_path, scale):
    source = tmp_path / "scene.pxl"
    source.write_text(SOURCE)
    output = tmp_path / "scene.png"
    subprocess.run([cli, "render", str(source), "--composition", "outer", "--scale", str(scale), "-o", str(output)], check=True)
    actual = registry().render("outer", scale=scale)
    expected = Image.open(output).convert("RGBA")
    assert (actual.width, actual.height) == expected.size == (6 * scale, 4 * scale)
    assert bytes(actual.pixels) == expected.tobytes()
    assert expected.getpixel((2 * scale, 2 * scale)) == (255, 0, 0, 255)


@pytest.mark.parametrize("scale", [1, 4])
@pytest.mark.parametrize("loops", [True, False])
def test_frames_and_gif_match_cli(cli, tmp_path, scale, loops):
    source_text = SOURCE.replace('loop:true', f'loop:{str(loops).lower()}')
    reg = registry(source_text)
    frames = reg.render_frames("walk", scale=scale)
    assert [ms for _, ms in frames] == [100, 200]
    assert all((f.width, f.height) == (4 * scale, 2 * scale) for f, _ in frames)
    assert bytes(frames[0][0].pixels) == bytes(reg.render("inner", scale=scale).pixels)
    source = tmp_path / "animation.pxl"
    source.write_text(source_text)
    output = tmp_path / "animation.gif"
    subprocess.run([cli, "render", str(source), "--gif", "--animation", "walk", "--scale", str(scale), "-o", str(output)], check=True)
    actual = Image.open(io.BytesIO(reg.render_gif("walk", scale=scale)))
    expected = Image.open(output)
    assert actual.n_frames == expected.n_frames == 2
    assert actual.info.get("loop") == expected.info.get("loop") == (0 if loops else None)
    assert reg.render_gif("walk", scale=scale) == output.read_bytes()
    for index, ms in enumerate([100, 200]):
        actual.seek(index)
        expected.seek(index)
        assert actual.info["duration"] == expected.info["duration"] == ms
        assert actual.convert("RGBA").tobytes() == expected.convert("RGBA").tobytes()


def test_loading_names_and_variant(tmp_path):
    reg = pixelsrc.Registry()
    files = [tmp_path / "palettes.pxl", tmp_path / "objects.pxl"]
    lines = SOURCE.splitlines(keepends=True)
    files[0].write_text(''.join(lines[:2]))
    files[1].write_text(''.join(lines[2:]))
    reg.load_files([str(p) for p in files])
    assert reg.compositions() == ["inner", "other", "outer"]
    assert reg.animations() == ["walk"]
    assert bytes(reg.render("v").pixels)[:4] == bytes([0, 0, 255, 255])
    assert bytes(reg.render("outer", palette={"p": "blue"}).pixels) != bytes(reg.render("outer").pixels)
    reg.load(SOURCE)
    assert reg.compositions() == ["inner", "other", "outer"]


@pytest.mark.parametrize("method, message", [("render", "sprite.*variant.*composition"), ("render_frames", "animation"), ("render_gif", "animation")])
def test_unknown_names(method, message):
    with pytest.raises(ValueError, match=message):
        getattr(registry(), method)("missing")


@pytest.mark.parametrize("scale", [1, 4])
def test_stateless_scale(minimal_sprite, scale):
    rgba = pixelsrc.render_to_rgba(minimal_sprite, scale=scale)
    png = Image.open(io.BytesIO(pixelsrc.render_to_png(minimal_sprite, scale=scale)))
    assert png.size == (rgba.width, rgba.height) == (scale, scale)
    assert png.tobytes() == bytes(rgba.pixels) == bytes([255, 0, 0, 255]) * scale * scale
    if scale == 1:
        assert pixelsrc.render_to_png(minimal_sprite) == pixelsrc.render_to_png(minimal_sprite, scale=1)


@pytest.mark.parametrize("method", ["render", "render_frames", "render_gif"])
def test_invalid_scale(method):
    with pytest.raises(ValueError, match="scale"):
        getattr(registry(), method)("walk", scale=0)


def test_gif_timing_constraints():
    reg = registry(SOURCE.replace('200]', '15]'))
    assert [ms for _, ms in reg.render_frames("walk")] == [100, 15]
    with pytest.raises(ValueError, match="10 ms"):
        reg.render_gif("walk")


def test_frame_timing_matches_apng():
    source = SOURCE.replace('200]', '15]')
    reg = registry(source)
    image = Image.open(io.BytesIO(pixelsrc.render_to_apng(source, "walk")))
    for index, (frame, duration) in enumerate(reg.render_frames("walk")):
        image.seek(index)
        assert image.info["duration"] == duration
        assert image.convert("RGBA").tobytes() == bytes(frame.pixels)


@pytest.mark.parametrize("render", [pixelsrc.render_to_png, pixelsrc.render_to_rgba])
def test_stateless_invalid_scale(render, minimal_sprite):
    with pytest.raises(ValueError, match="scale"):
        render(minimal_sprite, scale=0)


def test_missing_frame():
    reg = registry(SOURCE.replace('frames:["inner","other"]', 'frames:["missing"]')
                   .replace('frame_durations:[null,200],', ''))
    with pytest.raises(ValueError, match="Cannot render animation frame 'missing'"):
        reg.render_frames("walk")
