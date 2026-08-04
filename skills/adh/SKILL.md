---
name: adh
description: Control real Windows desktop applications with the ADH trusted-Python Computer SDK over seven MCP tools or the ADH CLI. Use to discover, launch, or focus apps; observe windows or displays; click, type, set values, press window or global keys, scroll, drag windows or desktop overlays, or verify UI state; diagnose ADH readiness; or author and debug a reusable RPA workflow.
---

# ADH Computer Use

Use ADH through its Python code-first surface. Do not call the native driver, named pipes, internal action paths, or another desktop automation library.

## Read first

Before controlling an app, read `references/basic-workflows.md` for the required observe/action loop.

Read only the reference needed for the current task:

- `references/api.md` for method signatures, selectors, result transport, MCP lifecycle, or CLI-only execution.
- `references/action-path-diagnostics.md` after an action, cell, selector, or partial-effects failure.
- `references/platform-diagnostics.md` when MCP tools are absent or ADH has an installation, readiness, session, capture, integrity, or elevation problem.
- `references/rpa-authoring.md` only when authoring or debugging reusable Robot Framework RPA source.
- `subskills/screenshot-text-extraction/SKILL.md` immediately when the request, app, or workflow requires extracting text from a visible image or screen pixels, including screenshot text, image/document previews, OCR, or Text Extractor. Read it before app discovery, app launch, dependency selection, or `init_rpa`; do not wait until the source image is already visible. This route applies to both interactive work and reusable Robot RPA authoring.

## Initialize

Prefer the seven host-managed MCP tools when they are available. Call `run_python` with Python code; each cell already provides `computer`, `session`, and `emit`. Omit `session_id` for sequential work so ADH creates or reuses the connection-default session. Use explicit `start_session` plus `session_id` only for isolation or parallel sessions. Use `reset_python` only to discard broken Python state, and call `close_session` when the desktop task is complete.

Use `emit(...)` for every value the agent must see; final-expression values are discarded. Emit compact, task-relevant projections rather than broad element or application dumps.

## Execution boundaries

Use uncertainty, not individual SDK actions, as the boundary of a `run_python` cell. Keep deterministic branching, bounded retries or waits, filtering, sorting, and loops in the same cell while the next step can be decided from existing state. End the cell only when new model judgment, user confirmation, or final reporting is required.

Drive observation from possible UI state changes, not from completed steps. Reuse existing windows and observations while their evidence remains current, including after pure Python or data-processing errors that did not change the UI. Observe again only when an action or external event may have made the evidence stale, or when the next decision requires information not already available. Request a screenshot only when visual evidence is needed.

If the MCP tools are unavailable, read `references/platform-diagnostics.md` before using the CLI fallback. Do not route a desktop workflow through a shell CLI when host-managed ADH MCP tools are already loaded.

For reusable Robot Framework workflows, use `init_rpa`, `validate_rpa`, and `run_rpa` instead of invoking `adh rpa init/validate/run` through the shell. Read `references/rpa-authoring.md` before authoring or debugging the workflow.

## Core loop

1. Discover or select the intended app/window using ADH identities.
2. Observe the window and inspect the returned screenshot/tree.
3. Resolve a semantic selector or a current snapshot-scoped element reference.
4. Perform a short, coherent action sequence.
5. Observe again when the action may have changed the UI and fresh evidence is needed to continue or verify success.

Launching, attaching to, or switching to any GUI app does not prove that a returned window is the intended target or that it is foreground. Retain a compact window inventory before launch when applicable, enumerate again after launch or selection, and identify the target from expected app, title, pid, and new-window evidence; never trust `launched.windows[0]` by position alone. Call `focus_window(target)`, then observe it with both screenshot and tree and verify the expected app/content marker. Detect and dismiss any authorized modal, dialog, overlay, popup, or first-run surface that obscures the target, then re-enumerate, refocus, and observe again. Do not click, type, send global shortcuts, begin a semantic wait, or close a window until this foreground gate has passed. This is a general rule for every desktop application, not a browser-only rule.

For a reusable workflow, establish one execution-environment contract before exploration and keep it unchanged through debugging and final execution. The contract includes the canonical application identity, account/profile/session, opened resource or target, relevant configuration, and display/window context. Do not silently substitute an equivalent application or environment. If any contract field changes, treat prior selectors, geometry, timing, state evidence, and successful probes as invalid and repeat the smallest end-to-end vertical slice in the new environment before continuing.

For a system overlay without a stable `WindowRef`, read `references/api.md` and use display discovery, `observe_desktop`, `press_global_key`, and `drag_desktop`. Keep all pointer coordinates bound to the selected display screenshot; do not calculate Windows virtual-screen or DPI-adjusted coordinates yourself.

After every global shortcut or desktop drag, call `list_windows()` again before deciding that the overlay has no window. An overlay can begin as a desktop-only surface and later expose a stable `WindowRef` and UIA controls. When it does, observe that window and prefer its semantic controls over further coordinates.

For keyboard input, `key` is one named key or one `+`-delimited chord, while `keys` is an ordered sequence of independent key/text tokens. Use `key="CTRL+L"`, never `keys=["CTRL", "L"]`, when the keys must be held together. A plus or minus key inside a chord must use the named tokens `PLUS`, `MINUS`, `NUMPAD_ADD`, or `NUMPAD_SUBTRACT`; `key="CTRL++"` is invalid.

On failure, timeout, or `partial_effects=true`, inspect the returned `diagnostics.event_excerpt` before retrying or changing code. Treat that canonical event chain as the execution fact source; screenshots, trees, observations, stdout/stderr, and Robot output are supporting artifacts only when referenced by `diagnostics.artifacts`. Do not fan out across report files or raw process logs by default. If the events show that the UI may have changed, observe its actual current state; otherwise reuse the referenced evidence. Read `references/action-path-diagnostics.md`, and continue only the unfinished work. Inspect Doctor/driver/worker/crash evidence only when the returned error class indicates a runtime, driver, worker, installation, or crash problem.

For a transient control that returns `stale_element`, do not repeatedly retry the same semantic action. Focus the target window, re-observe once with a screenshot, choose the point from that fresh window-screenshot coordinate space, and use an observation-guarded point click with a short maximum age and `verify="none"`. Verify the resulting state separately. Never reuse a point after the window, display, foreground app, or overlay may have changed.

## Boundaries

Treat every `computer.*` action as a real desktop side effect. ADH does not wait for approval itself; apply the host agent's confirmation policy before a `run_python` or CLI cell that commits external state. A clear user request may already authorize the exact action, target, and values when host policy permits; do not ask redundantly. Otherwise confirm immediately before sending or publishing content, purchasing or transferring value, accepting terms, deleting or overwriting data, changing permissions, security, accounts, or credentials, or submitting sensitive personal, company, authentication, or payment data.

Observation, discovery, and navigation that do not commit state can normally proceed without confirmation. Scope approval to the pending action and its meaningful parameters; do not reuse it for another target, recipient, amount, file, or value. Re-observe after approval if the UI may have changed. If the user declines or confirmation is unavailable, stop before the consequential action.

Never use raw input injection, file or network access, subprocesses, imports, `ctypes`, or another automation path to perform or conceal a desktop side effect or bypass ADH policy, recovery, logging, or host confirmation requirements.
