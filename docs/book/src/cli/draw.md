# draw

Modify sprites with coordinate-based operations. The input file is overwritten by default; use `--output` to write a separate file or `--dry-run` to preview changes.

## Usage

Help output from `pxl draw --help`:

```text
Modify sprites in a .pxl file using coordinate-based operations

Usage: pxl draw [OPTIONS] <INPUT>

Arguments:
  <INPUT>  Input .pxl file to modify

Options:
  -s, --sprite <SPRITE>                Sprite name to modify
      --set <X,Y={TOKEN}>              Set pixel: x,y="{token}" (e.g. --set 5,10="{eye}")
      --erase <X,Y>                    Erase pixel at coordinates (set to transparent): x,y (e.g. --erase 5,10)
      --rect <X,Y,W,H={TOKEN}>         Fill rectangle: x,y,w,h="{token}" (e.g. --rect 0,0,16,4="{sky}")
      --line <X1,Y1,X2,Y2={TOKEN}>     Draw a line between two points: x1,y1,x2,y2="{token}" (e.g. --line 0,0,15,15="{rope}")
      --flood <X,Y={TOKEN}>            Flood fill from seed point: x,y="{token}" (e.g. --flood 5,5="{water}")
      --circle <CX,CY,R={TOKEN}>       Fill circle: cx,cy,r="{token}" (e.g. --circle 8,8,4="{gem}")
      --ellipse <CX,CY,RX,RY={TOKEN}>  Fill ellipse: cx,cy,rx,ry="{token}" (e.g. --ellipse 8,8,6,4="{gem}")
  -o, --output <OUTPUT>                Output file (default: overwrite input)
      --dry-run                        Show what would change without writing
  -h, --help                           Print help
```

## Example

```bash
pxl draw sprite.pxl --sprite hero --set '5,10={eye}' --dry-run
```
