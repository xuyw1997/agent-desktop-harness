# CUA / cua-driver Windows 与 macOS 差异梳理

调研日期：2026-07-03  
仓库：`research/windows-computer-use-repos/cua`  
当前提交：`73fe822 feat(cua-driver/macos): implement page click_element + fix Chromium window targeting (#2082)`

> 说明：已在既有克隆目录执行 `git pull --ff-only`，从 `c898d7b` 更新到 `73fe822`。本次分析基于源码与文档阅读，未在 Windows / macOS 双平台实际跑完整端到端流程。

## 一个重要变化

这次更新后，`libs/cua-driver/swift` 整个旧 Swift driver 被删除，当前 `cua-driver` 主线集中到：

```text
libs/cua-driver/rust/
  crates/platform-macos
  crates/platform-windows
  crates/platform-linux
  crates/cua-driver-core
```

所以现在比较 Windows / macOS，主要是在 Rust driver 里的两个平台 crate 之间比较，而不是 Swift macOS driver vs Rust Windows driver。

## 总体判断

CUA 和 ClawdCursor 的共同点是：**上层工具语义统一，底层平台实现分裂**。

但 CUA 的风格更强硬：它不是单纯提供“可跨平台点击/输入”的接口，而是把 **no-foreground contract** 当成产品核心。

```text
共同上层语义:
  launch_app
  list_windows
  get_window_state
  click / double_click / right_click
  type_text / press_key / hotkey
  scroll / drag
  set_value
  page
  bring_to_front

共同行动模型:
  先 get_window_state
  默认 element ax action
  失败才 element px action
  仍失败才 foreground

底层差异:
  macOS: AX + CGEvent/SkyLight + ScreenCaptureKit + LaunchServices/TCC
  Windows: UIA/MSAA + PostMessage + synthetic pen/touch + SendInput + HWND/UWP/UIAccess
```

一句话：**CUA 统一的是“action rung / dispatch mode / verification contract”，不是统一 AX 和 UIA 本身。**

## 一张对照表

| 维度 | Windows | macOS | CUA 的统一方式 |
|---|---|---|---|
| Accessibility | UIA / MSAA，元素缓存，UIA pattern，UWP/WinUI3 特殊处理 | AX tree，`AXUIElementPerformAction`，AX role/subrole/value | 都归一成 `elements[]`、`element_index`、`element_token` |
| 截图 | 窗口截图，DWM/PrintWindow/WGC 等 Windows capture 路线 | ScreenCaptureKit / CGWindow capture | `get_window_state` 默认同时返回 tree + screenshot |
| action rung | UIA Invoke / PostMessage / synthetic pointer / SendInput | AX action / CGEvent-to-pid / SkyLight / foreground assist | 上层统一为 `element_index` vs `x,y` |
| dispatch mode | `delivery_mode:"background"` 默认；失败返回 `background_unavailable`；`foreground` 用 SetForegroundWindow + SendInput | `delivery_mode:"background"` 默认；CGEvent/SkyLight 发给 pid；`foreground` 用 foreground assist | 字段名和升级语义一致，底层不同 |
| no-foreground | 默认绝不 raise/restack/activate；旧 `auto` 已移除 | 默认不改变 frontmost app，不用 `open` / `osascript activate` | 以 contract 约束工具使用 |
| App launch | `launch_app` 用 SW_SHOWNOACTIVATE、AppX/UWP 路径、AUMID/path/url，避免 Start-Process/Explorer 激活 | `launch_app` 用安全 LaunchServices 路线 + FocusRestoreGuard，避免 `open` 激活 | “open app” 语义统一，平台启动机制分裂 |
| 前台升级 | 显式 `bring_to_front` / `delivery_mode:"foreground"`；还要检查 foreground swap 是否真的成功 | 显式前台 assist；平时禁止 `open -a` / activate | 只有用户/agent 明确选择 foreground rung 才允许 |
| 浏览器/网页 | UIA 可读部分文本；CDP/`page` 工具用于 DOM/JS；Chromium PostMessage 常 silent-drop | AX 可读部分结构；SkyLight/Chromium 事件 stamp；`page` 工具用于 DOM/JS | `page` 作为跨平台 web 后端 |
| 坐标 | window-local screenshot pixels → bitmap/DWM/screen coords/HWND client coords | window-local screenshot pixels → Retina/ScreenCaptureKit/CGWindow/SkyLight coords | agent 只传截图坐标，driver 内部换算 |
| 权限 | UIAccess/UIPI/foreground lock 是主要边界 | TCC Accessibility / Screen Recording 是主要边界 | `doctor` / `check_permissions` 暴露状态 |

