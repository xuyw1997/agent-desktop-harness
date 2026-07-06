#!/usr/bin/env bash
set -euo pipefail

APP_PATH="${1:-dist/release/github/ADH.app}"
IDENTITY="${ADH_CODESIGN_IDENTITY:-Developer ID Application}"
ENTITLEMENTS="${ADH_ENTITLEMENTS:-native/macos/ADH.entitlements}"

if [[ ! -d "$APP_PATH" ]]; then
  echo "ADH.app not found: $APP_PATH" >&2
  exit 1
fi

if [[ ! -f "$ENTITLEMENTS" ]]; then
  echo "Entitlements file not found: $ENTITLEMENTS" >&2
  exit 1
fi

codesign \
  --force \
  --deep \
  --options runtime \
  --timestamp \
  --entitlements "$ENTITLEMENTS" \
  --sign "$IDENTITY" \
  "$APP_PATH"

codesign --verify --deep --strict --verbose=2 "$APP_PATH"
echo "codesign complete: $APP_PATH"

