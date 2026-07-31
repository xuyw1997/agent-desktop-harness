# Agent-authored RPA

Write and debug reusable Robot Framework RPA source the same way a coding
agent writes and debugs application code. ADH does not generate business source
from a completed session.

Use this loop:

1. Explore the real app or web surface through ADH and collect stable target,
   state-transition, success, and failure evidence.
2. Create or edit the Robot task, resources, variables schema, Python helpers,
   and test data directly. Use MCP `init_rpa` with `out` and `name` for a
   neutral workspace; it must not infer workflow steps or overwrite a non-empty
   destination. Use `adh rpa init --out <workspace> --name <name>` only in a
   CLI-only host.
3. Run `validate_rpa` through host-managed MCP before every execution, passing
   the same `variables` JSON file that will be used for the run when one exists.
   Use `adh rpa validate <workspace> --vars <input.json>` only in a CLI-only host.
   Fix every syntax, schema, selector,
   secret, permission, coordinate, or output-scope issue yourself; the validator
   does not rewrite source.
4. Run the smallest relevant case with MCP `run_rpa`. Set `output_root` to an
   explicitly authorized workspace/artifact root and keep `output_dir` inside
   it. Use `adh rpa run --output-root <root>` only as the CLI fallback. Inspect Robot output,
   canonical keyword/action events, partial-effects fields, screenshots, tree
   artifacts, verification, and cleanup results.

The runner validates Robot syntax, imports, keyword signatures, and variables
against `variables.schema.json` before execution. Every event has an `event_id`;
an action start is a child of its Robot keyword, and the action outcome is a
child of that start event. `adh-rpa-evidence.json` reports completed actions,
partial effects, failure artifacts, and cleanup of windows created by the RPA.
`Save Artifact` cannot write outside `ADH_RPA_OUTPUT_DIR`.

5. Observe the current UI when it may have changed, edit the source, and rerun
   the relevant case. Do not restart the whole task blindly after partial
   effects.
6. Run happy-path and recovery regressions before delivery.

For visible web tasks, wait on explicit semantic ready conditions with bounded
polling. Keep screenshots disabled while polling; capture them only after a
ready state, for final success evidence, or once for timeout diagnosis. The
minimal shipped web pattern uses `Open Web Page`, `Wait For Element` with a
document ancestor selector, `Set Field Value`, `Click Element`, and explicit
title/text assertions. Launching a page must not attach ambiguously to one of
the user's existing browser windows.

If the fixed runner is unavailable, do not substitute PATH `robot`, another
desktop driver, or a shell automation library. Report that the installed
runtime is incomplete after completing source authoring and available validation.

Reusable source must use stable semantic selectors. Never retain
`element_index`, `snapshot_id`, an ephemeral element token, current-list
position, Tab counts, or an unexplained absolute screen coordinate. Canvas or
other inherently geometric operations may use target-relative coordinates only
when the source declares the coordinate contract and verification strategy.

For a transient control fallback, a reusable task may call `Click Observed
Point` only with a screenshot captured in the current run. The point must be
recomputed from current observation bounds, a declared target-relative geometry
contract, or an agent-authored pure-computation helper. Do not persist a point
from exploration or expect Robot itself to visually interpret a screenshot.
After the guarded click, assert an independent postcondition; a disappearing
button is not sufficient evidence of success.

Robot owns readable business orchestration. Python helpers may parse local
files and perform pure computation, but all desktop or visible-web UI side
effects must go through `ADHLibrary` or the Computer SDK. Do not use another UI
automation library, raw input, `ctypes`, or subprocesses to bypass ADH policy,
logging, recovery, or host confirmation.

Do not place secrets in Robot source, defaults, test data, logs, or reports.
Apply the host agent's confirmation policy immediately before consequential
steps, and keep the approved target and values scoped to that step.
