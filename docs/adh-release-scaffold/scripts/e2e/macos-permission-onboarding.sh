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

export ADH_E2E_TARGET_APP="$TARGET_APP"
OBSERVE_CODE='import os; w = computer.get_window(app=os.environ["ADH_E2E_TARGET_APP"]); s = computer.observe(w, include_screenshot=True, include_tree=True); assert any(a.kind == "image" and a.path for a in s.artifacts); emit(s)'

if [[ "$DRY_RUN" == "1" ]]; then
  run "$ADH" run_python --code "$OBSERVE_CODE"
else
  "$ADH" run_python --code "$OBSERVE_CODE" >"$OUT_DIR/observe.json"
fi

if [[ "$DRY_RUN" != "1" ]]; then
  test -s "$OUT_DIR/observe.json"
fi

echo "macOS permission onboarding E2E passed."
