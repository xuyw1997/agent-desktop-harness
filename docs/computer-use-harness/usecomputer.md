# usecomputer 调研

调研对象：[remorses/usecomputer](https://github.com/remorses/usecomputer)

## 结论速览

`usecomputer` 是截图 + 坐标动作路线的代表。它提供 screenshot、mouse move、click、drag、scroll、type、press、window list 等 CLI/API，底层是 native Zig binary。它的 README 强调 screenshot -> act -> screenshot 的反馈循环、窗口截图、`coordMap` 坐标映射，以及对 OpenAI / Anthropic computer tool action shape 的适配。

和 `agent-computer-use`、`cua-driver` 不同，`usecomputer` 没有把“不抢电脑”作为主设计目标。它要求 macOS Accessibility permission，动作层主要是鼠标、键盘模拟；这类动作默认会影响真实桌面，适合“agent 接管一个桌面/显示器/VM”的 harness，不适合和用户同时抢同一个前台会话。

## macOS 实现路径

### 采集

`usecomputer screenshot` 会生成模型友好的 PNG，并把长边缩到最多 1568 px。输出里包含：

- `desktopIndex`
- `coordMap`
- `captureX,captureY,captureWidth,captureHeight,imageWidth,imageHeight`

窗口截图是它很重要的能力。README 说明可以先 `usecomputer window list --json` 找 window id，再 `usecomputer screenshot ./tmp/app.png --window 12345 --json`。窗口截图的 `coordMap` 会包含窗口在桌面上的位置，这样模型在窗口图里选出的坐标可以映射回真实桌面坐标。

源码线索也显示，macOS window screenshot 使用 `screencapture -l<window-id>` 路径；这能捕获非前台窗口，在观察层面减少干扰。

### 动作

README 暴露的动作是典型 computer tool executor：

- `usecomputer mouse move -x 500 -y 500`
- `usecomputer click -x 500 -y 500`
- `usecomputer type "hello"`
- `usecomputer press "cmd+s"`
- `usecomputer scroll`
- `usecomputer drag`

在 OpenAI / Anthropic 示例里，模型返回的 `click`、`double_click`、`scroll`、`keypress`、`type` 会转成 usecomputer 的 native API。点击前使用 `coordMap` 把截图坐标映射回真实桌面坐标。

这说明它的主路径是“视觉坐标 -> 桌面坐标 -> 真实输入事件”。它没有元素 ref 缓存，也没有把 AXPress 作为主点击路径。

## 它怎么实现“不和用户抢电脑”

严格来说，`usecomputer` 不是为了实现“不和用户抢电脑”而设计的。它的“不干扰”能力主要在观察层：

- window-scoped screenshot 能只观察目标窗口，不需要把窗口置前。
- `coordMap` 能让模型在缩放图或窗口图上点准。
- `debug-point` 能在真正点击前验证映射。

但动作层仍然是鼠标和键盘模拟。只要动作投到真实桌面事件流，就会有这些问题：

- 鼠标可能移动或点击到用户正在看的桌面。
- 键盘事件通常进入当前焦点 app，或需要先让目标 app 获得焦点。
- 滚动、拖拽会改变真实桌面状态。
- 用户同时操作鼠标键盘时，agent 动作和用户动作会交错。

因此 `usecomputer` 更适合作为：

- VM / sandbox / 远程桌面里的 executor。
- 专用显示器或专用 macOS 用户会话里的 executor。
- agent 独占电脑时的低层工具。
- 纯视觉模型 benchmark harness。

## 截图方案能不能做到“不抢电脑”

`usecomputer` 说明了截图路线的上限：它可以做到“看非前台窗口”，但不能单靠截图做到“后台操作非前台窗口”。

原因是截图本身只有像素，没有动作语义。假设模型在截图上选择 `(400, 220)`，系统还需要知道如何把这个选择变成动作：

- 如果用全局鼠标点击，那会抢真实光标。
- 如果用全局键盘输入，那会抢键盘焦点。
- 如果用 `CGEvent.postToPid`，某些键盘事件可以发给指定 PID，但鼠标事件不一定能被所有 app 接受。
- 如果用 AX hit test 找到元素并 `AXPress`，那就进入 AX 混合方案。
- 如果用 CDP / AppleScript / app-specific API，那就进入 app-specific 或结构化方案。

所以“截图感知”可以作为 observation，但“不抢电脑”取决于 dispatch layer，而不是 screenshot layer。

## 项目特点

- API 极简，适合接任意 computer-use 模型。
- 坐标映射做得认真，尤其是缩放截图和 window screenshot 的 `coordMap`。
- window-scoped screenshot 对模型很友好，减少 Dock、菜单栏、其他 app 干扰。
- native Zig binary，跨 macOS/Linux/Windows，部署轻。
- 更像“universal low-level executor”，不是 macOS 专用 background harness。

## 局限

- 不提供 AX tree / element ref / selector，因此点击稳定性依赖视觉模型和坐标映射。
- 对用户同机并行使用不友好，因为真实鼠标和键盘是共享资源。
- window screenshot 能看后台窗口，但后续坐标点击仍然落到桌面全局坐标。
- app 状态变化后需要频繁截图确认，没有结构化事件或元素缓存。

## 本地源码复核补充

本地 clone 后复核路径：

- `research/computer-use-harness/_repos/usecomputer/zig/src/lib.zig`
- `research/computer-use-harness/_repos/usecomputer/zig/src/scroll.zig`
- `research/computer-use-harness/_repos/usecomputer/src/coord-map.ts`
- `research/computer-use-harness/_repos/usecomputer/CHANGELOG.md`

源码验证了第一版判断：`usecomputer` 的动作层是标准全局 HID 路径，不是后台 per-pid 路径。

关键证据：

- `typeTextMacos` 使用 `CGEventCreateKeyboardEvent` + `CGEventKeyboardSetUnicodeString`，然后 `CGEventPost(kCGHIDEventTap, event)`。
- `postMacosKey` 同样 `CGEventPost(kCGHIDEventTap, event)`。
- `postMouseButtonEvent` 创建 `CGEventCreateMouseEvent`，设置 click state 和 flags 后 `CGEventPost(kCGHIDEventTap, event)`。
- `moveCursorToPoint` 明确调用 `CGWarpMouseCursorPosition(point)`，随后再 post mouse moved event。
- `scroll.zig` 在指定 `at_x/at_y` 时也先 `CGWarpMouseCursorPosition(point)`，再 `CGEventPost(kCGHIDEventTap, event)`。
- window screenshot 的实现确实是 `screencapture -x -l<window_id> output_path`。

所以它的窗口截图可以观察非前台窗口，但点击、输入、滚动这几类动作会进入全局 HID event tap；从“不要抢用户电脑”的角度看，它更适合作为隔离桌面/VM/专用会话里的 executor。

## 对自研 harness 的启发

`usecomputer` 适合借鉴 observation 和模型适配层，而不是直接借鉴“不抢电脑”实现：

1. 保留 window-scoped screenshot 和 `coordMap`，这是视觉 grounding 的基础设施。
2. 把每次截图的坐标系、显示器、窗口 id、缩放比例都结构化返回。
3. 用 `debug-point` 类工具调试模型坐标非常实用。
4. 但动作层要另做：优先 AX / per-pid / CDP，只有明确允许时才用全局鼠标键盘。
5. 如果你的目标是“不抢用户电脑”，不要把纯 `CGEventPost` / HID tap 作为默认动作路径。
6. 可以直接借鉴它的 `coordMap` 测试思路：对负坐标、多显示器、窗口截图、clamp 行为做单元测试。

## 资料来源

- [remorses/usecomputer README](https://github.com/remorses/usecomputer)
- [usecomputer Zig lib 源码](https://github.com/remorses/usecomputer/blob/main/zig/src/lib.zig)
- [Apple CGEvent 文档](https://developer.apple.com/documentation/coregraphics/cgevent)
