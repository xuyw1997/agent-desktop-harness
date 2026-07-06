#!/usr/bin/env bash
set -euo pipefail

APP_PATH="${1:-dist/release/github/ADH.app}"

if [[ ! -d "$APP_PATH" ]]; then
  echo "ADH.app not found: $APP_PATH" >&2
  exit 1
fi

codesign --verify --deep --strict --verbose=2 "$APP_PATH"
spctl --assess --type execute --verbose "$APP_PATH"

if command -v xcrun >/dev/null 2>&1; then
  xcrun stapler validate "$APP_PATH" || {
    echo "Stapler validation failed. This may be expected for unsigned dev builds, but not for release." >&2
    exit 1
  }
fi

"$APP_PATH/Contents/MacOS/adh" --version
"$APP_PATH/Contents/MacOS/adh" grant --status --json

