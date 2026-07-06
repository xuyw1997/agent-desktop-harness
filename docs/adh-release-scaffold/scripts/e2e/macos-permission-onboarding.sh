#!/usr/bin/env bash
set -euo pipefail

ADH="${ADH_E2E_CLI:-adh}"
TARGET_APP="${ADH_E2E_APP:-TextEdit}"
OUT_DIR="${ADH_E2E_OUT_DIR:-${TMPDIR:-/tmp}/adh-e2e}"
DRY_RUN="${ADH_E2E_DRY_RUN:-0}"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This E2E test only runs on macOS." >&2
  exit 1
fi

run() {
  if [[ "$DRY_RUN" == "1" ]]; then
    printf 'DRY-RUN:'
    printf ' %q' "$@"
    printf '\n'
  else
    "$@"
  fi
}

mkdir -p "$OUT_DIR"

run "$ADH" grant --status --json
run "$ADH" grant --repair --dry-run --json
run "$ADH" grant
run "$ADH" doctor --json
run "$ADH" screenshot --app "$TARGET_APP" --out "$OUT_DIR/screenshot.png"

if [[ "$DRY_RUN" == "1" ]]; then
  run "$ADH" observe --app "$TARGET_APP" --format json
else
  "$ADH" observe --app "$TARGET_APP" --format json >"$OUT_DIR/observe.json"
fi

if [[ "$DRY_RUN" != "1" ]]; then
  test -s "$OUT_DIR/screenshot.png"
  test -s "$OUT_DIR/observe.json"
fi

echo "macOS permission onboarding E2E passed."
