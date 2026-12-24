"""End-to-end builder documents and object-named diagnostics."""

import pytest
import pixelsrc as px


def banner():
    doc = px.Document()
    doc.comment('Banner generated with the Python builder.\nhttps://example.com/banner')
    pal = doc.palette('theme', _='transparent', gold='#ffc914', coral='#ff5a1f')
    band = doc.sprite('band', size=(32, 8), palette=pal)
    band.rect('gold', 0, 0, 32, 8)
    scene = doc.composition('banner', size=(640, 56))
    for i in range(20):
        scene.place(band, x=i * 32, y=0)
    anim = doc.animation('pulse')
    for t in range(8):
        frame = band.derive(f'frame_{t}', palette={'gold': f'#{t * 32:02x}c914'})
        anim.frame(frame, ms=80 + t)
    return doc


def test_banner_roundtrip_and_render(tmp_path):
    doc = banner().check()
    output = doc.to_pxl()
    assert px.format_pxl(output) == output
    assert px.validate(output) == []
    objects = px.parse(output)
    scene = next(obj for obj in objects if obj.get('name') == 'banner')
    assert len(scene['layers']) == 20
    assert scene['layers'][-1]['sprite'] == 'band'
    assert scene['layers'][-1]['x'] == 608
    assert scene['layers'][-1].get('y', 0) == 0
    anim = next(obj for obj in objects if obj.get('name') == 'pulse')
    assert anim['frame_durations'] == list(range(80, 88))
    image = doc.render('banner')
    assert (image.width, image.height) == (640, 56)
    assert image.pixels[:4] == bytes([255, 201, 20, 255])
    assert image.pixels[-4:] == bytes([0, 0, 0, 0])
    path = tmp_path / 'banner.pxl'
    doc.save(path)
    assert path.read_text() == output
    assert '// Banner' in output
    assert px.format_pxl(output) == px.format_pxl(px.format_pxl(output))


def test_grid_merges_runs_vertically_and_preserves_pixels():
    doc = px.Document()
    pal = doc.palette('mono', a='#fff', b='#000')
    sprite = px.Sprite.from_grid(['aaab', 'aaab', 'abba'], document=doc,
                                name='bitmap', palette=pal)
    assert sprite.regions['a']['union'][0]['union'][0] == {'rect': [0, 0, 3, 2]}
    assert sprite.regions['b']['union'][0] == {'rect': [3, 0, 1, 2]}
    doc.check()
    pixels = doc.render('bitmap').pixels
    assert pixels[:12] == bytes([255, 255, 255, 255]) * 3
    assert pixels[12:16] == bytes([0, 0, 0, 255])
    assert 'grid' not in doc.to_pxl()


def test_reuse_does_not_duplicate_geometry():
    doc = px.Document()
    warm = doc.palette('warm', a='#f00')
    cool = doc.palette('cool', a='#00f')
    base = doc.sprite('base', size=(2, 2), palette=warm).rect('a', 0, 0, 2, 2)
    blue = base.recolor(cool)
    green = base.derive('green', palette={'a': '#0f0'})
    doc.check()
    objects = {o['name']: o for o in px.parse(doc.to_pxl())}
    assert objects[blue.name]['source'] == 'base'
    assert objects['green']['type'] == 'variant'
    assert objects['green']['base'] == 'base'
    assert 'regions' not in objects[blue.name]
    assert 'regions' not in objects['green']
    assert doc.render(blue.name).pixels[:4] == bytes([0, 0, 255, 255])
    assert doc.render(green.name).pixels[:4] == bytes([0, 255, 0, 255])


@pytest.mark.parametrize('shape', [
    {'rect': [3, 0, 2, 1]}, {'circle': [3, 3, 2]},
    {'points': [[4, 0]]}, {'line': [[0, 0], [5, 0]]},
    {'union': [{'rect': [0, 0, 1, 1]}, {'rect': [4, 0, 1, 1]}]},
])
def test_outside_region_names_object(shape):
    doc = px.Document()
    doc.sprite('outside', size=(4, 4), palette={'a': '#fff'}).region('a', **shape)
    with pytest.raises(ValueError, match='outside.*outside.*canvas'):
        doc.check()


