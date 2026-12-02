"""Palette options are shared by named renderers and registries."""
from pathlib import Path
import pytest
import pixelsrc

SOURCE = (Path(__file__).parents[2] / "tests/fixtures/palette_swap/themes.pxl").read_text()

@pytest.mark.parametrize("name", ["tile", "variant", "scene"])
def test_named_palette_swap(name):
    result = pixelsrc.render(SOURCE, name, palette={"site_dark": "site_light"})
    assert bytes(result.pixels)[:4] == bytes([221, 238, 255, 255])

@pytest.mark.parametrize("replacement, message", [("incomplete", "accent"), ("unknown", "unknown")])
def test_invalid_palette_swap(replacement, message):
    with pytest.raises(ValueError, match=message):
        pixelsrc.render(SOURCE, "scene", palette={"site_dark": replacement})

def test_registry_palette_swap():
    registry = pixelsrc.Registry()
    registry.load(SOURCE)
    assert bytes(registry.render("variant", palette={"site_dark": "site_light"}).pixels)[:4] == bytes([221, 238, 255, 255])
    assert bytes(registry.render("variant").pixels)[:4] == bytes([17, 34, 51, 255])
