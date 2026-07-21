---
name: adh
description: Control real Windows desktop applications through the ADH Computer SDK using trusted Python over MCP or the ADH CLI. Use when an agent needs to launch or find an app window, observe its screenshot or accessibility tree, click, type, press keys, scroll, diagnose ADH readiness, or turn an observed desktop workflow into an RPA draft.
---

# ADH Computer Use

Use ADH through its Python code-first surface. Do not call the native driver,
named pipes, or internal action paths directly, and do not invent standalone
commands such as `adh click` or `adh screenshot`.

Before controlling an app, read:

- `references/basic-workflows.md` for the required observe/action loop.
- `references/confirmations.md` before deciding whether an action needs user confirmation.

Read other references only when needed:

- `references/api.md` for method signatures, selectors, results, and MCP tools.
- `references/action-path-diagnostics.md` after an action or cell fails.
- `references/platform-diagnostics.md` for installation, readiness, Windows session, capture, or elevation problems.
- `references/rpa-generation.md` when producing a reusable Robot Framework draft.
- `references/development-practice.md` when developing or testing ADH itself.

## Initialize

Prefer the four MCP tools when they are available:

1. Call `start_session` once.
2. Call `run_python` with Python code. The cell already provides `computer`,
   `session`, and `emit`; do not reconnect or import an alternate automation library.
3. Reuse the returned `session_id` across related cells.
4. Call `reset_python` only to discard worker globals after a code-state problem.
5. Call `close_session` when the desktop task is complete.

If only the CLI is available, run `adh python`. Use `:quit` to leave the REPL.
For noninteractive work, run `adh python --code <code> --json` or
`adh python --file <path> --json`.

The CLI reuses one daemon-owned current session across separate invocations, so
globals and the worker remain available after a command or REPL exits. Inspect
it with `adh python session current`; use `session start`, `list`, `use`,
`reset`, and `close` for lifecycle control. Use `--session <id>` for parallel
tasks that must not share globals. Use `--ephemeral` only for a one-shot cell
that must close its worker immediately. `:quit` leaves the current session
alive; use `:close` or `adh python session close` to destroy it.

When shell access is available, inspect readiness before the first desktop
action with:

```powershell
adh dev doctor --json
```

Proceed only when `ready` is true. If it is false, follow `next_action`; do not
guess at repairs or bypass policy. In an MCP-only host, use `start_session` as
the readiness boundary. If it fails, report the structured error and recovery;
do not invent a shell, alternate automation path, or repair.

## Core workflow

Always observe before acting. Emit the whole observation to inspect its tree;
the emit projection omits `elements` and tells you how to request matches:

```python
window = computer.get_window(app="Notepad")
state = computer.observe(window, include_screenshot=True, include_tree=True)
emit(state)
```

Stop and inspect the returned tree. If one index is sufficient, use it directly
in the next cell without emitting any element metadata:

```python
editor = state.element(42)  # Replace 42 with the current tree index.
computer.click(window, element=editor)
computer.type_text(window, "hello from ADH", element=editor)
state = computer.observe(window, include_screenshot=True, include_tree=True)
emit(state)
```

`emit(...)` is the only cell result channel. A final Python expression is
executed but its value is discarded. Explicitly emit every value needed by the
next step.

Whole-observation output is tree-first: it includes the tree and identity but no
`elements`. When the tree is not enough, filter `state.elements` by a
task-specific index, role, name, or value and emit only matching fields. Do not
emit all elements, use a broad role-only filter, or mechanically return the
first N controls. Windows uses the role `textbox`, not `edit`. Use `print` only
for bounded diagnostics, never as a result channel.

Use `state.find(...)` when a semantic selector identifies exactly one element.
Use `state.element(index)` only with an index from the current observation.
Never pass a bare `element_index` to an action. Element references are snapshot
scoped; after navigation, mutation, failure, timeout, reset, or process restart,
observe again before reusing a target.

Prefer element targets. Use screenshot-relative points only when the tree lacks
a usable element. Coordinates start at `(0, 0)` in the current window capture,
not at the desktop origin.

Tree indexes are sufficient for `click`, element-targeted `type_text`, and
element-targeted `scroll` through `state.element(index)`. If a secondary action
is needed, first filter and emit that element's `actions`; never infer an action
label from the tree. `perform_secondary` is unavailable in the current Windows
alpha.

## Execution boundaries

Treat each `computer.*` call as a real desktop side effect. Follow the host
agent's confirmation policy before sending, purchasing, deleting, publishing,
or changing external state. ADH v1 enforces allow/deny policy but does not pause
to collect approval on the agent's behalf.

Python cells are trusted, full Python. File, network, subprocess, import, and
`ctypes` operations are governed by the agent host and OS, not by ADH desktop
policy, and are not guaranteed to appear in the ADH action log.

If a cell reports `partial_effects=true`, never rerun the whole cell blindly.
Observe the current UI, determine which actions completed, and continue from the
actual state.
