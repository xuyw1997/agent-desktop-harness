# ADH Windows Dispatch、Foreground 与坐标设计

日期：2026-07-09

本文定义 Windows action dispatch 的产品 contract 和工程规则。它补齐 `agent-computer-use-windows-platform-design.md` 中 action path 表过于底层的问题，重点说明：

- background-first / foreground fallback 的边界
- action rung 选择顺序
- silent-drop 矩阵
- Windows 坐标空间
- dispatch 日志字段

Agent 默认通过 Python cell 调用 `computer.*`，但 cell 只负责控制流。本文的 dispatch contract 对 cell 内每一个动作独立生效；循环和批量编排不能跳过 action rung、foreground guard、verification 或日志。

## 1. 核心结论

Windows 默认采用 background-first automatic fallback：

```text
默认 auto
  → 先尝试 background / semantic / HWND action
  → 记录所有 attempted_paths 和 rejected_paths
  → 如果 background 不可用、疑似 no-op 或验证失败
  → 自动尝试 foreground rung

foreground fallback
  → foreground swap 必须验证成功
  → 失败则 abort，不发送输入
  → 成功后把真实 action_path 写入 event log
```

这放弃严格 no-foreground contract。工程目标不是避免 foreground，而是避免“无日志、无验证、无说明”的隐式 foreground。只要 foreground fallback 发生，内部 `DispatchResult` 和 event log 必须明确记录：

```text
delivery_mode=auto
fallback_used=true
attempted_paths=[...]
action_path=<最终真实路径>
foreground.changed=true
```

如果调用方明确要求 `delivery_mode=background`，driver 才禁止 foreground fallback，并在 background 不可用时返回 `background_unavailable`。

## 2. Public 参数

Python `computer.*` 和 Robot 高层 action 使用同一组参数；CLI 通过 Python cell 调用同一 API，不提供单动作参数层：

```json
{
  "target": {
    "snapshot_id": "snap_001",
    "element_index": 12
  },
  "delivery_mode": "auto"
}
```

`delivery_mode`：

```text
auto        默认。先尝试 background，失败/疑似 no-op/验证失败时自动尝试 foreground。
background  只允许不改变用户前台状态的路径。失败时返回 background_unavailable。
foreground  直接使用 foreground rung。可使用 SetForegroundWindow + SendInput，但必须验证。
```

具体 action path 完全由 driver 按 target、delivery、policy 和验证结果自动选择。public API 不接受 path hint；真实 attempted/rejected/final path 只进入 canonical event log。

Python 示例：

```python
computer.click(
    window,
    element=state.element(12),
    delivery="auto",
)
```

一段 cell 可以包含多个 action，但每个 action 产生独立 dispatch result。中途失败时已完成动作不会回滚；cell response 必须报告 partial effects，并要求 agent 重新 observe 后再决定是否继续。

## 3. Action rung

Windows 不把“点击”实现成单一路径，而是按 rung 选择：

```text
semantic element action
  → UIA Invoke / Toggle / SelectionItem / ExpandCollapse / WindowPattern

structured value action
  → UIA ValuePattern / TextPattern / RangeValuePattern

background HWND action
  → PostMessage / SendMessage to child HWND

background synthetic pointer
  → synthetic pen/touch when target class is known to accept it

foreground input
  → SetForegroundWindow / AttachThreadInput / foreground verification
  → SendInput mouse / keyboard / wheel
```

默认 ladder：

```text
element_index target
  → validate snapshot
  → resolve UIA/MSAA element
  → try semantic UIA pattern
  → if semantic path unavailable, consider background HWND path
  → if known silent drop and delivery_mode=auto, try foreground
  → if verification fails and delivery_mode=auto, try foreground
  → if foreground succeeds, return foreground action_path
  → if delivery_mode=background, return background_unavailable
```

坐标 target：

```text
x,y target
  → interpret as window-local screenshot pixels
  → map to HWND client / screen coordinates
  → UIA hit-test first
  → try background HWND/synthetic pointer if safe
  → if known silent drop and delivery_mode=auto, try foreground
  → if delivery_mode=foreground, skip background and use foreground
  → if delivery_mode=background, return background_unavailable
```

## 4. Click 规则

```text
target has UIA InvokePattern
  → windows.uia.invoke

target has UIA TogglePattern
  → windows.uia.toggle

target has UIA SelectionItemPattern
  → windows.uia.selection_item

target has HWND child and SilentDropMatrix allows mouse click
  → windows.win32.post_message

target supports background synthetic pointer
  → windows.win32.synthetic_pointer

target requires foreground and delivery_mode=auto
  → windows.win32.set_foreground
  → verify foreground HWND
  → windows.send_input.foreground_mouse

target requires foreground and delivery_mode=background
  → fail code=background_unavailable
  → fallback_available=foreground

delivery_mode=foreground
  → windows.win32.set_foreground
  → verify foreground HWND
  → windows.send_input.foreground_mouse
```

