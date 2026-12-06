# scaffold

Generate skeleton sprites, tiled compositions and palettes. Run a subcommand with `--help` for its options.

## Usage

Help output from `pxl scaffold --help`:

```text
Generate valid skeleton .pxl structures (sprites, compositions, palettes)

Usage: pxl scaffold <COMMAND>

Commands:
  sprite       Generate an empty sprite with palette and regions
  composition  Generate a tiled composition with placeholder tile sprites
  palette      Generate a palette from preset or color list
  help         Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## Example

```bash
pxl scaffold sprite --name hero --size 16x16
```

## sprite

```text
Generate an empty sprite with palette and regions

Examples: pxl scaffold sprite --name hero --size 16x16 pxl scaffold sprite --name hero --size 16x16 --palette medieval pxl scaffold sprite --name hero --size 16x16 --tokens "skin,hair,eye"

Usage: pxl scaffold sprite [OPTIONS] --name <NAME>

Options:
      --name <NAME>
          Sprite name

      --size <SIZE>
          Sprite size as WxH (e.g., "16x16", "32x64")
          
          [default: 16x16]

      --palette <PALETTE>
          Built-in palette name to use

      --tokens <TOKENS>
          Comma-separated token names for auto-generated palette

  -o, --output <OUTPUT>
          Output file (default: stdout)

      --format <FORMAT>
          Output format

          Possible values:
          - pxl:   Pixelsrc .pxl format (default)
          - jsonl: JSON Lines format
          
          [default: pxl]

  -h, --help
          Print help (see a summary with '-h')
```

## composition

```text
Generate a tiled composition with placeholder tile sprites

Examples: pxl scaffold composition --name level --size 128x128 --cell-size 32x32 pxl scaffold composition --name level --size 128x128 --cell-size 32x32 --palette nature

Usage: pxl scaffold composition [OPTIONS] --name <NAME> --size <SIZE> --cell-size <CELL_SIZE>

Options:
      --name <NAME>
          Composition name

      --size <SIZE>
          Total size as WxH (e.g., "128x128")

      --cell-size <CELL_SIZE>
          Tile cell size as WxH (e.g., "32x32")

      --palette <PALETTE>
          Built-in palette name to use

  -o, --output <OUTPUT>
          Output file (default: stdout)

      --format <FORMAT>
          Output format

          Possible values:
          - pxl:   Pixelsrc .pxl format (default)
          - jsonl: JSON Lines format
          
          [default: pxl]

  -h, --help
          Print help (see a summary with '-h')
```

## palette

```text
Generate a palette from preset or color list

Examples: pxl scaffold palette --name warm --preset forest pxl scaffold palette --name custom --colors "#FF0000,#00FF00,#0000FF"

Usage: pxl scaffold palette [OPTIONS] --name <NAME>

Options:
      --name <NAME>
          Palette name

      --preset <PRESET>
          Built-in preset name (forest, medieval, synthwave, ocean)

      --colors <COLORS>
          Comma-separated hex colors (e.g., "#FF0000,#00FF00")

      --token-prefix <TOKEN_PREFIX>
          Prefix for auto-generated token names (default: "c")
          
          [default: c]

  -o, --output <OUTPUT>
          Output file (default: stdout)

      --format <FORMAT>
          Output format

          Possible values:
          - pxl:   Pixelsrc .pxl format (default)
          - jsonl: JSON Lines format
          
          [default: pxl]

  -h, --help
          Print help (see a summary with '-h')
```
