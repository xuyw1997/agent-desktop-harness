# Agent-authored RPA

Write and debug reusable Robot Framework RPA source the same way a coding
agent writes and debugs application code. ADH does not generate business source
from a completed session.

Use this loop:

1. Explore the real app or web surface through ADH and collect stable target,
   state-transition, success, and failure evidence.
2. Create or edit the Robot task, resources, variables schema, Python helpers,
   and test data directly. Current development builds may use
   `adh dev rpa init --out <workspace> --name <name>` for a neutral workspace;
   it must not infer workflow steps.
3. Run `adh dev rpa validate <workspace>` in the current development build.
   Fix every syntax, schema, selector,
   secret, permission, coordinate, or output-scope issue yourself; the validator
   does not rewrite source.
4. When the installed command inventory advertises the fixed `adh rpa run`, run
   the smallest relevant case. Inspect Robot output,
   canonical keyword/action events, partial-effects fields, screenshots, tree
   artifacts, verification, and cleanup results.
5. Observe the current UI when it may have changed, edit the source, and rerun
   the relevant case. Do not restart the whole task blindly after partial
   effects.
6. Run happy-path and recovery regressions before packaging.

If the fixed runner is not advertised, do not substitute PATH `robot`, another
desktop driver, or a shell automation library. Report that RPA execution is not
ready in the installed release after completing source authoring and available
validation.

Reusable source must use stable semantic selectors. Never retain
`element_index`, `snapshot_id`, an ephemeral element token, current-list
position, Tab counts, or an unexplained absolute screen coordinate. Canvas or
other inherently geometric operations may use target-relative coordinates only
when the source declares the coordinate contract and verification strategy.

Robot owns readable business orchestration. Python helpers may parse local
files and perform pure computation, but all desktop or visible-web UI side
effects must go through `ADHLibrary` or the Computer SDK. Do not use another UI
automation library, raw input, `ctypes`, or subprocesses to bypass ADH policy,
logging, recovery, or host confirmation.

Do not place secrets in Robot source, defaults, test data, logs, or reports.
Apply the host agent's confirmation policy immediately before consequential
steps, and keep the approved target and values scoped to that step.