## 共同上层语义：不是 capture mode，而是 action rung

CUA 最新文档反复强调：**perception 不再分 ax / vision / som mode**。

`get_window_state(pid, window_id)` 默认返回：

- accessibility tree
- structured `elements[]`
- markdown tree
- screenshot

`capture_mode` 仍被 schema 接受，但已 deprecated/ignored。真正的选择发生在 **action call**：

```text
element ax action:
  click({ pid, window_id, element_index })
  type_text({ pid, window_id, element_index, text })

element px action:
  click({ pid, window_id, x, y })
  type_text({ pid, window_id, x, y, text })
```

也就是：

```text
element_index / element_token → accessibility rung
x,y                         → pixel rung
delivery_mode               → background or foreground dispatch
```

这套语义在 Windows 和 macOS 上相同，但底层完全不同。

## element_index / element_token 如何统一 AX 与 UIA

CUA 要求每次动作前都调用：

```json
get_window_state({ "pid": 1234, "window_id": 5678 })
```

返回的 structured elements 会包含：

```json
{
  "element_index": 12,
  "element_token": "s7a3f:12",
  "role": "button",
  "label": "Save",
  "value": null,
  "frame": { "x": 40, "y": 80, "w": 90, "h": 32 }
}
```

在 macOS，这背后是 AX node；在 Windows，这背后是 UIA/MSAA node。上层并不暴露 `AXUIElementRef` 或 `IUIAutomationElement`，而暴露 snapshot-local 的 `element_index` 和 opaque 的 `element_token`。

这就是它统一底层 tree 的方式：

```text
AX/UIA/MSAA/AT-SPI native element
        ↓
per-window snapshot cache
        ↓
element_index / element_token
        ↓
click / type_text / set_value / press_key
```

`element_index` 是短句柄，但容易 stale；`element_token` 是更明确的 per-snapshot opaque handle，stale 时会返回显式错误，要求重新 snapshot。

## Windows 后端路线

核心文件：

- `libs/cua-driver/rust/crates/platform-windows/src/tools/impl_.rs`
- `libs/cua-driver/rust/crates/platform-windows/src/input/delivery.rs`
- `libs/cua-driver/rust/crates/platform-windows/src/input/mouse.rs`
- `libs/cua-driver/rust/crates/platform-windows/src/input/keyboard.rs`
- `libs/cua-driver/rust/crates/platform-windows/src/input/inject.rs`
- `libs/cua-driver/rust/crates/platform-windows/src/uia/*`
- `libs/cua-driver/rust/Skills/cua-driver/WINDOWS.md`

### 1. Windows 的 background 不等于“试试看不行就偷偷前台”

最新 Windows 文档明确移除了旧的 Windows-only `auto` 模式。

现在只有：

```text
delivery_mode:"background"  // 默认
delivery_mode:"foreground"  // 显式升级
```

Windows `background` 的承诺是：

- 不 front
- 不 raise
- 不 restack
- 不闪到前台
- 不 silent fallback 到 SendInput

如果 background 路径无法可靠落地，返回：

```json
{
  "code": "background_unavailable",
  "escalation": {
    "recommended": "foreground",
    "reason": "..."
  }
}
```

这点很重要：**Windows 以前很容易写成“后台不行就 SetForegroundWindow + SendInput”，但 CUA 最新版故意不这么做**，因为这会破坏和 macOS 一致的 no-foreground contract。

### 2. Windows background 的几条路径

Windows 背后不是一条“点击”路径，而是多 rung：

1. **UIA hit-test / Invoke**
   - 对 UWP、WinUI3、标准按钮，优先把点转成 UIA element action。
   - 例如 UWP Calculator 的按钮可通过 UIA Invoke 在后台点击。

2. **PostMessage**
   - 对 Win32 child HWND 发 `WM_MOUSEMOVE`、`WM_LBUTTONDOWN/UP`、`WM_CHAR`、`WM_KEYDOWN/UP`。
   - `mouse.rs` 会用 `ChildWindowFromPointEx` 找 deepest child HWND，避免 top-level frame 因 `WM_LBUTTONDOWN` 激活自己。

3. **synthetic pen/touch**
   - 用在部分 PostMessage 不工作的输入栈上，但仍要求目标在该点可见，不通过 raise 来改变 z-order。

4. **foreground / SendInput**
   - 只有显式 `delivery_mode:"foreground"` 才走。
   - 需要 foreground swap 成功，否则会在 SendInput 前 abort，避免输入落到错误窗口。

### 3. Windows 有 silent-drop 矩阵