前台验证失败必须 abort：

```json
{
  "ok": false,
  "code": "foreground_swap_failed",
  "next_action": "run_target_at_same_integrity",
  "input_sent": false
}
```

## 5. Text input 规则

```text
target supports UIA ValuePattern and is not secure
  → windows.uia.value_pattern

target supports TextPattern document range editing
  → windows.uia.text_pattern

target has editable child HWND and SilentDropMatrix allows WM_CHAR
  → windows.win32.post_message

long text or IME-sensitive text requires clipboard fallback
  → windows.clipboard.paste
  → must log clipboard hash save/restore

target requires real keyboard queue
  → if delivery_mode=auto, foreground verification then windows.send_input.foreground_keyboard
  → if delivery_mode=background, background_unavailable

delivery_mode=foreground
  → foreground verification
  → windows.send_input.foreground_keyboard
```

Secure fields:

- 不写明文日志。
- 默认不使用 clipboard fallback。
- 若目标属于 credential-sensitive denylist，直接 policy denied。

## 6. Silent-drop 矩阵

Windows 第一版必须维护显式 `SilentDropMatrix`。它的职责不是保证覆盖所有应用，而是阻止系统把“可能没有效果”的 background 路径伪装成成功。

初始矩阵：

| Target / framework | mouse click | text input | key combo | scroll | 默认处理 |
|---|---|---|---|---|---|
| WinUI3 / UWP button | UIA Invoke | UIA ValuePattern when available | foreground often required | UIA ScrollPattern when available | semantic first |
| Notepad classic edit | PostMessage or ValuePattern | ValuePattern / WM_CHAR | foreground for global shortcuts | wheel ok if focused | S0/S1 baseline |
| Chromium / Edge / WebView2 | background mouse often drops | DOM/CDP not in M0-M4, UIA limited | often drops | often drops | semantic if exposed, otherwise foreground fallback in auto |
| Electron | same as Chromium for web surface | UIA may expose native fields | often drops | often drops | semantic if exposed, otherwise foreground fallback in auto |
| WPF | mouse may be ignored by input manager | ValuePattern often works | foreground for accelerators | mixed | prefer UIA |
| GTK / LibreOffice | button PostMessage unreliable | text mixed | accelerators require real key state | mixed | avoid pretending background success |
| Console / Windows Terminal | UIA text is read-only-ish | foreground keyboard usually required | foreground | foreground | foreground fallback in auto, unless policy denies terminal automation |
| Elevated target | blocked from medium ADH | blocked | blocked | blocked | `run_target_at_same_integrity` or `restart_adh_as_admin` |
| Secure desktop / UAC | blocked | blocked | blocked | blocked | out of scope |

`delivery_mode=background` 时的内部 `DispatchResult` / event log 示例；public Python API 抛 `ADHActionError(background_unavailable)`：

```json
{
  "ok": false,
  "code": "background_unavailable",
  "target_class": "Chrome_WidgetWin_1",
  "event_kind": "mouse_click",
  "attempted_paths": ["windows.uia.invoke"],
  "rejected_paths": [
    {
      "path": "windows.win32.post_message",
      "reason": "known_silent_drop"
    }
  ],
  "escalation": {
    "recommended": "foreground",
    "reason": "Chromium web surface does not accept reliable background mouse injection in M0-M4."
  }
}
```

`delivery_mode=auto` 时同类场景不应停在 `background_unavailable`，而应继续尝试 foreground，并把最终路径写入内部 `DispatchResult` / event log：

```json
{
  "ok": true,
  "delivery_mode": "auto",
  "fallback_used": true,
  "attempted_paths": [
    "windows.uia.invoke",
    "windows.win32.post_message",
    "windows.send_input.foreground_mouse"
  ],
  "rejected_paths": [
    {
      "path": "windows.win32.post_message",
      "reason": "known_silent_drop"
    }
  ],
  "action_path": "windows.send_input.foreground_mouse",
  "foreground": {
    "changed": true,
    "verified": true
  },
  "result": {
    "status": "ok",
    "effect": "confirmed"
  }
}
```

## 7. Foreground guard

Foreground rung 必须包含：

```text
1. Record foreground_before HWND / pid / title.
2. Deny if target is ADH host, agent host security/modal dialog, or sensitive window.
3. Check ADH integrity vs target integrity.
4. Restore minimized target if needed.
5. Try SetForegroundWindow.
6. If blocked, try AttachThreadInput path.
7. Read GetForegroundWindow.
8. Abort if foreground_after != target top-level HWND.
9. SendInput.
10. Verify post action.
11. Optionally restore previous foreground only when policy allows and restoration is safe.
```

禁止行为：

