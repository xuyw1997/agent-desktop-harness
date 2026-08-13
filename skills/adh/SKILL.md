---
name: adh
description: Control real Windows desktop applications with the ADH trusted-Python Computer SDK over eight MCP tools or the ADH CLI. Use to discover, launch, or focus apps; observe windows or displays; click, hover, type, set values, press window or global keys, scroll, drag windows or desktop overlays, or verify UI state; diagnose ADH readiness; or author and debug a reusable RPA workflow.
---

# ADH Computer Use

Use ADH through its Python code-first surface. Do not call the native driver, named pipes, internal action paths, or another desktop automation library.

Prefer the host shell, filesystem/network APIs, or ordinary code whenever they can complete the requested step without manipulating visible desktop state. Use ADH only for steps that require the actual user-session UI, such as observing screen pixels or accessibility state, focusing a window, clicking, hovering, typing, dragging, or operating a system overlay. In a mixed workflow, keep preparation, file access, clipboard reads, parsing, and other non-UI work in shell or code, and cross into ADH only at the visible-UI boundary. Do not replace an explicitly requested real-application interaction with a hidden shell implementation.

## Read first

Before controlling an app, read `references/basic-workflows.md` for the required observe/action loop.

Read only the reference needed for the current task:

- `references/api.md` for method signatures, selectors, result transport, MCP lifecycle, or CLI-only execution.
- `references/robot-library-api.md` before authoring or debugging Robot source that imports `adh.robot.ADHLibrary`; use it as the complete public keyword/signature contract.
- `references/action-path-diagnostics.md` after an action, cell, selector, or partial-effects failure.
- `references/platform-diagnostics.md` when MCP tools are absent or ADH has an installation, readiness, session, capture, integrity, or elevation problem.
- `references/rpa-authoring.md` only when authoring or debugging reusable Robot Framework RPA source.
- `subskills/screenshot-text-extraction/SKILL.md` immediately when the request, app, or workflow requires extracting text from a visible image or screen pixels, including screenshot text, image/document previews, OCR, or Text Extractor. Read it before app discovery, app launch, dependency selection, or `init_rpa`; do not wait until the source image is already visible. This route applies to both interactive work and reusable Robot RPA authoring.

## Initialize

Prefer the eight host-managed MCP tools when they are available. Call `run_python` with Python code; each cell already provides `computer`, `session`, and `emit`. Omit `session_id` for sequential work so ADH creates or reuses the connection-default session. Use explicit `start_session` plus `session_id` only for isolation or parallel sessions. Use `reset_python` only to discard broken Python state, and call `close_session` when the desktop task is complete.

Use `emit(...)` for every value the agent must see; final-expression values are discarded. Emit compact, task-relevant projections rather than broad element or application dumps. Do not emit a whole Observation together with a filtered candidate projection. Oversized emitted JSON is returned as a bounded preview plus an ArtifactRef to the complete value; inspect that artifact only when the projection is insufficient.

## Execution boundaries

Use uncertainty, not individual SDK actions, as the boundary of a `run_python` cell. Keep deterministic branching, bounded retries or waits, filtering, sorting, and loops in the same cell while the next step can be decided from existing state. End the cell only when new model judgment, user confirmation, or final reporting is required.

Drive observation from possible UI state changes, not from completed steps. Reuse existing windows and observations while their evidence remains current, including after pure Python or data-processing errors that did not change the UI. Observe again only when an action or external event may have made the evidence stale, or when the next decision requires information not already available. Request a screenshot only when visual evidence is needed.

If the MCP tools are unavailable, read `references/platform-diagnostics.md` before using the CLI fallback. Do not route a desktop workflow through a shell CLI when host-managed ADH MCP tools are already loaded.

For reusable Robot Framework workflows, use `init_rpa`, `validate_rpa`, and `run_rpa` instead of invoking `adh rpa init/validate/run` through the shell. Read `references/rpa-authoring.md` before authoring or debugging the workflow.

For normal RPA authoring, do not inspect the `ADHLibrary` implementation source. Use `references/robot-library-api.md`, validation diagnostics, and run evidence. Read implementation source only when diagnosing a suspected library defect or a confirmed mismatch in the public contract, and never depend on private implementation details in delivered RPA source.

## Core loop

1. Discover or select the intended app/window using ADH identities.
2. Observe the window and inspect the returned screenshot/tree.
3. Resolve a semantic selector or a current snapshot-scoped element reference.
4. Perform a short, coherent action sequence.
5. Observe again when the action may have changed the UI and fresh evidence is needed to continue or verify success.

When an action can create a separate top-level window asynchronously, capture `list_windows()` ids before the action and call `get_window(..., exclude_ids=before_ids, timeout=..., interval=...)` afterward. Do not treat one empty immediate enumeration as proof that the window did not open, and do not use a fixed sleep as the readiness condition. Focus and observe the returned window to verify its content marker before acting in it.

Launching, attaching to, or switching to any GUI app does not prove that a returned window is the intended target or that it is foreground. Retain a compact window inventory before launch when applicable, enumerate again after launch or selection, and identify the target from expected app, title, pid, and new-window evidence; never trust `launched.windows[0]` by position alone. Call `focus_window(target)`, then observe it with both screenshot and tree and verify the expected app/content marker. Detect and dismiss any authorized modal, dialog, overlay, popup, or first-run surface that obscures the target, then re-enumerate, refocus, and observe again. Do not click, type, send global shortcuts, begin a semantic wait, or close a window until this foreground gate has passed. This is a general rule for every desktop application, not a browser-only rule.

