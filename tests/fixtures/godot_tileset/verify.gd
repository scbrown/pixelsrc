extends SceneTree

func _initialize():
    var tiles = load("res://build/godot/terrain_tileset.tres") as TileSet
    assert(tiles != null)
    assert(tiles.tile_size == Vector2i(32, 32))
    assert(tiles.get_source_count() == 1)
    var source = tiles.get_source(0) as TileSetAtlasSource
    assert(source.texture != null)
    assert(source.texture.get_size() == Vector2(64, 32))
    assert(source.get_tiles_count() == 2)
    var layer = TileMapLayer.new()
    layer.tile_set = tiles
    root.add_child(layer)
    for x in range(2):
        assert(source.has_tile(Vector2i(x, 0)))
        layer.set_cell(Vector2i(x, 0), 0, Vector2i(x, 0))
        assert(layer.get_cell_tile_data(Vector2i(x, 0)) != null)
    layer.free()
    print("TileSet loaded into TileMapLayer")
    quit()
