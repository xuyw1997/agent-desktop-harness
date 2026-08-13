# Windows alpha API

## Ready `Computer` methods

The Windows x64 alpha supports these synchronous methods:

```python
Computer.connect(*, session_id=None) -> Computer
computer.list_apps() -> list[AppRef]
computer.list_displays() -> list[DisplayRef]
computer.get_display(display=None, *, primary=False, window=None) -> DisplayRef
computer.list_windows(app=None) -> list[WindowRef]
computer.get_window(window=None, *, app=None, title_contains=None, pid=None, exclude_ids=None, timeout=0.0, interval=0.2) -> WindowRef
computer.launch_app(app=None, *, bundle_id=None, aumid=None, args=None, wait_for_window=10.0) -> LaunchResult
computer.focus_window(window) -> ActionResult
computer.observe(window, *, include_screenshot=True, include_tree=True, include_actions=False) -> Observation
computer.observe_desktop(display) -> DesktopObservation
computer.project_to_desktop(window_observation, rect) -> DesktopRegion
computer.click(window, *, element=None, at=None, observation=None, max_age_ms=5000, delivery="auto", verify="auto") -> ActionResult
computer.double_click(window, *, element=None, at=None, delivery="auto", verify="auto") -> ActionResult
computer.hover(window, *, element=None, at=None, observation=None, max_age_ms=5000, delivery="auto", verify="auto") -> ActionResult
computer.perform_secondary(window, *, element, action, delivery="auto", verify="auto") -> ActionResult
computer.type_text(window, text, *, element=None, delivery="auto", verify="auto") -> ActionResult
computer.set_value(window, value, *, element, delivery="auto", verify="auto") -> ActionResult
computer.press_key(window, key=None, *, keys=None, delivery="auto", verify="auto") -> ActionResult
computer.press_global_key(key, *, expected_foreground=None) -> ActionResult
computer.scroll(window, *, dy=0, dx=0, element=None, at=None, delivery="auto") -> ActionResult
computer.drag(window, *, start, end, delivery="auto", verify="auto") -> ActionResult
computer.drag_desktop(observation, *, start, end) -> ActionResult
computer.verify(window, condition) -> VerificationResult
export_observation_fixture(observation, destination, *, output_root) -> str
load_observation_fixture(path) -> dict
```

`WindowRef` includes optional `bounds`, `dpi`, `visible`, `minimized`, and
`maximized` fields captured when it was returned. Call `get_window(window)` to
refresh them after the window moves, resizes, minimizes, restores, or maximizes.
The bounds are screen-space metadata; continue to use observation screenshot
coordinates for window actions.

`get_window` is immediate by default. When a click or shortcut can create a
top-level window asynchronously, capture the pre-action ids and pass them as
`exclude_ids` with a bounded `timeout`. The SDK polls lightweight window
inventories and still requires exactly one unexcluded match:

```python
before_ids = {item.id for item in computer.list_windows()}
computer.press_key(window, key="CTRL+O")
dialog = computer.get_window(
    app=window.app,
    title_contains="打开",
    exclude_ids=before_ids,
    timeout=10.0,
    interval=0.2,
)
```

Use `computer.list_apps()` before launch when the installed application identity
is unknown. Its canonical IDs are directly reusable with `launch_app`:
`exe:<absolute-path>` and `aumid:<AUMID>`. Do not use PowerShell,
`Get-StartApps`, shell commands, or guessed install paths for discovery.

`launch_app` also resolves an exact display name, executable filename/stem,
absolute executable path, canonical ID, or AUMID. If it returns compact
`app_ambiguous` candidates, retry once with the selected canonical ID; do not
repeat the same query.

Ready option values are:

- `delivery`: `"auto"` or `"foreground"`.
- action `verify`: `"auto"` or `"none"`.
- click/double-click/hover target: exactly one of `element` or `at`. For a transient
  point click or hover, bind `at` to the screenshot-bearing `Observation` that produced
  it with `observation=state`; the observation must be at most 5000 ms old.
- secondary action target: an `element` and an action id/label disclosed by an
  `observe(include_actions=True)` snapshot.
- set-value target: an `element`; this replaces through UIA ValuePattern and
  does not fall back to typing.
- key input: exactly one of `key` or `keys`.
- `key="CTRL+S"` is one chord. `keys=["CTRL", "S"]` is an ordered sequence
  that presses and releases each token independently. Use the named tokens
  `PLUS`, `EQUALS`, `MINUS`, `NUMPAD_ADD`, or `NUMPAD_SUBTRACT` for punctuation
  inside a chord; `CTRL++` is invalid.
- scroll target: at most one of `element` or `at`; neither means window center.
- drag target: distinct screenshot-relative `start` and `end` points.
- desktop drag target: distinct points in one `DesktopObservation` using that
  display screenshot's local pixel coordinates.