def test_missing_token_names_object():
    doc = px.Document()
    doc.sprite('missing', size=(2, 2), palette={'a': '#fff'}).rect('b', 0, 0, 1, 1)
    with pytest.raises(ValueError, match='missing.*Undefined token'):
        doc.check()


def test_overlap_names_composition_and_touching_is_allowed():
    doc = px.Document()
    dot = doc.sprite('dot', size=(2, 2), palette={'a': '#fff'}).rect('a', 0, 0, 2, 2)
    scene = doc.composition('scene', size=(8, 8)).place(dot, 0, 0).place(dot, 2, 0)
    doc.check()
    scene.place(dot, 1, 1)
    with pytest.raises(ValueError, match='scene.*overlapping'):
        doc.check()


def test_native_validation_is_run_and_names_palette():
    doc = px.Document()
    doc.palette('broken', a='invalid-color')
    with pytest.raises(ValueError, match='broken.*color'):
        doc.check()


def test_reference_and_duplicate_guards():
    doc = px.Document()
    pal = doc.palette('p', a='#fff')
    with pytest.raises(ValueError, match='p'):
        doc.palette('p', a='#000')
    with pytest.raises(ValueError, match='foreign'):
        px.Document().sprite('foreign', size=(1, 1), palette=pal)
    with pytest.raises(ValueError, match='ragged'):
        px.Sprite.from_grid(['aa', 'a'], document=doc, name='ragged', palette=pal)


def test_recolored_sprite_checks_inherited_tokens():
    doc = px.Document()
    base = doc.sprite('base', size=(2, 2), palette={'a': '#f00'}).rect('a', 0, 0, 2, 2)
    base.recolor({'b': '#fff'}, name='missing_inherited')
    with pytest.raises(ValueError, match='missing_inherited.*Undefined token'):
        doc.check()


def test_variant_transform_and_tokens_survive_formatting():
    doc = px.Document()
    base = doc.sprite('base', size=(2, 1), palette={'a': '#f00'}).points('a', [[0, 0]])
    base.derive('flipped', palette={'b': '#00f'}, tokens={'a': 'b'},
                transform=['flip-h'])
    doc.check()
    source = doc.to_pxl()
    variant = next(o for o in px.parse(source) if o.get('name') == 'flipped')
    assert variant['transform'] == ['flip-h']
    assert variant['tokens'] == {'a': 'b'}
    assert px.format_pxl(source) == source
    assert bytes([0, 0, 255, 255]) in doc.render('flipped').pixels


def test_shapes_and_multicharacter_grid():
    doc = px.Document()
    pal = doc.palette('p', ink='#fff')
    sprite = doc.sprite('shapes', size=(16, 16), palette=pal)
    sprite.ellipse('ink', 8, 8, 3, 2).stroke('ink', 1, 1, 3, 3)
    sprite.line('ink', [[1, 10], [3, 10]]).polygon('ink', [[6, 1], [8, 1], [7, 3]])
    sprite.path('ink', 'M 1 13 L 3 13 L 2 15 Z')
    px.Sprite.from_grid([['ink', 'ink'], ['ink', 'ink']], document=doc,
                        name='solid', palette=pal)
    doc.check()
    assert doc.render('solid').pixels == bytes([255, 255, 255, 255]) * 4


def test_region_name_is_free_with_a_token():
    doc = px.Document()
    face = doc.sprite('face', size=(4, 1), palette={'eye': '#00f', 'skin': '#f00'})
    face.rect('skin', 0, 0, 4, 1)
    face.rect('left_eye', 0, 0, 1, 1, token='eye').points('left_eye', [[3, 0]])
    assert face.regions['left_eye'] == {
        'token': 'eye', 'union': [{'rect': [0, 0, 1, 1]}, {'points': [[3, 0]]}]}
    pixels = doc.check().render('face').pixels
    blue, red = bytes([0, 0, 255, 255]), bytes([255, 0, 0, 255])
    assert pixels == blue + red * 2 + blue
