# cua-driver 调研

调研对象：[Cua Driver Docs](https://cua.ai/docs/cua-driver/guide/getting-started/introduction) / [trycua/cua](https://github.com/trycua/cua)

## 结论速览

`cua-driver` 是四个项目里对“不抢用户电脑”定义最清楚、工程边界写得最硬的项目。官方文档把它称为 background computer-use driver for macOS，并明确提出 no-foreground contract：

- 用户的 frontmost app 不改变。
- 真实 cursor 不移动。
- 目标窗口不 raise。
- 用户 Space 不跟随目标跳转。

它不是单一路线，而是三种 modality：

- `ax`：只返回 accessibility tree。
- `vision`：只返回窗口 PNG。
- `som`：set-of-mark，AX tree + screenshot，默认模式。

动作派发也分层：AX 元素走 `AXUIElementPerformAction`，键盘走 `CGEvent.postToPid`，非 AX 像素点击走 SkyLight / `SLEventPostToPid` 类 per-pid 路径。只有 canvas、游戏、Blender 等 app 可能需要短暂前台激活。

## macOS 实现路径

### 采集

`get_window_state` 是核心观察工具。它会针对 `(pid, window_id)` 返回窗口状态，并在 AX/SOM 模式下缓存 element index。FAQ 说明 element-indexed actions 依赖内存缓存，缓存键是 `(pid, window_id)`，需要先 `get_window_state` 再 `click`。

三种 capture mode 的意义：

- `ax`：结构化、确定性，不需要 Screen Recording。
- `vision`：只给模型 PNG，适合 vision-first 模型。
- `som`：同时给 tree 和 screenshot，用 tree 做 dispatch，用 screenshot 做视觉消歧。

这个设计很适合 harness：模型既可以看图，也可以使用稳定 element index。

### 动作

文档把动作路径拆得很清楚：

- AX 元素：walk AX tree，给 actionable node 标 index，缓存 `AXUIElement` ref，点击直接 `AXUIElementPerformAction`。
- Chromium/Electron：使用 AX observer 的私有 SPI 变体，避免 occluded 时 AX tree 停止更新。
- 非 AX surface：canvas、WebView、视频、自绘控件，通过 SkyLight 的 per-pid event path 派发 pixel click。
- Keyboard：使用 `CGEvent.postToPid` 发到指定 pid。

这和传统 `pyautogui` 的最大区别是：动作不是发给“当前前台 app”，而是发给“指定 pid / 指定 AX element”。

## 它怎么实现“不和用户抢电脑”

`cua-driver` 的关键是把“不抢”落实在 dispatch invariant 上：

1. 观察不需要切前台。窗口状态可以在目标 app 不 frontmost 时获取。
2. 元素点击不走真实鼠标，而是 AX action。
3. 键盘不走当前焦点，而是 `postToPid(pid)`。
4. 像素点击不走 HID tap，而是 per-pid / SkyLight 路径。
5. 启动 app 使用 hidden launch，并有 focus-restore guard。
6. 视觉上用 agent cursor overlay 表示 agent 动作，但真实 cursor 不动。

这就是它比普通截图工具更接近 Codex Computer Use 体验的原因。

## 截图方案能不能做到同样效果

`cua-driver` 的答案是：可以，但必须把截图坐标接到后台 dispatch，而不能接到全局鼠标。

它的 `vision` 模式只返回窗口 PNG，但官方仍然说 backgrounded drive 是所有三种 modality 的默认行为。原因在于 `vision` 只是 observation mode，动作仍然可以用 per-pid pixel click。也就是说：

- 纯截图 + 全局鼠标：不能严格不抢。
- 窗口截图 + per-pid pixel event：可以在很多 app 中不抢。
- 窗口截图 + AX hit test / AXPress：可以在 AX 覆盖好的 app 中不抢。
- 窗口截图 + HID fallback：会破坏契约。

这对新手特别重要：不要把“截图方案”理解成一个完整方案。截图只解决“看”，真正决定是否抢电脑的是“点和打字怎么发出去”。

## 项目特点

- 对 no-foreground contract 有明确标准，不只是口号。
- 支持 MCP stdio，agent-agnostic。
- 同时支持 `ax` / `vision` / `som`，适合不同模型和任务。
- 对 Chromium/Electron、off-Space SwiftUI、minimized window、canvas app 等边界写得很细。
- 有 daemon / app bundle 权限模型，能稳定绑定 macOS TCC 权限。

## 局限

官方已列出几个关键限制：

- Chromium web content 的 synthetic right-click 会被 renderer IPC filter 改成 left-click；AX-addressable target 的右键可绕过。
- Blender、Unity、游戏、部分 WebGL-heavy Electron app 只接受 HID tap，需要短暂激活，真实 cursor 会 visibly warp。
- 不同 Space 的 SwiftUI 窗口可能只暴露很小 AX tree，这是 macOS 14+ 的系统行为。
- minimized window 的 Return / Space / Tab 这类 keyboard commit 可能 no-op，建议用 `set_value` 或点击提交按钮。
- Screen Recording 权限是 `som` / `vision` screenshot 必需，纯 `ax` 可不需要。

## 本地源码复核补充

本地 clone 后复核路径：

- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverCore/Input/AXInput.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverCore/Input/KeyboardInput.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverCore/Input/MouseInput.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverCore/Input/SkyLightEventPost.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverServer/Tools/ClickTool.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Sources/CuaDriverServer/Tools/GetWindowStateTool.swift`
- `research/computer-use-harness/_repos/cua/libs/cua-driver/Skills/cua-driver/SKILL.md`

源码复核后，`cua-driver` 的工程路线比第一版描述更具体：

- `AXInput.performAction` 直接调用 `AXUIElementPerformAction`，这是 element-indexed click 的核心。
- `ClickTool` 明确有两种模式：`element_index + window_id` 走缓存 AX element，纯 AX RPC；`x/y` 走 CGEvent / SkyLight，且注释明确说“AX is never consulted on this path”。
- `GetWindowStateTool` 的 `capture_mode` 是真实工作模式，不只是响应字段过滤：`som` 会 walk AX + capture screenshot，`vision` 跳过 AX tree walk 且不会更新 element index cache，`ax` 跳过 screenshot。
- `KeyboardInput` 在传 `toPid` 时优先 `SkyLightEventPost.postToPid(...)`，失败再 `event.postToPid(pid)`；没有 pid 时才 `event.post(tap: .cghidEventTap)`。
- `SkyLightEventPost` 通过 `dlopen` / `dlsym` 解析 `SLEventPostToPid`、`SLEventSetAuthenticationMessage`、`SLSEventAuthenticationMessage` 等 private SPI。注释说明这条路径是为 Chromium 背景输入和认证消息服务的。
- `MouseInput` 明确拒绝在后台 pixel click 时 fallback 到 `.cghidEventTap`，因为那会移动真实 cursor；只有目标已经 frontmost 时，才允许 HID tap 路径去覆盖 Blender/Unity/游戏这类只接受 HID 的 viewport。
- `LaunchAppTool` 在 launch 前后有 frontmost suppression / restore 逻辑，尽量抵消目标 app 自己的激活行为。

一个重要修正：`cua-driver` 的 pixel click 不是“截图坐标 -> AX hit test -> AXPress”混合路线；它的 `ClickTool` 设计上把 element path 和 pixel path 分开。pixel path 的价值就在于不依赖 AX，直接测试 per-pid/SkyLight 事件是否能到达非 AX surface。

## 对自研 harness 的启发

如果目标是 macOS 上真正好用的 computer-use harness，`cua-driver` 是最值得重点学习的架构：

1. 把“不抢电脑”定义成可测试契约：frontmost app、cursor position、window z-rank、Space 都要保持。
2. capture mode 和 dispatch path 分离。vision observation 不等于全局鼠标 dispatch。
3. 每次 action 返回实际 dispatch：`ax_press`、`post_to_pid`、`skylight_pid_event`、`hid_fallback`。
4. 对 fallback 做显式降级提示，尤其是会抢焦点的 fallback。
5. 建立 `(pid, window_id)` 级别 element cache，避免 element index 跨窗口误用。
6. 把 TCC 权限绑定到稳定 app bundle，而不是临时 CLI path。
7. 对 vision mode 要接受一个事实：它没有 element cache，动作只能走 pixel path 或先切回 `som` / `ax` 重新 snapshot。

## 资料来源

- [What is Cua Driver?](https://cua.ai/docs/cua-driver/guide/getting-started/introduction)
- [Cua Driver Comparison](https://cua.ai/docs/cua-driver/guide/getting-started/comparison)
- [Cua Driver FAQ](https://cua.ai/docs/cua-driver/guide/getting-started/faq)
- [Cua Driver Known limits](https://cua.ai/docs/cua-driver/reference/limits)
- [Apple CGEvent.postToPid 文档](https://developer.apple.com/documentation/coregraphics/cgevent/posttopid%28_%3A%29)
