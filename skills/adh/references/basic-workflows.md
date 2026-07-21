# Basic workflows

## MCP session

Call `start_session`, retain its `session_id`, and use `run_python` for composed
desktop work. Variables persist between cells in the same session.

Start by discovering and observing:

```python
windows = computer.list_windows()
emit([{"app": item.app, "title": item.title, "pid": item.pid} for item in windows])
```

Then select one window and collect only the evidence needed:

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

Use the `ArtifactRef.path` values in the observation when the host can open
local image or tree artifacts. Requesting neither screenshot nor tree is useful
for cheap metadata refreshes; omitted evidence is not captured or written.

## Launch and attach

Launch by executable identity when the app is not running:

```python
launched = computer.launch_app("notepad.exe", wait_for_window=10)
window = launched.windows[0] if launched.windows else computer.get_window(app="Notepad")
emit(window)
```

If selection is ambiguous, call `list_windows()` and refine with `app`,
`title_contains`, or `pid`. Do not guess a native window handle.

## Select and act

Prefer a unique semantic selector:

```python
state = computer.observe(window, include_screenshot=False, include_tree=True)
button = state.find(role="button", name="Save", exact=True)
computer.click(window, element=button)
emit(computer.observe(window, include_screenshot=False, include_tree=True))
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
computer.press_key(window, keys=["CTRL", "S"])
for _ in range(4):
    computer.scroll(window, dy=720)
```

Use one cell for a short, coherent sequence. Split long workflows at meaningful
checkpoints and `emit` the observation that proves each checkpoint.

## Recovery loop

On any action failure or timeout:

1. Inspect `status`, `error`, `completed_action_count`, and `partial_effects`.
2. Run a new cell that observes the window.
3. Resolve a new element reference from the new snapshot.
4. Continue only the unfinished portion.

Catch `ADHActionError` only when the workflow has an explicit alternate path.
Do not catch it merely to report success or repeat the same action.
