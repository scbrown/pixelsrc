# lsp

Start the Language Server Protocol server over stdio for editor integration. This hidden command requires the `lsp` Cargo feature, enabled by default. Builds made with `--no-default-features` must enable `--features lsp` explicitly.

## Usage

Help output from `pxl lsp --help`:

```text
Start the Language Server Protocol server (for editor integration)

Usage: pxl lsp

Options:
  -h, --help  Print help
```

## Example

```bash
pxl lsp
```
