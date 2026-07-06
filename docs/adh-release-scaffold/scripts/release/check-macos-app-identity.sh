#!/usr/bin/env bash
set -euo pipefail

APP_PATH="${1:-dist/release/github/ADH.app}"
EXPECTED_BUNDLE_ID="${ADH_EXPECTED_BUNDLE_ID:-dev.adh.agent}"
EXPECTED_EXECUTABLE="${ADH_EXPECTED_EXECUTABLE:-adh}"
EXPECTED_DISPLAY_NAME="${ADH_EXPECTED_DISPLAY_NAME:-ADH}"
EXPECTED_VERSION="${ADH_EXPECTED_VERSION:-}"
INFO_PLIST="$APP_PATH/Contents/Info.plist"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

if [[ ! -d "$APP_PATH" ]]; then
  echo "ADH.app not found: $APP_PATH" >&2
  exit 1
fi

if [[ ! -f "$INFO_PLIST" ]]; then
  echo "Info.plist not found: $INFO_PLIST" >&2
  exit 1
fi

read_plist() {
  /usr/libexec/PlistBuddy -c "Print :$1" "$INFO_PLIST"
}

BUNDLE_ID="$(read_plist CFBundleIdentifier)"
EXECUTABLE="$(read_plist CFBundleExecutable)"
DISPLAY_NAME="$(read_plist CFBundleDisplayName)"
SHORT_VERSION="$(read_plist CFBundleShortVersionString)"
BUNDLE_VERSION="$(read_plist CFBundleVersion)"

if [[ -z "$EXPECTED_VERSION" && -f "$REPO_ROOT/package.json" ]]; then
  EXPECTED_VERSION="$(node -p "JSON.parse(require('fs').readFileSync('$REPO_ROOT/package.json','utf8')).version")"
fi

if [[ "$BUNDLE_ID" != "$EXPECTED_BUNDLE_ID" ]]; then
  echo "Bundle id mismatch: expected=$EXPECTED_BUNDLE_ID actual=$BUNDLE_ID" >&2
  exit 1
fi

if [[ "$EXECUTABLE" != "$EXPECTED_EXECUTABLE" ]]; then
  echo "Executable mismatch: expected=$EXPECTED_EXECUTABLE actual=$EXECUTABLE" >&2
  exit 1
fi

if [[ "$DISPLAY_NAME" != "$EXPECTED_DISPLAY_NAME" ]]; then
  echo "Display name mismatch: expected=$EXPECTED_DISPLAY_NAME actual=$DISPLAY_NAME" >&2
  exit 1
fi

if [[ ! -x "$APP_PATH/Contents/MacOS/$EXECUTABLE" ]]; then
  echo "Bundle executable is not executable: $APP_PATH/Contents/MacOS/$EXECUTABLE" >&2
  exit 1
fi

if [[ -z "$SHORT_VERSION" || -z "$BUNDLE_VERSION" ]]; then
  echo "Bundle version fields must not be empty." >&2
  exit 1
fi

if [[ -n "$EXPECTED_VERSION" ]]; then
  if [[ "$SHORT_VERSION" != "$EXPECTED_VERSION" || "$BUNDLE_VERSION" != "$EXPECTED_VERSION" ]]; then
    echo "Bundle version mismatch: expected=$EXPECTED_VERSION short=$SHORT_VERSION bundle=$BUNDLE_VERSION" >&2
    exit 1
  fi
fi

echo "macOS app identity ok: bundle=$BUNDLE_ID executable=$EXECUTABLE version=$SHORT_VERSION"
