# Action and cell diagnostics

Start recovery from the failed tool result's `diagnostics.event_excerpt`. It is
the bounded causal slice of the canonical event log and identifies the failed
event, completed side effects, and relevant artifact references. Do not inspect
every report, artifact, or raw process log. Open only artifacts referenced by
the causal slice. Take a fresh observation only when those events show that an
action or external event may have changed the UI. An element reference belongs
to one snapshot and may become stale after any UI change.

Use these responses:

| Error or state | Response |
|---|---|
| `selector_not_found` | Inspect the current tree and elements; correct the selector. |
| `ambiguous_selector` | Add role, name, value, enabled, visible, or title constraints. |
| `missing_snapshot` | Observe again and create a new `ElementRef`. |
| `stale_element` on stable UI | Observe once and create a new `ElementRef`. |
| `stale_element` on a transient control | Do not loop semantic retries. Focus the target window, take one fresh screenshot, and use `computer.click(..., at=point, observation=state, max_age_ms=5000, verify="none")`, then verify the postcondition separately. |
| `stale_observation` | The guarded screenshot became unsafe; take a new screenshot and recalculate the point. |
| `window_not_found` / `window_ambiguous` | List windows and refine app, title, or PID. |
| `background_unavailable` | Use the default `delivery="auto"`; use foreground only when required. |
| `foreground_swap_failed` | Re-observe and verify the intended window can receive foreground input. |
| Overlay is visible but the next desktop action is unclear | Call `list_windows()` again. If the overlay now exposes a stable window, observe it and use a unique semantic control. |
| A shortcut types one character or does nothing | Use `key="CTRL+V"` for a chord; `keys=["CTRL", "V"]` is a sequence. Use the named token `PLUS` inside a chord. |
| `verification_failed` | Observe the actual result; do not assume the action had no effect. |
| `session_busy` | Wait for the current cell to finish; cells are not queued. |
| `timeout` / `worker_crashed` | Inspect partial effects, reset if needed, then observe before continuing. |
| `policy_denied` / `permission_denied` | Stop and follow the reported recovery; do not bypass policy. |

Only for a runtime, driver, worker, installation, or crash-class failure, run:

```powershell
adh doctor --json
adh status --json
adh windows driver-status --json
```

The driver automatically chooses and records its dispatch path. Treat path,
fallback, focus, cursor, and verification details as diagnostics only. There is
no public `path_hint`, and agents must not force a native path or call the driver
protocol directly.

When `partial_effects=true`, completed child actions remain real and logged in
the same causal event chain.
Never convert the cell to success, and never retry the full cell without first
reconciling the visible desktop state.
