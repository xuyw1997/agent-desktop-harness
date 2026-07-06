#!/usr/bin/env bash
set -euo pipefail

OUT_DIR="${1:-dist/release/github}"
CHECKSUMS="$OUT_DIR/checksums.txt"

if [[ ! -d "$OUT_DIR" ]]; then
  echo "Release output directory not found: $OUT_DIR" >&2
  exit 1
fi

find "$OUT_DIR" \
  -maxdepth 1 \
  -type f \
  \( -name "*.dmg" -o -name "*.zip" -o -name "*.tgz" -o -name "*.msi" -o -name "*.exe" \) \
  -print0 \
  | sort -z \
  | xargs -0 shasum -a 256 >"$CHECKSUMS"

echo "Wrote $CHECKSUMS"

