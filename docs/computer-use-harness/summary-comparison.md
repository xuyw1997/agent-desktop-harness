# Computer Use Harness 总结对比

调研对象：

- [agent-computer-use](https://www.agent-computer-use.dev/) / [kortix-ai/agent-computer-use](https://github.com/kortix-ai/agent-computer-use)
- [usecomputer](https://github.com/remorses/usecomputer)
- [cua-driver](https://cua.ai/docs/cua-driver/guide/getting-started/introduction)
- [open-codex-computer-use](https://github.com/iFurySt/open-codex-computer-use)
- [browser-harness](https://github.com/browser-use/browser-harness)

建议先读两份背景文档：

- [dispatch-primer.md](./dispatch-primer.md)：通俗解释 AX、HID、postToPid、SkyLight、CDP 等派发方式。
- [universality-vs-no-focus.md](./universality-vs-no-focus.md)：讨论通用性、no-focus、隔离桌面、本地第二用户和前台接管的产品取舍。
- [browser-harness.md](./browser-harness.md)：browser/CDP harness 的 agent 调用方式、参数形态和 helper 设计。

## 一句话结论

如果目标是“macOS 上好用且不抢用户电脑的 computer use harness”，不要从纯截图 + 全局鼠标键盘开始。更合理的架构是：

1. 观察层同时支持 AX tree 和窗口截图。
2. grounding 层把截图坐标尽量提升成 AX element / DOM element / window-local target。
3. 动作层优先走 AX action、AX set value、CDP、`CGEvent.postToPid`、per-pid pixel event。
4. 全局 HID / 真实鼠标键盘只做显式授权的最后 fallback。
5. 每次 action 都返回实际 dispatch path，让 agent 知道是否破坏了 no-foreground contract。

## 对比表

| 项目 | 主要路线 | macOS 观察 | macOS 动作 | 不抢电脑能力 | 最适合借鉴 |
| --- | --- | --- | --- | --- | --- |
| agent-computer-use | AX tree / selector 优先 | AX snapshot、refs、selectors；Electron 补 CDP | `AXPress`、`AXSetValue`、CDP；坐标点击 last resort | 强，但依赖 AX/CDP 覆盖；fallback 可能抢 | selector DSL、refs、AX 优先动作 |
| usecomputer | screenshot + 坐标 executor | 全屏/窗口/区域 screenshot，`coordMap` | 鼠标、键盘、滚动、拖拽模拟 | 弱；window screenshot 可后台看，但动作多为真实输入 | window screenshot、coordMap、computer-tool action adapter |
| cua-driver | background driver，AX/vision/SOM 三模态 | `ax`、`vision`、`som`，按 `(pid, window_id)` 缓存 | AX action、`postToPid`、SkyLight per-pid pixel event、少量 HID fallback | 最强；有明确 no-foreground contract | no-foreground contract、dispatch 分层、边界处理 |
| open-codex-computer-use | Codex-like MCP/plugin，AX 优先 | app state + AX elements + screenshot | AX click sequence、AX set value、pid targeted input；global fallback 默认关 | 较强；源码中有明确 fallback gate | MCP 封装、全局 fallback 默认关闭、软件 cursor overlay |
| browser-harness | browser/CDP harness | viewport screenshot、DOM/JS、CDP target/tab | CDP Input、Runtime.evaluate、DOM.setFileInputFiles | 强，但限浏览器/CDP | thin core、stdin Python、agent-editable helper、named daemon |

## 1. 他们怎么实现“不和用户抢电脑”

### AX tree 方案

AX 方案的关键是：不把点击理解成“鼠标移动到屏幕坐标并按下”，而是理解成“请求某个 UI 元素执行 action”。

在 macOS 上，常见做法是：

- `AXUIElementCreateApplication(pid)` 获取 app 级 AX root。
- 遍历 `kAXChildrenAttribute`、读取 role/title/value/position/size/actions。
- 给元素分配 `element_index` 或 ref。
- 点击时调用 `AXUIElementPerformAction(element, kAXPressAction)`。
- 输入时优先 `AXUIElementSetAttributeValue(element, kAXValueAttribute, value)`。

这类动作不需要移动真实 cursor，也不必把目标 app 变成 frontmost。`agent-computer-use`、`cua-driver`、`open-codex-computer-use` 都采用了这个核心思想。

### PID 定向键盘

键盘输入如果走全局 event stream，往往会进入当前前台 app。更好的方式是把事件发给目标 pid：

- `CGEvent.postToPid(pid)`
- 或旧的 `AXUIElementPostKeyboardEvent(applicationAXElement, ...)`

`cua-driver` 的键盘路径在源码里更细：传 `pid` 时优先走 SkyLight `SLEventPostToPid`，失败后 fallback 到 public `CGEvent.postToPid`；`open-codex-computer-use` 的 `InputSimulation.typeText/pressKey` 使用 public `postToPid(pid)`。这样用户在编辑器里继续打字时，agent 理论上可以把按键发给另一个 app。

### per-pid / SkyLight 像素事件

纯 AX 不能覆盖所有 UI。canvas、WebView、视频、自绘控件可能没有可 action 的 AX 节点。`cua-driver` 的关键增强是用 per-pid / SkyLight 路径发送 pixel click，让点击到达指定进程，而不是当前前台窗口。这让 `vision` 模式也能保持 backgrounded drive。

### CDP / app-specific backend

Electron 和浏览器页面用 CDP 是常见补充：

- DOM snapshot 比 AX tree 更接近 web app 语义。
- `Runtime.evaluate(element.click())` 或 `Input.insertText` 不需要移动真实鼠标。
- 对 Slack、VS Code、Cursor、Notion 这类 Electron app 特别有价值。

`agent-computer-use` 明确有 Electron CDP 支持。

## 2. 基于截图的方案能不能实现“不抢电脑”

答案要拆开：

- 只基于截图做 observation：可以。
- 只基于截图 + 全局鼠标键盘做 action：不可以严格实现。
- 基于截图 + 后台 dispatch：可以在很多 app 中实现。

截图只是一张图，它不知道按钮的 AX object，也没有目标 pid 的事件通道。模型从图里选出 `(x, y)` 后，harness 必须选择派发方式：

| 派发方式 | 是否抢电脑 | 说明 |
| --- | --- | --- |
| 真实鼠标移动 + click | 会 | 光标被移动，用户正在用的桌面被干扰 |
| 全局 keyboard event | 会 | 进入当前焦点 app 或需要先切前台 |
| 截图坐标 -> AX hit test -> AXPress | 通常不会 | 成功前提是命中 AX 元素 |
| 截图坐标 -> `CGEvent.postToPid` / per-pid pixel event | 通常不会 | 成功前提是目标 app 接受该事件路径 |
| 截图坐标 -> CDP / app API | 通常不会 | 适合浏览器/Electron/特定 app |
| VM / 虚拟显示器 / 独立用户会话 | 不抢用户当前电脑 | 但这是隔离环境，不是在同一桌面后台操作 |

所以“截图方案能不能做到”取决于你说的是哪一层。截图作为感知方式没问题；截图作为完整 harness 不够。

## 3. 四个项目的共性

共同点：

- 都把 computer use 抽象成 observe -> act -> observe 循环。
- 都需要 macOS 权限，至少 Accessibility；有 screenshot 时需要 Screen Recording。
- 都需要处理坐标系、window bounds、display scale、截图缩放。
- 都有 fallback 问题：AX 不全、canvas 不响应、Electron/Web 特殊、minimized/off-Space 行为异常。
- 都倾向于让 agent 操作真实 app，而不是只操作浏览器 DOM。

重要差异：

- `agent-computer-use` 认为结构化 tree 是主线，截图不是核心。
- `usecomputer` 认为截图和坐标动作是通用低层能力。
- `cua-driver` 把“不抢电脑”当成产品契约，并为此做 per-pid dispatch。
- `open-codex-computer-use` 把 Codex-like 工具体验用开源 MCP/plugin 方式复现，并默认关闭危险 fallback。

## 3.1 本地源码复核后的关键修正

这次已把四个仓库 clone 到：

- `research/computer-use-harness/_repos/agent-computer-use`
- `research/computer-use-harness/_repos/usecomputer`
- `research/computer-use-harness/_repos/open-codex-computer-use`
- `research/computer-use-harness/_repos/cua`

源码复核后，相比第一版有几处重要修正：

- `agent-computer-use` 的 no-focus 能力不是全动作覆盖。它的 background 文档明确说 native key press、directional scroll、double-click、right-click、drag、screenshot 都不是 headless；single click / selector type / read / AX snapshot / move-resize / scroll-to-element 才是 headless。Electron 通过 CDP 可覆盖更多动作。
- `usecomputer` 可以后台观察窗口，但动作层确认是全局 HID：`CGEventPost(kCGHIDEventTap)`、`CGWarpMouseCursorPosition`。所以它不适合作为同桌面并行不抢用户电脑的默认 executor。
- `cua-driver` 的 pixel click 路径不是 AX hit-test 混合路线。源码注释明确说 pixel form “AX is never consulted on this path”，而是 CGEvent / SkyLight per-pid。element path 和 pixel path 是两条有意分离的路线。
- `open-codex-computer-use` 的 targeted mouse/key/scroll/drag 走 public `CGEvent.postToPid(pid)`；全局 physical pointer fallback 默认关闭，需要 `OPEN_COMPUTER_USE_ALLOW_GLOBAL_POINTER_FALLBACKS=1`。
- `cua-driver` 比 `open-codex-computer-use` 更重地使用 SkyLight private SPI，包括 `SLEventPostToPid`、认证消息、focus-without-raise、窗口 local point stamping 等，因此它对 Chromium/background pixel path 的工程投入更深。

## 4. 推荐 harness 架构

如果你从零做 macOS harness，建议做成五层。

### Observation layer

- `list_apps`
- `list_windows`
- `get_window_state(pid, window_id, mode)`
- mode 支持 `ax`、`vision`、`som`
- screenshot 返回 window id、display id、capture rect、pixel size、scale、coord map

### Grounding layer

- AX refs / element_index
- selector DSL：role、title/name、identifier、value、index、parent chain
- screenshot point -> window point -> global point
- screenshot point -> AX hit test / best containing AX element
- Electron/Web 可选 CDP DOM grounding

### Dispatch layer

优先级建议：

1. `AXUIElementPerformAction`
2. `AXUIElementSetAttributeValue`
3. CDP / app-specific API
4. `CGEvent.postToPid` keyboard
5. per-pid pixel event
6. global HID / physical pointer fallback

最后一级必须显式授权，并在结果里标红。

### Contract monitor

每个 action 前后记录：

- frontmost app 是否变化
- cursor position 是否变化
- target window z-order 是否变化
- active Space 是否变化
- action dispatch path
- 是否使用 fallback

这样“不抢电脑”不是感觉，而是测试结果。

### Agent protocol

每个工具返回结构化结果：

```json
{
  "ok": true,
  "dispatch": "ax_press",
  "background_safe": true,
  "frontmost_changed": false,
  "cursor_moved": false,
  "requires_resnapshot": true
}
```

这会让 agent 学会避开危险路径。

## 5. 新手最容易踩的坑

- 误以为“能截后台窗口图”就等于“能后台点击窗口”。观察和动作是两件事。
- 误以为 `postToPid` 对所有鼠标事件都可靠。很多 app 对 synthetic event 有过滤。
- 误以为 AX tree 永远完整。自绘控件、WebGL、游戏、跨 Space SwiftUI、minimized window 都可能出问题。
- fallback 偷偷变成全局鼠标键盘，结果破坏“不抢电脑”承诺。
- 没有把权限绑定到稳定 app bundle，导致 TCC 权限反复失效。
- 没有 action 前后验证 frontmost/cursor/Space，导致 bug 很难复现。

## 6. 最终建议

学习顺序建议：

1. 先读 `agent-computer-use`，理解 AX refs / selectors 为什么比坐标稳定。
2. 再读 `usecomputer`，理解 screenshot、coordMap、computer-tool adapter 怎么做。
3. 重点读 `cua-driver`，理解 no-foreground contract 和 per-pid dispatch。
4. 最后读 `open-codex-computer-use`，看 MCP/plugin、Swift 实现、global fallback gate 和软件 cursor overlay 怎么落地。

如果要做第一个可用版本，可以先实现：

- AX snapshot + element index
- AXPress click
- AXSetValue set_value
- window screenshot + coordMap
- screenshot point -> AX hit test
- `postToPid` keyboard
- global pointer fallback 默认关闭
- action 前后检查 cursor/frontmost

做到这一步，你的 harness 就已经和“传统截图坐标机器人”拉开差距了。

## 资料来源

- [agent-computer-use 官网](https://www.agent-computer-use.dev/)
- [kortix-ai/agent-computer-use](https://github.com/kortix-ai/agent-computer-use)
- [remorses/usecomputer](https://github.com/remorses/usecomputer)
- [Cua Driver Docs](https://cua.ai/docs/cua-driver/guide/getting-started/introduction)
- [Cua Driver Known limits](https://cua.ai/docs/cua-driver/reference/limits)
- [iFurySt/open-codex-computer-use](https://github.com/iFurySt/open-codex-computer-use)
- [Apple AXUIElementPerformAction](https://developer.apple.com/documentation/applicationservices/1462091-axuielementperformaction)
- [Apple CGEvent.postToPid](https://developer.apple.com/documentation/coregraphics/cgevent/posttopid%28_%3A%29)