`input/delivery.rs` 维护了 `would_be_silently_dropped(hwnd, event_kind)`。

它按 HWND class / framework 判断哪些事件不能假装 background 可用：

- Chromium：mouse、scroll、key combo 常需要 SendInput queue origin。
- WPF：mouse 类事件被 WPF input manager 丢弃；文本可走 UIA ValuePattern。
- GTK：button widget 常忽略 PostMessage click。
- VCL / LibreOffice：accelerator keys 依赖 `GetKeyState`，PostMessage 不更新 key state。
- WinUI3：单击可 UIA Invoke，右键/拖拽等没有等价 background 路径。

这类矩阵在 macOS 没有同形对应物。它是 Windows 特有工程资产。

### 4. Windows foreground 升级需要 UIAccess / foreground-lock 处理

`delivery_mode:"foreground"` 会尝试：

```text
SetForegroundWindow(target)
SendInput(...)
restore previous foreground
```

但 Windows foreground lock / UIPI / UIAccess 会让它失败。代码里会检查 foreground swap 是否真的 landed；没 landed 就 abort，不会冒险把输入打到当前前台窗口。

Windows 文档还提到 `cua-driver-uia` worker：UIAccess-manifested PE 可用于提升这种前台输入可靠性。

这和 macOS 的 TCC 是不同边界：

- Windows 边界：UIAccess、UIPI、foreground lock、protected desktop。
- macOS 边界：Accessibility / Screen Recording TCC。

### 5. Windows launch_app 是 no-foreground 设计重点

Windows 文档禁止：

- `Start-Process`
- PowerShell `& app.exe`
- `cmd /c start`
- `explorer.exe shell:AppsFolder\...`
- `SetForegroundWindow`
- `SendInput` 到全局焦点
- Win+Search / Start Menu 搜索

原因是它们都会 foreground/activate 或留下可见 UI。

`launch_app` 则应使用：

- `SW_SHOWNOACTIVATE`
- AppX / UWP broker activation
- AUMID / path / urls
- 内部 activation-deny dance

目标是“启动但不抢前台”。

## macOS 后端路线

核心文件：

- `libs/cua-driver/rust/crates/platform-macos/src/tools/mod.rs`
- `libs/cua-driver/rust/crates/platform-macos/src/tools/click.rs`
- `libs/cua-driver/rust/crates/platform-macos/src/tools/get_window_state.rs`
- `libs/cua-driver/rust/crates/platform-macos/src/input/mouse.rs`
- `libs/cua-driver/rust/crates/platform-macos/src/input/skylight.rs`
- `libs/cua-driver/rust/Skills/cua-driver/MACOS.md`

### 1. macOS 的 background 基础是 AX + pid-routed events

macOS background 能力主要来自：

- `AXUIElementPerformAction`
- `CGEvent.postToPid`
- SkyLight `SLEventPostToPid`
- ScreenCaptureKit window capture

在 CUA 的表达里：

```text
element_index → AX action path
x,y           → CGEvent/SkyLight pixel path
```

和 Windows 一样，工具参数保持：

```json
click({ "pid": 1234, "window_id": 5678, "element_index": 12 })
click({ "pid": 1234, "window_id": 5678, "x": 320, "y": 210 })
```

但背后从 UIA/PostMessage 变成 AX/SkyLight。

### 2. macOS 禁止 open / osascript activate

macOS 文档非常强调：

- `open -a`
- `open <url>`
- `osascript tell app to activate`
- `NSRunningApplication.activate`
- `cliclick`
- raw `CGEventPost` 到 HID over another app

都属于破坏 no-foreground contract 的行为。

`launch_app` 是唯一推荐启动路径，因为它会处理 LaunchServices 可能造成的激活，并用 FocusRestoreGuard 把用户前台 app 恢复回来。

### 3. macOS click 的两条路径

`platform-macos/src/tools/click.rs` 写得很清楚：

```text
AX path:
  element_index + window_id
  → AX action
  → backgroundable / hidden / off-Space capable

Pixel path:
  x,y
  → CGEvent/SkyLight to pid
  → window-local coordinate stamping
  → may need Chromium-specific event fields
```

macOS pixel path 里有很多平台细节：

- `SLEventPostToPid`
- `CGEventSetWindowLocation`
- window-local point stamping
- window id fields
- click group id
- mouseMoved primer
- off-screen primer
- Chromium/Catalyst 特殊事件字段

这说明 macOS 也远不是“发一个 CGEvent 就完了”。为了让 background Chromium/AppKit/Catalyst 吃到事件，需要大量 event stamping。

