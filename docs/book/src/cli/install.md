# install

Fetch and cache external dependencies declared in `pxl.toml`. Use `--clean` to re-fetch dependencies and `--verbose` for progress.

## Usage

Help output from `pxl install --help`:

```text
Fetch and cache external dependencies declared in pxl.toml

Usage: pxl install [OPTIONS]

Options:
      --clean    Re-fetch all dependencies (ignore cache)
  -v, --verbose  Show detailed progress
  -h, --help     Print help
```

## Example

```bash
pxl install --verbose
```
