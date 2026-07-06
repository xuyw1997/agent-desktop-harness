# open-codex-computer-use 调研

调研对象：[iFurySt/open-codex-computer-use](https://github.com/iFurySt/open-codex-computer-use)

## 结论速览

`open-codex-computer-use` 是一个 open-source Computer Use service，主要以 MCP / Codex plugin 形式暴露工具。README 明确说它受 OpenAI Codex Computer Use 启发，目标是把 non-intrusive CUA 建在 macOS Accessibility 之上。

从 Swift 源码看，它的实现路线是：`get_app_state` 生成 app snapshot，snapshot 中包含 AX element records 和 screenshot；动作优先走 AX，如 `AXUIElementPerformAction`、`AXUIElementSetAttributeValue`；键盘文本走按 pid 发送的 input simulation；非 AX 点击先尝试 targeted input，只有设置 `OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS=1` 时才允许全局物理指针 fallback。

因此它比 `usecomputer` 更接近“不抢电脑”路线，比 `cua-driver` 更像 Codex Computer Use 的开源复刻和插件封装。

## macOS 实现路径

### 采集

核心 Swift 模块在 `packages/OpenComputerUseKit/Sources/OpenComputerUseKit`。重要文件包括：

- `ComputerUseService.swift`
- `AccessibilitySnapshot.swift`
- `InputSimulation.swift`
- `MCPServer.swift`
- `ToolDefinitions.swift`

README 的工具调用示例包括：

- `open-computer-use call list_apps`
- `open-computer-use call get_app_state --args '{"app":"TextEdit"}'`
- `open-computer-use call --calls '[{"tool":"get_app_state"...},{"tool":"press_key"...}]'`

这说明它的 action loop 是先取 app state，再用同一进程里的 element state 执行动作。

### 动作

源码里能看到几个关键路径：

- `click(app, elementIndex, x, y, clickCount, mouseButton)`
- `performSecondaryAction`
- `scroll`
- `drag`
- `typeText`
- `pressKey`
- `setValue`

元素点击时，它会查 `elementIndex` 对应的 record，算出 global point，移动软件光标 overlay，然后执行 `performAXClickSequence`。这个 sequence 优先：

- `kAXPressAction`
- `kAXConfirmAction`
- `AXOpen`
- 右键时的 `kAXShowMenuAction`
- descendant click candidates
- hit test / containing element
- `kAXRaiseAction`、`kAXMainAttribute`、`kAXFocusedAttribute` 等 fallback

如果 AX 点击失败，才进入 `performNonAXClickFallback`。这里先尝试 `InputSimulation.clickTargeted(..., pid: snapshot.app.pid)`；如果失败且未设置 `OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS=1`，就报错，提示“global pointer fallback is disabled”。这点非常关键：项目默认不轻易使用真实全局鼠标。

文本值设置走 `AXUIElementSetAttributeValue(kAXValueAttribute)`。键盘和输入走 `InputSimulation.typeText(text, pid: snapshot.app.pid)` / `pressKey(key, pid: snapshot.app.pid)`。

## 它怎么实现“不和用户抢电脑”

它的策略是“AX 优先 + PID 定向输入 + 全局 fallback 默认关闭”：

1. 能用 `AXPress` 的元素，不用真实鼠标。
2. 能用 `AXSetValue` 的文本框，不用真实键盘打字。
3. 键盘事件和文本输入绑定目标 pid。
4. 软件光标 overlay 只用于可视化 agent 动作，不等于真实 cursor。
5. 全局指针 fallback 需要显式环境变量开启。

这比很多 screenshot harness 安全得多，因为失败时默认报错，而不是悄悄抢用户鼠标。

不过，它并不是像 `cua-driver` 那样把 no-foreground contract 文档化成四条 invariant。源码里也有一些 fallback 会尝试 `raiseAppWindowViaAccessibility` 或 `runningApplication.activate`，但这些位于 global pointer fallback 准备路径中；只要默认不启用全局 fallback，就能避免大多数抢焦点行为。

## 截图方案能不能做到同样效果

`open-codex-computer-use` 的实现说明：截图可以参与，但不能独自完成不抢电脑。

当用户传 `x/y` 坐标时，源码先把 screenshot pixel 转为 window point，再转为 global point，然后尝试：

1. 在 snapshot 中 hit test / best containing element。
2. 如果命中 AX element，就走 AX click sequence。
3. 否则走 targeted pid input fallback。
4. targeted 失败后，只有显式允许才用 global pointer fallback。

所以它的“截图点击”不是直接等于“移动鼠标到 x/y”。它会尽量把像素坐标提升为 AX 元素动作或 pid 定向事件。这个混合设计正是 screenshot 方案想要不抢电脑时必须补上的动作层。

## 项目特点

- MCP / Codex plugin 形态，接入 agent 比较直接。
- Swift 原生实现，和 macOS AX / AppKit / CoreGraphics 结合紧。
- 默认禁用 global pointer fallback，这个安全边界很值得借鉴。
- 同时返回文本状态和 PNG image，接近 SOM 的思路。
- 有软件 cursor overlay，保留 Codex Computer Use 那种“看得到 agent 在做什么，但真实鼠标不动”的体验。

## 局限

- 项目 README 对 no-foreground contract 的工程边界没有 `cua-driver` 写得细，需要更多从源码理解。
- targeted pid mouse event 在 macOS 上不是万能的，自绘/canvas/游戏类 app 仍可能不响应。
- 代码中为兼容失败路径保留了 raise / activate 的全局 fallback，如果开启环境变量，就可能破坏“不抢电脑”。
- AX snapshot 质量依赖目标 app，和所有 AX 方案一样会遇到自绘控件、跨 Space、minimized window 等问题。

## 本地源码复核补充

本地 clone 后复核路径：

- `research/computer-use-harness/_repos/open-codex-computer-use/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/ComputerUseService.swift`
- `research/computer-use-harness/_repos/open-codex-computer-use/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/InputSimulation.swift`
- `research/computer-use-harness/_repos/open-codex-computer-use/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/AccessibilitySnapshot.swift`
- `research/computer-use-harness/_repos/open-codex-computer-use/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/SoftwareCursorOverlay.swift`

源码复核确认了这几个关键点：

- `InputSimulation.clickTargeted` 使用 `CGEventSource(stateID: .combinedSessionState)` 创建 mouse event，然后 `event.postToPid(pid)`；不是全局 HID tap。
- `InputSimulation.scrollTargeted`、`typeText`、`pressKey` 都使用 `postToPid(pid)`。
- 全局路径 `clickGlobally` / `scrollGlobally` / `dragGlobally` 使用 `.cghidEventTap` 或 HID source，并且前置 `prepareAppForGlobalPointerInput` 会尝试 `AXRaise` 或 `runningApplication.activate`。
- `ComputerUseService.performNonAXClickFallback` 会先尝试 `clickTargeted`，失败后只有 `OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS=1` 时才允许 physical-pointer fallback；否则直接返回错误。
- `performAXClickSequence` 不只是 `AXPress`，还会尝试 descendant candidates、hit test、`AXConfirm`、`AXOpen`、`AXShowMenu`，最后还可能尝试 `AXRaise` / `AXMain` / `AXFocused` 这类 AX 层面的激活属性。
- 软件光标 overlay 是独立的 `SoftwareCursorOverlay`，用于可视化 agent 动作，不等于移动系统真实 cursor。

因此第一版对它的判断基本成立，但需要强调：它的 targeted mouse 是 public `CGEvent.postToPid` 级别，不是 `cua-driver` 那种 SkyLight auth-signed recipe；覆盖面和可靠性预计弱于 `cua-driver`。

## 对自研 harness 的启发

`open-codex-computer-use` 很适合作为一个“开源 Codex-like harness”的参考：

1. 默认禁止 global pointer fallback，失败时让 agent 或用户明确选择是否降级。
2. 对坐标点击做 AX hit test，不要直接全局 click。
3. 用软件光标 overlay 表示 agent 操作，避免移动真实 cursor。
4. 工具协议用 MCP 暴露，方便 Codex、Claude Code、Gemini CLI 等客户端复用。
5. 把一组 calls 放在同一进程里执行，复用 element index / snapshot cache。
6. 如果要达到 `cua-driver` 级别可靠性，需要继续强化 no-foreground invariant 测试。
7. 如果采用 public `postToPid` targeted mouse，要把“不响应”的 app 类别显式暴露给 agent，而不是静默切全局 pointer。

## 资料来源

- [iFurySt/open-codex-computer-use README](https://github.com/iFurySt/open-codex-computer-use)
- [ComputerUseService.swift](https://github.com/iFurySt/open-codex-computer-use/blob/main/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/ComputerUseService.swift)
- [InputSimulation.swift](https://github.com/iFurySt/open-codex-computer-use/blob/main/packages/OpenComputerUseKit/Sources/OpenComputerUseKit/InputSimulation.swift)
- [Apple CGEvent.postToPid 文档](https://developer.apple.com/documentation/coregraphics/cgevent/posttopid%28_%3A%29)
- [Apple AXUIElementPerformAction 文档](https://developer.apple.com/documentation/applicationservices/1462091-axuielementperformaction)