### 4. macOS 的 desktop scope 明确是 foreground 模态

macOS windowless `scope:"desktop"` click 会：

- 使用真实屏幕坐标。
- 解析前台可见窗口。
- 必要时 warp 真实 cursor。
- 走 HID/global event path。

这已经不是 background no-foreground 模式，而是 screen-absolute foreground/vision-driven 模式。CUA 用 `scope:"desktop"` 把它显式标出来。

### 5. macOS 权限与 Space 是独有问题

macOS 文档要求：

- `cua-driver check_permissions`
- Accessibility
- Screen Recording
- daemon 最好通过 `open -n -g -a CuaDriver --args serve` 启动，让 TCC 归因到 `CuaDriver.app`

同时文档指出 SwiftUI off active Space 可能丢 AX tree。这不是 Windows UIA 的同类问题，而是 macOS window server / AX / Space 机制导致的边界。

## 两边怎么“统一上层语义”

### 例 1：读窗口状态

上层调用一样：

```json
get_window_state({ "pid": 1234, "window_id": 5678 })
```

Windows：

```text
HWND / window_id
→ UIA/MSAA walk
→ element cache
→ screenshot_window_bytes
```

macOS：

```text
CGWindowID / window_id
→ AX tree walk
→ element cache
→ ScreenCaptureKit / CGWindow capture
```

统一输出：

```text
elements[]
tree_markdown
screenshot
degraded/effect/escalation metadata
```

### 例 2：点一个按钮

上层调用一样：

```json
click({ "pid": 1234, "window_id": 5678, "element_index": 12 })
```

Windows：

```text
element_index → retained UIA/MSAA element
→ UIA Invoke / Toggle / Selection / WinUI3 multi-invoke
```

macOS：

```text
element_index → AXUIElementRef
→ AXPress / AXPick / AXConfirm / AXCancel / AXOpen
```

统一语义：

```text
element ax action, background, driver-verifiable
```

### 例 3：点截图上的像素

上层调用一样：

```json
click({ "pid": 1234, "window_id": 5678, "x": 320, "y": 210 })
```

Windows：

```text
window-local screenshot pixels
→ DWM bitmap origin / HWND screen coords
→ UIA hit-test first
→ PostMessage / synthetic pointer
→ if known dropped: background_unavailable
```

macOS：

```text
window-local screenshot pixels
→ Retina/downscale reverse mapping
→ screen coords + window-local stamp
→ SkyLight / CGEvent to pid
→ Chromium/AppKit event primer/stamping
```

统一语义：

```text
element px action, background by default, unverifiable until re-snapshot
```

### 例 4：输入文本

上层调用一样：

```json
type_text({ "pid": 1234, "window_id": 5678, "element_index": 18, "text": "hello" })
```

Windows：

```text
UIA ValuePattern/TextPattern path
fallback PostMessage WM_CHAR
foreground rung uses SendInput Unicode
```

macOS：

```text
AXValue / AX action path
fallback px-focus then keyboard events to pid
foreground rung uses foreground assist
```

统一的升级信号：

```json
{
  "effect": "unverifiable",
  "escalation": { "recommended": "px", "reason": "..." }
}
```

或 Windows 特有：

```json
{
  "code": "background_unavailable",
  "escalation": { "recommended": "foreground" }
}
```

### 例 5：网页 DOM 操作

上层调用：

```json
page({
  "pid": 1234,
  "window_id": 5678,
  "action": "click_element",
  "selector": "button.submit"
})
```

Windows 和 macOS 都不把浏览器完全交给 UIA/AX。`page` 是跨平台 web rung：

- Windows 可用 UIA 读部分文本，但 JS/CDP 处理 DOM action。
- macOS 可用 AX 读部分结构，但 Chromium/WebKit/Electron 仍需要 page-specific path。

最新提交标题也指向这一块：`implement page click_element + fix Chromium window targeting`。

## 不可统一的差异点

1. **AX vs UIA 的能力模型不同**
   - UIA 有 patterns、NativeWindowHandle、AutomationId、UWP/WinUI3 hosting。
   - AX 有 actions、attributes、subrole、Space/TCC 行为。

2. **background pixel input 机制完全不同**
   - Windows 是 HWND/PostMessage/synthetic pen-touch/SendInput。
   - macOS 是 CGEvent/SkyLight post-to-pid/window-local event stamping。

3. **失败模式不同**
   - Windows 的典型失败是 silent drop、UIPI、foreground lock、UIAccess 不足、HWND class 特异性。
   - macOS 的典型失败是 TCC、AX tree disappearing/off-Space、Chromium/Catalyst event routing、LaunchServices foregrounding。