- 前台切换失败后继续 SendInput。
- 把输入发给当前前台窗口并标记成功。
- 在 `delivery_mode=background` 模式中调用 foreground guard。
- 对 agent host security/modal dialogs 做 foreground takeover。

## 8. Windows 坐标空间

Windows 必须显式标注坐标空间：

```text
screenshot_window_pixel
  public canonical coordinate space。WGC/PrintWindow 返回图像内的实际像素坐标；原点为当前截图左上角，宽高与 screenshot artifact 的 pixel dimensions 完全一致。

window_rect_physical
  DWM extended frame bounds in physical pixels.

client_logical
  Internal only. HWND client area coordinates after DPI virtualization.

screen_physical
  Internal only. Virtual screen coordinates in physical pixels.

sendinput_normalized
  SendInput absolute mouse coordinate normalized to 0..65535.

uia_bounds
  Internal only. UIA BoundingRectangle, usually physical-ish screen coordinates but must be probed.
```

agent、Python SDK 和 Robot 只读写 `screenshot_window_pixel`；CLI 通过 Python SDK 间接使用它。其余坐标空间以及 DPI scale 只是 capture metadata、driver conversion 和 action log 字段，不能作为第二套 public action 参数。

capture 输出必须包含：

```json
{
  "coordinates": {
    "virtual_screen_origin": {"x": -1920, "y": 0},
    "window_rect_physical": {"x": 120, "y": 80, "w": 1512, "h": 982},
    "client_origin_physical": {"x": 128, "y": 112},
    "monitor_dpi": 144,
    "logical_to_physical": 1.5,
    "input_coordinate_space": "client_logical"
  }
}
```

Action log 必须记录从 agent target 到 dispatch target 的转换：

```json
{
  "coordinate_mapping": {
    "source": "screenshot_window_pixel",
    "source_point": {"x": 320, "y": 210},
    "target": "client_logical",
    "target_point": {"x": 213, "y": 140},
    "dpi": 144,
    "scale_factor": 1.5
  }
}
```

## 9. Dispatch 日志

每个 Windows action log 至少记录：

```json
{
  "platform": "windows",
  "actor": "agent_python",
  "entry_adapter": "cli",
  "execution_mode": "python_cell",
  "cell_id": "cell_0042",
  "source_span": {"start_line": 2, "end_line": 2},
  "control_context": [
    {"kind": "for", "loop_id": "loop_1", "iteration": 3, "bound": 8}
  ],
  "tool": "click",
  "semantic_action": "click",
  "delivery_mode": "auto",
  "action_path": "windows.send_input.foreground_mouse",
  "target": {
    "snapshot_id": "snap_001",
    "element_index": 12,
    "control_type": "Button",
    "automation_id": "OKButton",
    "runtime_id_hash": "rt_abc",
    "hwnd": "0x00012345",
    "class_name": "Button"
  },
  "stale_check": {
    "status": "fresh",
    "relocated": false
  },
  "security_state": {
    "adh_integrity": "medium",
    "target_integrity": "medium",
    "uipi_allowed": true,
    "uiaccess": false
  },
  "foreground": {
    "before_hwnd": "0x00011111",
    "after_hwnd": "0x00012345",
    "changed": true,
    "verified": true
  },
  "dispatch": {
    "attempted_paths": ["windows.uia.invoke", "windows.send_input.foreground_mouse"],
    "rejected_paths": [
      {
        "path": "windows.uia.invoke",
        "reason": "verification_failed"
      }
    ],
    "fallback_used": true,
    "fallback_from": "background",
    "fallback_to": "foreground"
  },
  "result": {
    "status": "ok",
    "effect": "confirmed",
    "verification": "post_observe_changed"
  }
}
```

public action failure 只使用 API Reference 的标准错误码：

```text
stale_element
unknown_element_index
background_unavailable
foreground_swap_failed
permission_denied
policy_denied
unsupported_action
action_failed
verification_failed
```

内部 dispatch reason 可以继续记录 `uipi_blocked`、`suspected_noop`、`dispatch_error`，但它们不是 public error code，必须分别投影为：

```text
uipi_blocked    → permission_denied, details.reason="uipi_blocked"
suspected_noop  → verification_failed, details.reason="suspected_noop"
dispatch_error  → action_failed, details.reason="dispatch_error"
```

## 10. 和平台 action path 的关系

`agent-computer-use-windows-platform-design.md` 维护 action path 名称表。本文维护 action path 的选择 contract。

新增 path 名称若进入实现，需要同步更新平台文档：

```text
windows.uia.toggle
windows.uia.expand_collapse
windows.win32.synthetic_pointer
windows.clipboard.paste
windows.send_input.foreground_mouse
windows.send_input.foreground_keyboard
```

第一版可以先把这些作为候选 path，不要求全部实现；但日志 schema 必须能表达 rejected path 和 escalation。
