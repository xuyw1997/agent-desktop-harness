#!/usr/bin/env bash
set -euo pipefail

ARTIFACT="${1:-dist/release/github/ADH.zip}"

if [[ -z "${APPLE_NOTARY_KEY_ID:-}" || -z "${APPLE_NOTARY_ISSUER_ID:-}" || -z "${APPLE_NOTARY_API_KEY_P8_BASE64:-}" ]]; then
  echo "Skipping notarization: APPLE_NOTARY_* secrets are not set." >&2
  exit 0
fi

if [[ ! -f "$ARTIFACT" ]]; then
  echo "Notarization artifact not found: $ARTIFACT" >&2
  exit 1
fi

KEY_PATH="${RUNNER_TEMP:-/tmp}/AuthKey_${APPLE_NOTARY_KEY_ID}.p8"
echo "$APPLE_NOTARY_API_KEY_P8_BASE64" | base64 --decode >"$KEY_PATH"

xcrun notarytool submit "$ARTIFACT" \
  --key "$KEY_PATH" \
  --key-id "$APPLE_NOTARY_KEY_ID" \
  --issuer "$APPLE_NOTARY_ISSUER_ID" \
  --wait

xcrun stapler staple "$ARTIFACT" || true
echo "notarization complete: $ARTIFACT"

