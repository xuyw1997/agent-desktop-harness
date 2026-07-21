# Action and cell diagnostics

Start recovery with a fresh observation. An element reference belongs to one
snapshot and may become stale after any UI change.

Use these responses:

| Error or state | Response |
|---|---|
| `selector_not_found` | Inspect the current tree and elements; correct the selector. |
| `ambiguous_selector` | Add role, name, value, enabled, visible, or title constraints. |
| `stale_element` / `missing_snapshot` | Observe again and create a new `ElementRef`. |
| `window_not_found` / `window_ambiguous` | List windows and refine app, title, or PID. |
| `background_unavailable` | Use the default `delivery="auto"`; use foreground only when required. |
| `foreground_swap_failed` | Re-observe and verify the intended window can receive foreground input. |
| `verification_failed` | Observe the actual result; do not assume the action had no effect. |
| `session_busy` | Wait for the current cell to finish; cells are not queued. |
| `timeout` / `worker_crashed` | Inspect partial effects, reset if needed, then observe before continuing. |
| `policy_denied` / `permission_denied` | Stop and follow the reported recovery; do not bypass policy. |

For runtime evidence, run:

```powershell
adh dev doctor --json
adh dev status --json
adh dev windows driver-status --json
```

The driver automatically chooses and records its dispatch path. Treat path,
fallback, focus, cursor, and verification details as diagnostics only. There is
no public `path_hint`, and agents must not force a native path or call the driver
protocol directly.

When `partial_effects=true`, completed child actions remain real and logged.
Never convert the cell to success, and never retry the full cell without first
reconciling the visible desktop state.
