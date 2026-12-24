#!/usr/bin/env bash
# Renders the icons in packaging/ (Linux, Windows, macOS) from packaging/icon.svg.
# Requires: rsvg-convert (librsvg) and magick (ImageMagick).
set -euo pipefail

PACKAGING="$(cd "$(dirname "${BASH_SOURCE[0]}")/../packaging" && pwd)"

for tool in rsvg-convert magick; do
  command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }
done

render() {
  rsvg-convert -w "$1" -h "$1" "$PACKAGING/icon.svg" -o "$2"
}

# The macOS bundle's icon set is made from this one by `xtask package`.
render 1024 "$PACKAGING/icon.png"
render 512 "$PACKAGING/linux/comicrd.png"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
ico_inputs=()
for size in 16 24 32 48 64 128 256; do
  render "$size" "$TMP_DIR/${size}.png"
  ico_inputs+=("$TMP_DIR/${size}.png")
done
magick "${ico_inputs[@]}" "$PACKAGING/windows/comicrd.ico"
