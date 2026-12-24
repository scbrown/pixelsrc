# Pixelsrc: Pixel Art Format
# Run `just --list` to see available recipes

# Quiet by default to save context; use verbose=true for full output
verbose := "false"

# Default recipe - show available commands
default:
    @just --list

# === Development ===

# Build the project
build:
    cargo build

# Build release binary
release:
    cargo build --release

# Run tests
test:
    cargo test {{ if verbose == "true" { "--verbose" } else { "" } }}

# Run linter (clippy)
lint:
    cargo clippy --all-targets

# Format code
fmt:
    cargo fmt --all

# Check formatting without changing files
fmt-check:
    cargo fmt --all -- --check

# Run all checks (format, lint, test)
check: fmt-check lint test

# === Coverage ===

# Generate coverage report (requires cargo-llvm-cov: cargo install cargo-llvm-cov)
coverage:
    cargo llvm-cov --all-features {{ if verbose == "true" { "--html" } else { "" } }}

# Generate coverage and open HTML report
coverage-html:
    cargo llvm-cov --all-features --html --open

# Generate LCOV format (for CI/Codecov)
coverage-lcov:
    cargo llvm-cov --all-features --lcov --output-path lcov.info

# Clean build artifacts
clean:
    cargo clean

# === CLI ===

# Render an example (e.g., just render coin)
render name:
    cargo run -- render examples/{{name}}.jsonl -o /tmp/{{name}}.png && echo "Saved to /tmp/{{name}}.png"

# Regenerate README art with released pxl 0.4.0 (or pass its path explicitly)
readme-assets pxl="pxl":
    python3 scripts/render-readme.py --pxl {{quote(pxl)}}

# Check that every README example and PNG matches its pixelsrc source
readme-assets-check pxl="pxl":
    python3 scripts/render-readme.py --pxl {{quote(pxl)}} --check

# Regenerate the roadmap timeline and pictures with released pxl 0.14.4
roadmap-assets pxl="pxl":
    python3 scripts/render-roadmap.py --pxl {{quote(pxl)}}

# Check that the roadmap timeline and pictures match their pixelsrc source
roadmap-assets-check pxl="pxl":
    python3 scripts/render-roadmap.py --pxl {{quote(pxl)}} --check

# List built-in palettes
palettes:
    cargo run -- palettes list

# Run the demo
demo:
    ./demo.sh

# === Issue Tracking ===

# Show ready issues
ready:
    bd ready

# Show all open issues
issues:
    bd list --status open

# Show blocked issues
blocked:
    bd blocked

# Sync issues with remote
sync:
    bd sync

# === Git Helpers ===

# Status check
status:
    @git status
    @echo ""
    @bd list --status in_progress 2>/dev/null || true
