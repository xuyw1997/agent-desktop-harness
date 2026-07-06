#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-${GITHUB_REF_NAME#v}}"
DMG_PATH="${2:-dist/release/github/ADH-${VERSION}-macos-universal.dmg}"
CASK_PATH="${3:-packaging/homebrew/Casks/adh.rb}"

if [[ -z "$VERSION" ]]; then
  echo "Version is required." >&2
  exit 1
fi

if [[ ! -f "$DMG_PATH" ]]; then
  echo "DMG not found: $DMG_PATH" >&2
  exit 1
fi

if [[ ! -f "$CASK_PATH" ]]; then
  echo "Cask not found: $CASK_PATH" >&2
  exit 1
fi

SHA256="$(shasum -a 256 "$DMG_PATH" | awk '{print $1}')"

python3 - "$CASK_PATH" "$VERSION" "$SHA256" <<'PY'
import pathlib
import re
import sys

path = pathlib.Path(sys.argv[1])
version = sys.argv[2]
sha256 = sys.argv[3]
text = path.read_text()
text = re.sub(r'version "[^"]+"', f'version "{version}"', text)
text = re.sub(r'sha256 "[^"]+"', f'sha256 "{sha256}"', text)
path.write_text(text)
PY

echo "Updated $CASK_PATH to version=$VERSION sha256=$SHA256"

