#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-$(node -p "JSON.parse(require('fs').readFileSync('package.json','utf8')).version")}"
APP_PATH="${ADH_MACOS_APP_PATH:-dist/release/github/ADH.app}"
OUT_DIR="${ADH_RELEASE_OUT_DIR:-dist/release/github}"
ZIP_PATH="$OUT_DIR/ADH-${VERSION}-macos-universal.zip"
DMG_PATH="$OUT_DIR/ADH-${VERSION}-macos-universal.dmg"

if [[ ! -d "$APP_PATH" ]]; then
  echo "ADH.app not found: $APP_PATH" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
rm -f "$ZIP_PATH" "$DMG_PATH"

ditto -c -k --keepParent "$APP_PATH" "$ZIP_PATH"

if ! hdiutil create \
  -volname "ADH" \
  -srcfolder "$APP_PATH" \
  -ov \
  -format UDZO \
  "$DMG_PATH"; then
  if [[ "${ADH_ALLOW_DMG_SKIP:-0}" == "1" ]]; then
    echo "Skipping DMG creation because hdiutil failed and ADH_ALLOW_DMG_SKIP=1." >&2
  else
    exit 1
  fi
fi

echo "Created $ZIP_PATH"
if [[ -f "$DMG_PATH" ]]; then
  echo "Created $DMG_PATH"
fi
