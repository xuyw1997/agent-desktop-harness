#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${ADH_CODESIGN_P12_BASE64:-}" || -z "${ADH_CODESIGN_PASSWORD:-}" ]]; then
  echo "Skipping Developer ID certificate import: ADH_CODESIGN_* secrets are not set." >&2
  exit 0
fi

KEYCHAIN_PATH="${RUNNER_TEMP:-/tmp}/adh-signing.keychain-db"
CERT_PATH="${RUNNER_TEMP:-/tmp}/adh-developer-id.p12"
KEYCHAIN_PASSWORD="$(openssl rand -hex 24)"

echo "$ADH_CODESIGN_P12_BASE64" | base64 --decode >"$CERT_PATH"
security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"
security set-keychain-settings -lut 21600 "$KEYCHAIN_PATH"
security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"
security import "$CERT_PATH" -k "$KEYCHAIN_PATH" -P "$ADH_CODESIGN_PASSWORD" -T /usr/bin/codesign
security list-keychains -d user -s "$KEYCHAIN_PATH" $(security list-keychains -d user | tr -d '"')
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"

echo "Imported Developer ID certificate into $KEYCHAIN_PATH"