For a system overlay without a stable `WindowRef`, enumerate or resolve the
display, capture it, then perform desktop input:

```python
import time

display = computer.get_display(window=window)
before = computer.observe(window)
region = computer.project_to_desktop(before, element_bounds)
computer.press_global_key("Win+Shift+T", expected_foreground=window)
time.sleep(0.3)
desktop = computer.observe_desktop(display)
computer.drag_desktop(
    desktop,
    start=(region.rect.x, region.rect.y),
    end=(region.rect.x + region.rect.width - 1, region.rect.y + region.rect.height - 1),
)
```

`DisplayRef.topology_generation` detects display removal or rearrangement.
Desktop points are local actual pixels starting at `(0, 0)` for the selected
display; do not add virtual-screen origins or apply DPI scaling. Regions that
span displays fail instead of being clipped. Use bounded `time.sleep()` plus
fresh desktop observations when an overlay may still be loading.

After a global shortcut or desktop drag, enumerate windows again. A desktop-only
overlay may later expose a stable `WindowRef` and UIA tree, such as the Snipping
Tool text-extraction overlay. Observe that window and use its semantic controls
instead of continuing with fragile desktop coordinates.

`observe(include_actions=True)` requires `include_tree=True`. Background
delivery, explicit tree verification, and screenshot verification remain
unavailable in this release.

`stale_element` means that the old `ElementRef` can no longer be used. It does
not identify the cause or prescribe semantic versus coordinate interaction.
If current evidence supports a point interaction, bind it to a fresh screenshot
with an observation guard:

```python
computer.focus_window(window)
state = computer.observe(window, include_screenshot=True)
# Derive this screenshot-relative point from state.screen/state artifacts now.
point = (420, 315)
computer.hover(
    window,
    at=point,
    observation=state,
    max_age_ms=5000,
    verify="none",
)
```

The same guard is available to `click`. It rejects the pointer action with
`stale_observation` if the observation is too
old, belongs to another window/session, lacks a window screenshot, or no longer
matches the current window geometry, DPI, display topology, or foreground
window. Re-observe and recalculate the point; never reuse the old coordinate.

`verify` performs one observation and supports a single condition key:
`text_visible`, `tree_contains`, `window_title_contains`, `element_exists`,
`element_enabled`, or `element_focused`. A normal mismatch returns
`VerificationResult(ok=True, matched=False)`.

## Observations and selectors

Important `Observation` fields are:

```text
session_id, snapshot_id, window, screen, tree, elements,
element_count, raw_node_count, text_truncated, artifacts
```

Use `export_observation_fixture` or the Robot `Export Observation Fixture` keyword to create a self-contained, versioned pure-computation test input from an already captured Observation. Export never observes or captures again, requires a new destination under the explicit output root, copies retained artifacts with relative paths and SHA-256, and writes `actionable=false`. `load_observation_fixture` returns inert JSON rather than a live `Observation`; never construct an `ElementRef` or desktop action from its historical snapshot, indexes, bounds, or coordinates.

Each `ElementSummary` also exposes `parent_index`, `depth`, `automation_id`, and
`class_name`. `parent_index` refers only to another element in the same
observation. Use `state.parent(element)`, `state.ancestors(element)`, and
`state.descendants(element, ...)` for structural queries; never parse tree
indentation to reconstruct ancestry.

`ElementSummary.states` contains only true UIA provider states: `enabled` maps
to `IsEnabled`, `visible` means `IsOffscreen=false`, `keyboard_focusable` maps
to `IsKeyboardFocusable`, and `focused` maps to `HasKeyboardFocus`. An absent
state means false or unavailable. `visible` is not screenshot visibility or a
coordinate-safety guarantee; only the observation-bound bounds/center helpers
and guarded actions perform screenshot geometry checks.

`emit(observation)` returns a tree-first projection: `elements` is omitted and
the result includes `elements_omitted` plus `element_filter_hint`. The complete
`observation.elements` remains available inside the persistent Python session.
Use a tree index directly with `observation.element(index)`, or explicitly filter
and emit only matching element fields when metadata is needed.

Create an `ElementRef` with either:

```python
state.element(index)
state.find(role=None, name=None, value=None, automation_id=None,
           class_name=None, contains=None,
           enabled=None, visible=True, exact=True)
state.element_details(element)
```

For an observation-guarded coordinate fallback, use
`state.element_bounds(element)` or `state.element_center(element)`. Both require
an `ElementRef` from that exact snapshot, positive bounds fully inside the
window screenshot, and never relocate by role or name. They raise
`element_bounds_unavailable` when the coordinate cannot be derived safely.

`find` must match exactly one element. Zero matches raise `selector_not_found`;
multiple matches raise `ambiguous_selector` with a bounded candidate projection
containing automation/class identity, hierarchy, bounds, and states. Refine the
selector instead of choosing an arbitrary candidate. Use
`state.element_details(element)` only when one captured element needs fuller
metadata.

