# Windows alpha API

## Ready `Computer` methods

The Windows x64 alpha supports these synchronous methods:

```python
Computer.connect(*, session_id=None) -> Computer
computer.list_windows(app=None) -> list[WindowRef]
computer.get_window(window=None, *, app=None, title_contains=None, pid=None) -> WindowRef
computer.launch_app(app=None, *, bundle_id=None, aumid=None, args=None, wait_for_window=10.0) -> LaunchResult
computer.focus_window(window) -> ActionResult
computer.observe(window, *, include_screenshot=True, include_tree=True, include_actions=False) -> Observation
computer.click(window, *, element=None, at=None, delivery="auto", verify="auto") -> ActionResult
computer.double_click(window, *, element=None, at=None, delivery="auto", verify="auto") -> ActionResult
computer.perform_secondary(window, *, element, action, delivery="auto", verify="auto") -> ActionResult
computer.type_text(window, text, *, element=None, delivery="auto", verify="auto") -> ActionResult
computer.set_value(window, value, *, element, delivery="auto", verify="auto") -> ActionResult
computer.press_key(window, key=None, *, keys=None, delivery="auto", verify="auto") -> ActionResult
computer.scroll(window, *, dy=0, dx=0, element=None, at=None, delivery="auto") -> ActionResult
computer.drag(window, *, start, end, delivery="auto", verify="auto") -> ActionResult
computer.verify(window, condition) -> VerificationResult
```

`list_apps` is not ready in the Windows alpha. Do not simulate application
discovery through undocumented driver calls.

Ready option values are:

- `delivery`: `"auto"` or `"foreground"`.
- action `verify`: `"auto"` or `"none"`.
- click/double-click target: exactly one of `element` or `at`.
- secondary action target: an `element` and an action id/label disclosed by an
  `observe(include_actions=True)` snapshot.
- set-value target: an `element`; this replaces through UIA ValuePattern and
  does not fall back to typing.
- key input: exactly one of `key` or `keys`.
- scroll target: at most one of `element` or `at`; neither means window center.
- drag target: distinct screenshot-relative `start` and `end` points.

`observe(include_actions=True)` requires `include_tree=True`. Background
delivery, explicit tree verification, and screenshot verification remain
unavailable in this release.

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

`emit(observation)` returns a tree-first projection: `elements` is omitted and
the result includes `elements_omitted` plus `element_filter_hint`. The complete
`observation.elements` remains available inside the persistent Python session.
Use a tree index directly with `observation.element(index)`, or explicitly filter
and emit only matching element fields when metadata is needed.

Create an `ElementRef` with either:

```python
state.element(index)
state.find(role=None, name=None, value=None, contains=None,
           enabled=None, visible=True, exact=True)
```

`find` must match exactly one element. Zero matches raise `selector_not_found`;
multiple matches raise `ambiguous_selector`. Inspect `state.elements` and refine
the selector instead of choosing an arbitrary candidate.

## MCP tools

ADH exposes only four MCP tools:

- `start_session({})`
- `run_python({code, session_id?, timeout_ms?})`
- `reset_python({session_id?})`
- `close_session({session_id?})`

`run_python` defaults to a 30-second timeout. Its structured result includes
`status`, `emitted`, `stdout`,
`stderr`, `completed_action_count`, `has_side_effects`, `partial_effects`,
`artifacts`, and `error`.

When a cell creates screenshot artifacts, MCP returns at most the latest
non-redacted screenshot as an image content block. Windows BMP capture is
converted to PNG for transport. Image bytes never appear in
`structuredContent`; the image block metadata carries the matching artifact id
and, when the observation was emitted, snapshot id. If image conversion or
reading fails, use the returned textual tree fallback and do not retry the same
artifact path.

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

Common codes include `window_not_found`, `window_ambiguous`, `stale_element`,
`selector_not_found`, `ambiguous_selector`, `policy_denied`, `desktop_locked`,
`capture_unavailable`, `timeout`, `daemon_unavailable`, `driver_unavailable`,
and `session_busy`.