Before dismissing an obstruction, classify it as either a separate `WindowRef` or an in-window overlay; never use one generic dismiss selector for both classes. For an in-window overlay, identify its unique container first and search only that container's descendants. Never dismiss from a broad candidate list or solely from the label `Close` / `关闭`; prove the control belongs to the intended popup or overlay, then verify both that the obstruction disappeared and that the target window still exists with its expected content. Follow the complete selector rules and examples in `references/basic-workflows.md` under **Popup and overlay selector safety**.

For a reusable workflow, establish one execution-environment contract before exploration and keep it unchanged through debugging and final execution. The contract includes the canonical application identity, account/profile/session, opened resource or target, relevant configuration, display/window context, verifiable initial UI state, and cleanup strategy. Do not silently substitute an equivalent application or environment. Before every debug or final run, enumerate candidate windows, focus and observe a reused target, and verify the resource, content marker, and relevant configuration. If that state cannot be proved, use ADH to open and own a new target window or stop and repair the precondition. Launch visible GUI applications through ADH; reserve shell or Robot Process steps for clipboard reads, file access, transformation, and other work that does not depend on visible desktop state. Record persistent settings before changing them, restore only settings changed by the RPA, and close only resources the RPA created or explicitly owns. If any contract field changes, treat prior selectors, geometry, timing, state evidence, and successful probes as invalid and repeat the smallest end-to-end vertical slice in the new environment before continuing.

Interactive `run_python` exploration is provisional evidence, not proof that reusable Robot source works. The first `run_rpa` must select exactly one smallest agent-authored Robot Task that completes one input-to-verifiable-output business loop; a narrow tag may further filter that Task but cannot replace the single-Task gate. Before that slice passes, do not add batching, pagination, broad recovery, final submission, or full happy-path orchestration. Split independently verifiable stages into separate Tasks or tags; choose business-appropriate names yourself. `init_rpa` creates only a neutral workspace. Run the complete workflow only after every prerequisite slice passes in Robot.

For a system overlay without a stable `WindowRef`, read `references/api.md` and use display discovery, `observe_desktop`, `press_global_key`, and `drag_desktop`. Keep all pointer coordinates bound to the selected display screenshot; do not calculate Windows virtual-screen or DPI-adjusted coordinates yourself.

After every global shortcut or desktop drag, call `list_windows()` again before deciding that the overlay has no window. An overlay can begin as a desktop-only surface and later expose a stable `WindowRef` and UIA controls. When it does, observe that window and prefer its semantic controls over further coordinates.

For keyboard input, `key` is one named key or one `+`-delimited chord, while `keys` is an ordered sequence of independent key/text tokens. Use `key="CTRL+L"`, never `keys=["CTRL", "L"]`, when the keys must be held together. A plus or minus key inside a chord must use the named tokens `PLUS`, `MINUS`, `NUMPAD_ADD`, or `NUMPAD_SUBTRACT`; `key="CTRL++"` is invalid.

On failure, timeout, or `partial_effects=true`, investigate before retrying or changing code: read `status`, `partial_effects`, and `completed_action_count`; inspect the unchanged events in `diagnostics.event_excerpt`; open only the referenced `diagnostics.artifacts` relevant to the question; then, if the bounded slice is insufficient, page only the relevant JSONL events from `diagnostics.log_ref` with `read_log_events` when that MCP tool is available. A new `run_python` Observation describes the current desktop and cannot replace the failure-time Observation or Artifact. Only after preserving those facts should you observe the current desktop, form one smallest testable hypothesis, and change only the source directly related to it. Do not change selector, zoom, navigation, retry, and click path together before another full run. If the same stage makes no material progress twice, stop full reruns and isolate it with a smaller Task/tag, an Observation fixture, or a pure-helper unit test. Decide whether failures are equivalent from their original events, failed keywords, and evidence; ADH provides no automatic failure signature. Read `references/action-path-diagnostics.md`, and continue only the unfinished work. Inspect Doctor/driver/worker/crash evidence only when the observed error concerns runtime, driver, worker, installation, or crash behavior.

Retry only bounded, side-effect-free state probes. In Robot source, `Wait Until Keyword Succeeds` may wrap a narrowly scoped observation/assertion, never a click, refresh, navigation, submission, file write, or other side effect. If `Run Keyword And Ignore Error` is used and the stage ultimately fails, preserve the original `${message}` and stage in the final failure. Do not flatten distinct underlying errors into one generic message. Every recovery action needs an independent postcondition; completion of a refresh, focus change, or window switch is not proof of recovery. After `partial_effects=true`, reconcile actual state and run only unfinished work.

`stale_element` establishes only that the referenced snapshot element is no longer safe to use; it does not establish why the UI changed or require one particular recovery action. Never reuse that `ElementRef`. Use the event chain, referenced evidence, and a current observation to choose the smallest appropriate next step, and verify the resulting state independently.

## Boundaries

Treat every `computer.*` action as a real desktop side effect. ADH does not wait for approval itself; apply the host agent's confirmation policy before a `run_python` or CLI cell that commits external state. A clear user request may already authorize the exact action, target, and values when host policy permits; do not ask redundantly. Otherwise confirm immediately before sending or publishing content, purchasing or transferring value, accepting terms, deleting or overwriting data, changing permissions, security, accounts, or credentials, or submitting sensitive personal, company, authentication, or payment data.

Observation, discovery, and navigation that do not commit state can normally proceed without confirmation. Scope approval to the pending action and its meaningful parameters; do not reuse it for another target, recipient, amount, file, or value. Re-observe after approval if the UI may have changed. If the user declines or confirmation is unavailable, stop before the consequential action.

Never use raw input injection, file or network access, subprocesses, imports, `ctypes`, or another automation path to perform or conceal a desktop side effect or bypass ADH policy, recovery, logging, or host confirmation requirements.
