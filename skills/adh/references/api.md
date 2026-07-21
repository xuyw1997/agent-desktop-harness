# Windows alpha API

## Ready `Computer` methods

The Windows x64 alpha supports these synchronous methods:

```python
Computer.connect(*, session_id=None) -> Computer
computer.list_windows(app=None) -> list[WindowRef]
computer.get_window(window=None, *, app=None, title_contains=None, pid=None) -> WindowRef
computer.launch_app(app=None, *, bundle_id=None, aumid=None, args=None, wait_for_window=10.0) -> LaunchResult
computer.observe(window, *, include_screenshot=True, include_tree=True, include_actions=False) -> Observation
computer.click(window, *, element=None, at=None, delivery="auto", verify="auto") -> ActionResult
computer.type_text(window, text, *, element=None, delivery="auto", verify="auto") -> ActionResult
computer.press_key(window, key=None, *, keys=None, delivery="auto", verify="auto") -> ActionResult
computer.scroll(window, *, dy=0, dx=0, element=None, at=None, delivery="auto") -> ActionResult
```

`list_apps`, `focus_window`, `double_click`, `perform_secondary`, `set_value`,
`drag`, and `verify` are not ready in the Windows first-usable release. Do not
simulate them through undocumented driver calls.

Ready option values are:

- `delivery`: `"auto"` or `"foreground"`.
- action `verify`: `"auto"` or `"none"`.
- click target: exactly one of `element` or `at`.
- key input: exactly one of `key` or `keys`.
- scroll target: at most one of `element` or `at`; neither means window center.

`observe(include_actions=True)`, background delivery, tree verification, and
screenshot verification are unavailable in this release.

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