## MCP tools

ADH exposes only eight MCP tools:

- `start_session({})`
- `run_python({code, session_id?, timeout_ms?})`
- `reset_python({session_id?})`
- `close_session({session_id?})`
- `init_rpa({out, name})`
- `validate_rpa({path, variables?, output_dir?, output_root?, task?, include_tags?, exclude_tags?})`
- `run_rpa({path, variables?, output_dir?, output_root?, task?, include_tags?, exclude_tags?})`
- `read_log_events({path, execution_id?, event_id?, parent_event_id?, cursor?, limit?})`

`start_session` is optional. Without `session_id`, `run_python` reuses the
connection-default session or creates one when none is live.

`init_rpa` uses the same neutral scaffold implementation as `adh rpa init`.
The destination must be absent or empty; it never overwrites agent source or
generates business steps. `validate_rpa` and `run_rpa` likewise share their
implementation and structured results with the corresponding CLI commands.
When explicit validation is useful, pass the same optional `task`, `include_tags`, and
`exclude_tags` selection that the focused execution will use. Do not add a separate
validation call mechanically before every run because `run_rpa` validates internally. `include_tags` and
`exclude_tags` are arrays of Robot tag expressions. Results expose the
normalized effective filters as `selection`.

`validate_rpa` returns blocking `issues`, nonblocking `warnings`, and detailed source-health path/line findings under `diagnostics.source_health`. `run_rpa` preserves nonblocking warnings in its result and `adh-rpa-run.json`; it never executes when a source-health issue exists.

Each tool returns compact JSON in a text content block; ADH does not duplicate
the result in `structuredContent`. `run_python` always includes `status` and
`emitted`. Non-default action counts, partial effects, output, errors,
truncation metadata, and unreferenced artifacts appear only when relevant.
Failed or partially completed `run_python` and `run_rpa` calls include
`diagnostics.event_excerpt`, `diagnostics.artifacts`, and
`diagnostics.log_ref`. Read them in that order; use the referenced canonical
JSONL when the bounded unchanged event slice is insufficient. These fields
provide evidence access and do not diagnose the UI-specific cause.

When a cell creates screenshot artifacts, MCP returns at most the latest
non-redacted screenshot as an image content block. Windows BMP capture is
converted to PNG for transport. Image bytes never appear in the JSON text
content; the image block metadata carries the matching artifact id
and, when the observation was emitted, snapshot id. If image conversion or
reading fails, use the returned textual tree fallback and do not retry the same
artifact path.

`emitted` has a 32 KiB compact UTF-8 budget. Exact duplicate JSON values are
kept once. When oversized whole items do not fit, the response contains a
bounded JSON preview and the complete emitted value is stored as a daemon-owned
JSON Artifact. Use `truncation.complete_output_artifact_id` only when the compact
projection is insufficient; narrow the next projection/filter instead of
retrying the same broad emit. `read_log_events` pages unchanged canonical events
backward from the newest matching event and never summarizes their payloads.

## CLI-only execution

Use the CLI only when the eight host-managed MCP tools are unavailable and
`platform-diagnostics.md` confirms the installed CLI path is appropriate. Its
execution command names are identical to MCP:

```powershell
adh start_session
adh run_python --code <code> --json
adh run_python --file <path> --json
adh reset_python --session-id <id>
adh close_session --session-id <id>
```

Without `--session-id`, the CLI reuses its daemon-owned current session and
creates one when none is live. Use an explicit session id only for isolation or
parallel work. A one-shot cell is expressed as start, run, then close; there is
no separate ephemeral execution surface.

CLI-only hosts can consume a daemon artifact without guessing its internal
path:

```powershell
adh artifact get <artifact-id>
adh artifact export <artifact-id> --output <path>
```

Export refuses to overwrite unless `--force` is explicit and returns the
destination size and SHA-256.

Use `emit(value)` for every deliberate output; final-expression values are
discarded. Emit compact JSON projections rather than whole ADH models: filter
elements to relevant candidates, cap lists, and include only the identities,
text, and artifact references required by the next step. Values must be
JSON-compatible. Serialization failure ends the cell.

## Errors

Discovery and environment problems raise `ADHError`; desktop action failures
raise `ADHActionError`. Inspect `exc.info.code`, `message`, `recovery`,
`retryable`, and `details` when explicitly handling an alternate path.

Common codes include `window_not_found`, `window_ambiguous`, `display_not_found`,
`stale_display_topology`, `desktop_point_out_of_bounds`, `cross_display_region`,
`foreground_mismatch`, `stale_element`,
`selector_not_found`, `ambiguous_selector`, `policy_denied`, `desktop_locked`,
`capture_unavailable`, `timeout`, `daemon_unavailable`, `driver_unavailable`,
and `session_busy`.
