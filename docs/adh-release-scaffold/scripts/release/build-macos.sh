#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MACOS_ROOT="$REPO_ROOT/native/macos"
APP_PATH="${ADH_MACOS_APP_PATH:-$REPO_ROOT/dist/release/github/ADH.app}"
CONFIGURATION="${ADH_SWIFT_CONFIGURATION:-release}"

if [[ ! -f "$MACOS_ROOT/Package.swift" ]]; then
  echo "Swift package not found: $MACOS_ROOT/Package.swift" >&2
  exit 1
fi

swift build \
  --package-path "$MACOS_ROOT" \
  --configuration "$CONFIGURATION" \
  --product adh

BUILT_BIN="$(swift build --package-path "$MACOS_ROOT" --configuration "$CONFIGURATION" --show-bin-path)/adh"
if [[ ! -x "$BUILT_BIN" ]]; then
  echo "Built adh executable not found: $BUILT_BIN" >&2
  exit 1
fi

rm -rf "$APP_PATH"
mkdir -p "$APP_PATH/Contents/MacOS" "$APP_PATH/Contents/Resources"
cp "$BUILT_BIN" "$APP_PATH/Contents/MacOS/adh"
cp "$MACOS_ROOT/Resources/Info.plist" "$APP_PATH/Contents/Info.plist"
"$REPO_ROOT/scripts/release/sync-macos-info-plist-version.sh" "$APP_PATH/Contents/Info.plist"

chmod +x "$APP_PATH/Contents/MacOS/adh"

echo "macOS app artifact ready: $APP_PATH"
