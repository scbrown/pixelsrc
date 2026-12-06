# mask

Query sprite tokens, bounds and coordinates without modifying the file. Use `--json` for structured output.

## Usage

Help output from `pxl mask --help`:

```text
Query sprite state: tokens, bounds, coordinates (read-only)

Usage: pxl mask [OPTIONS] <INPUT>

Arguments:
  <INPUT>  Input .pxl file to query

Options:
  -s, --sprite <SPRITE>   Sprite name to query
      --sample <X,Y>      Sample token at coordinate: x,y
      --neighbors <X,Y>   Get 4-connected neighbors at coordinate: x,y
      --json              Output as JSON
      --query <TOKEN>     Find all coordinates of a token (e.g. --query "{eye}")
      --bounds <TOKEN>    Show bounding box of a token (e.g. --bounds "{skin}")
      --region <X,Y,W,H>  Dump tokens in a rectangle (e.g. --region 4,2,4,4)
      --count             Show token frequency counts
      --list              List all sprites, compositions, and animations in the file
  -h, --help              Print help
```

## Example

```bash
pxl mask sprite.pxl --sprite hero --count --json
```
