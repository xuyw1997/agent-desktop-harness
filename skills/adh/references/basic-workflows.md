# Basic workflows

## MCP session

Call `run_python` directly for sequential work; ADH creates and reuses a
connection-default session when `session_id` is omitted. Call `start_session`
and retain its `session_id` only for isolated or parallel work. Use `run_python`
for composed desktop work. Variables persist between cells in the same session.

Start by discovering and observing:

```python
windows = computer.list_windows()
emit([{"app": item.app, "title": item.title, "pid": item.pid} for item in windows])
```

Then select one window and emit its tree-first observation:

```python
window = computer.get_window(app="Notepad", title_contains="notes")
state = computer.observe(
    window,
    include_screenshot=True,
    include_tree=True,
    include_actions=False,
)
emit(state)
```

Whole-observation output contains the tree but omits `elements`. Stop and inspect
the tree. When an index uniquely identifies the target, use
`state.element(index)` in the next cell without returning element metadata.

When bounds, states, value, or actions are needed, filter before emitting:

```python
matches = [
    item
    for item in state.elements
    if item.role == "textbox" or (item.name and "search" in item.name.casefold())
]
emit({
    "snapshot_id": state.snapshot_id,
    "matches": [
        {
            "index": item.element_index,
            "role": item.role,
            "name": item.name,
            "value": item.value,
            "states": item.states,
            "actions": item.actions,
        }
        for item in matches
    ],
})
```

Use task-specific predicates. Do not return every element, filter only by broad
roles, or take the first N controls without regard to the task.

Use the `ArtifactRef.path` values in the observation when the host can open
local image or tree artifacts. Requesting neither screenshot nor tree is useful
for cheap metadata refreshes; omitted evidence is not captured or written.

## Launch and attach

Launch by executable identity when the app is not running. Treat the launch
result as candidate evidence, not as proof of target identity:

```python
before = computer.list_windows()
before_ids = {item.id for item in before}
launched = computer.launch_app("notepad.exe", wait_for_window=10)
after = computer.list_windows()
candidates = [
    item
    for item in after
    if item.app.casefold() == "notepad.exe"
    and (item.id not in before_ids or "notes" in item.title.casefold())
]
if len(candidates) != 1:
    raise RuntimeError(
        "expected one launched Notepad target, found "
        + repr([(item.id, item.title, item.pid) for item in candidates])
    )
window = candidates[0]
computer.focus_window(window)
state = computer.observe(
    window,
    include_screenshot=True,
    include_tree=True,
)
emit({
    "app": window.app,
    "window_id": window.id,
    "title": window.title,
    "pid": window.pid,
    "observation": state,
})
```

If selection is ambiguous, call `list_windows()` and refine with `app`,
`title_contains`, or `pid`. Do not guess a native window handle, select the
first launch result by position, or continue without focusing and observing the
chosen target.

### Application foreground gate

Apply this gate to every GUI application, whether it was launched, reused, or
selected from existing windows. Apps can reuse an existing process, return
windows in an unrelated order, or expose modal dialogs and transient surfaces
above the intended content. Browsers can additionally reuse tabs or show
extension, permission, and first-run popups. Therefore, after launching or
selecting any app window:

1. Enumerate current windows. When an operation may create a window, compare
   the before and after inventories. Select the exact target using expected app,
   title/content marker, pid, and new-window evidence. A returned first window
   is only a candidate.
2. Call `focus_window` before typing, global shortcuts, semantic polling, or any
   click or action that depends on the active application.
3. Observe with both screenshot and tree. Require evidence of the expected app
   content instead of treating successful process launch as readiness.
4. If a modal, dialog, overlay, popup, or first-run surface obscures the target,
   dismiss only the authorized surface, enumerate windows again, refocus the
   intended target window, and take a fresh screenshot/tree observation.
5. Use a bounded readiness wait. On timeout, emit the window candidates and one
   diagnostic observation; do not repeatedly inspect the same stale evidence
   or close a window whose identity was never confirmed.

## Select and act

Prefer a unique semantic selector:

```python
state = computer.observe(window, include_screenshot=False, include_tree=True)
button = state.find(role="button", name="Save", exact=True)
computer.click(window, element=button)
after = computer.observe(window, include_screenshot=False, include_tree=True)
emit({
    "snapshot_id": after.snapshot_id,
    "save_candidates": [
        {"index": item.element_index, "name": item.name, "states": item.states}
        for item in after.elements
        if item.role == "button" and item.name and "save" in item.name.casefold()
    ][:10],
})
```

Use a current observation index when names are unavailable:

```python
target = state.element(12)
computer.click(window, element=target)
```

Use a screenshot-relative point only as a fallback:

```python
computer.click(window, at=(420, 315))
```

## Keyboard, text, and scrolling

```python
computer.type_text(window, "Quarterly report", element=state.element(12))
computer.press_key(window, key="CTRL+S")
for _ in range(4):
    computer.scroll(window, dy=720)
```

`key` sends one named key or one chord whose tokens are joined by `+`.
`keys` sends an ordered sequence, so `keys=["CTRL", "S"]` releases Control
before sending S and is not Save. Examples:

```python
computer.press_key(window, key="CTRL+V")       # one chord
computer.press_key(window, key="CTRL+PLUS")    # Ctrl and the +/= key
computer.press_key(window, keys=["Alt", "h", "f", "s", "12", "Return"])
computer.press_key(window, keys=["+", "12"])  # literal text/key sequence
```

Use `PLUS`, `MINUS`, `NUMPAD_ADD`, or `NUMPAD_SUBTRACT` for those keys inside
a chord. Do not write `CTRL++`; the empty chord token is rejected.

Use one cell for a short, coherent sequence. Split long workflows at meaningful
checkpoints. Emit the tree-first observation to select an index, or emit a
task-specific filtered element projection only when extra metadata is required.

## Recovery loop

On any action failure or timeout:

1. Inspect `status`, `error`, `completed_action_count`, and `partial_effects`.
2. Run a new cell that observes the window.
3. Resolve a new element reference from the new snapshot.
4. Continue only the unfinished portion.

Catch `ADHActionError` only when the workflow has an explicit alternate path.
Do not catch it merely to report success or repeat the same action.
