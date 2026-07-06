#!/usr/bin/env bash
set -euo pipefail

VERSION="${GITHUB_REF_NAME:-}"
PACKAGE_JSON="${1:-package.json}"

if [[ ! -f "$PACKAGE_JSON" ]]; then
  echo "package.json not found: $PACKAGE_JSON" >&2
  exit 1
fi

PKG_VERSION="$(node -p "JSON.parse(require('fs').readFileSync('$PACKAGE_JSON','utf8')).version")"

if [[ -n "$VERSION" && "$VERSION" == v* ]]; then
  TAG_VERSION="${VERSION#v}"
  if [[ "$TAG_VERSION" != "$PKG_VERSION" ]]; then
    echo "Version mismatch: tag=$TAG_VERSION package=$PKG_VERSION" >&2
    exit 1
  fi
fi

echo "Version ok: $PKG_VERSION"