4. **启动应用不能统一**
   - Windows：`Start-Process`、Explorer、AppX activation 都可能抢前台。
   - macOS：任何 `open` 形式都可能激活目标。
   - `launch_app` 是统一语义，底层必须分别实现。

5. **foreground 升级不能完全统一**
   - Windows foreground rung 受 SetForegroundWindow/UIAccess/UIPI 约束。
   - macOS foreground rung 是 foreground assist / app activation 语义。

6. **桌面 scope 与窗口 scope 的坐标含义不同**
   - Windows 涉及 DWM crop、client/screen coords、virtual desktop、多显示器。
   - macOS 涉及 Retina backing scale、ScreenCaptureKit pixels、logical points、CGWindow bounds。

## CUA 比 ClawdCursor 更值得借鉴的点

如果你要做自己的 Windows computer use CLI/MCP，CUA 这里有几件事非常值得拿走：

### 1. 不要做 capture mode，做 action rung

老式设计：

```text
observe(mode="ax")
observe(mode="vision")
```

CUA 最新设计：

```text
get_window_state → 永远 tree + screenshot
click(element_index) → ax rung
click(x,y)           → px rung
delivery_mode        → background / foreground
```

这比“先选视觉模式还是 AX 模式”更清晰。

### 2. 默认 background，失败要诚实

Windows 自动 fallback 到 foreground 很诱人，但 CUA 最新版删除了 `auto`，这是很强的产品判断。

建议你的 Windows CLI/MCP 也这样：

```text
background 默认
foreground 显式
background_unavailable 结构化返回
不要偷偷 SetForegroundWindow
```

### 3. 建立 Windows silent-drop 矩阵

你应该维护类似：

```text
Chromium + mouse/keycombo → background_unavailable
WPF + mouse              → synthetic pointer or foreground
VCL + accelerators       → foreground
WinUI3 + single click    → UIA invoke
WinUI3 + drag/rightclick → background_unavailable
```

这是 Windows computer use 的工程护城河。

### 4. element_token 比裸 index 更适合 MCP

`element_index` 对 LLM 友好，但 stale 风险大。`element_token` 能把 snapshot generation、pid、window_id、index 绑定起来，stale 时返回明确错误。

建议你自己的设计：

```json
{
  "element_index": 12,
  "element_token": "s7a3f:12",
  "snapshot_id": "s7a3f",
  "window_id": 5678
}
```

### 5. `effect` / `escalation` 是 agent 友好设计

不要只返回 `success:true`。

更好的返回：

```json
{
  "effect": "suspected_noop",
  "verified": false,
  "escalation": {
    "recommended": "px",
    "reason": "AX action dispatched but rendered value did not change"
  }
}
```

Windows background 不可用：

```json
{
  "code": "background_unavailable",
  "target_class": "Chrome_WidgetWin_1",
  "event_kind": "mouse_click",
  "escalation": { "recommended": "foreground" }
}
```

这种信号能让 agent 走确定的 ladder，而不是猜。

## 对你的 Windows CLI/MCP 的建议

如果只做 Windows，我会参考 CUA 而不是完全照搬：

1. **保留 CUA 的上层语义**
   - `get_window_state`
   - `click`
   - `type_text`
   - `press_key`
   - `hotkey`
   - `scroll`
   - `set_value`
   - `page`
   - `bring_to_front`

2. **实现 Windows 专属后端**
   - UIA/MSAA tree walker
   - element cache + element_token
   - HWND/window_id mapping
   - screenshot_window
   - UIA Invoke/Value/ScrollItem
   - PostMessage background
   - synthetic pen/touch where可行
   - SendInput foreground rung
   - CDP/page backend

3. **明确区分三种坐标**
   - screenshot window-local pixel
   - screen physical pixel
   - HWND client coordinate

4. **不要在 background 里偷偷 front**
   - 任何会改变用户前台窗口的动作必须是显式 `delivery_mode:"foreground"` 或 `bring_to_front`。

5. **一开始就做 structured escalation**
   - 这是让 agent 自动修正路线的关键。

CUA 的最大启发是：跨平台 computer use 不应该追求“同一底层输入 API”，而应该追求“同一任务语义 + 同一升级协议”。Windows/macOS 的系统差异很大，但 agent 可以只学习：

```text
observe both tree + screenshot
try element ax
if stale, resnapshot
if degraded/suspected_noop, try px
if background_unavailable, explicitly foreground
verify after every action
```

底层怎么把 `element_index` 变成 UIA Invoke 或 AXPress，是 platform backend 的责任。
