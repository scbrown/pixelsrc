"""Exercise the exported native animation calls through Python."""
import io
import pytest
import pixelsrc

SOURCE = '''{type:"palette",name:"p",colors:{x:"#ff000080"}}
{type:"sprite",name:"a",size:[1,1],palette:"p",regions:{x:{rect:[0,0,1,1]}}}
{type:"animation",name:"timing",frames:["a","a"],frame_durations:[15,45],loop:false}
'''

@pytest.mark.parametrize("render", [pixelsrc.render_to_apng, pixelsrc.render_to_webp])
def test_animation_bytes(render):
    image = pytest.importorskip("PIL.Image").open(io.BytesIO(render(SOURCE, "timing")))
    assert image.n_frames == 2
    assert image.info["loop"] == 1
    for index, ms in enumerate([15, 45]):
        image.seek(index)
        assert image.convert("RGBA").getpixel((0, 0)) == (255, 0, 0, 128)
        assert image.info["duration"] == ms

@pytest.mark.parametrize("render", [pixelsrc.render_to_apng, pixelsrc.render_to_webp])
def test_unknown_animation(render):
    with pytest.raises(ValueError):
        render(SOURCE, "unknown")
