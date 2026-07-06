# agent-computer-use 调研

调研对象：[agent-computer-use](https://www.agent-computer-use.dev/) / [kortix-ai/agent-computer-use](https://github.com/kortix-ai/agent-computer-use)

## 结论速览

`agent-computer-use` 是这几个项目里最典型的“AX tree 优先”路线。它的核心不是让模型看截图再点坐标，而是把 macOS Accessibility tree 结构化成 refs / selectors，让 agent 用 `@e5`、`role=button`、`name="Login"` 这类稳定标识来操作 UI。

从 README 和文档看，它的 macOS 后端基于 `AXUIElement`，点击优先使用 `AXPress`，输入优先使用 `AXSetValue`，Electron 应用则额外接入 CDP，把 DOM tree 与 native shell 合并。它宣称 `agent-cu click @e5` 使用 `AXPress, no focus steal`，这说明它的“不抢电脑”主要依赖 AX 动作直接作用在元素上，而不是移动真实鼠标或把用户当前前台 app 切走。

## macOS 实现路径

### 采集

项目文档明确说它读取 accessibility tree，也就是屏幕阅读器使用的结构。snapshot 会收集交互元素并分配 ref，例如 `@e1`、`@e5`。README 里的命令包括：

- `agent-cu snapshot -a Calculator -i -c`
- `agent-cu tree -a Finder`
- `agent-cu find 'role=button' -a Calculator`
- `agent-cu get-value @e5`
- `agent-cu text -a Calculator`

这说明它把 AX tree 作为 primary observation，而不是把 screenshot 作为 primary observation。

### 动作

README 中的 macOS 相关线索很直接：

- `agent-cu click @e5` 标注为 `AXPress, no focus steal`。
- `agent-cu type "hello" -s @e3` 标注为 `AXSetValue`。
- `agent-cu type "hello" -a Safari` 是 focused field 的 keyboard simulation。
- 坐标点击 `agent-cu click --x 500 --y 300 -a Finder` 被标注为 last resort。

因此可以推断其动作分层大致是：

1. 元素 ref / selector 命中 AX 节点。
2. 点击优先调用 `AXUIElementPerformAction(..., kAXPressAction)` 或相近 AX action。
3. 文本输入优先直接写 `kAXValueAttribute`。
4. 没有 AX 支持时，再退到坐标点击、键盘模拟等更容易抢焦点的方式。

Apple 官方文档对 `AXUIElementPerformAction` 的描述是“请求指定的 accessibility object 执行动作”。这类动作不是 HID 鼠标路径，因此不需要真实光标移动到元素中心，也天然更适合后台驱动。

## 它怎么实现“不和用户抢电脑”

`agent-computer-use` 的核心办法是“绕过真实鼠标/全局前台事件流”：

- 点击 ref 时走 AX action，而不是 `CGEventPost` 到全局 HID event tap。
- 输入到指定元素时走 AX set value，而不是把目标 app 激活后打字。
- Electron 应用走 CDP，例如 `JS element.click()`、`Input.insertText`、`JS scrollBy()`，同样避免真实鼠标和用户前台焦点。
- 只有坐标点击、面向 focused field 的键盘模拟等 fallback 才更接近传统全局输入。

所以它能“不抢电脑”的前提是：目标控件在 AX tree 或 CDP DOM tree 中可见、可定位、支持 action 或 value 设置。

## 截图方案能不能做到同样效果

单纯截图不能。截图只回答“哪里看起来像按钮”，不提供“把这个按钮按下但不移动真实鼠标”的通道。

如果截图方案的动作层是 `pyautogui`、`CGEventPost(.cghidEventTap)` 或普通 mouse warp + click，那么它一定会影响真实光标和前台目标，用户会感知到鼠标被拿走。这种方案最多可以通过以下方式降低干扰：

- 在单独显示器、虚拟显示器、VM 或独立用户会话中运行。
- 动作很快，点击后恢复鼠标位置。
- 截取 window screenshot，但动作仍然投递到真实桌面坐标。

但这些都不是严格的“不抢电脑”。要让截图路线也不抢，必须把“截图坐标”转换成某种后台动作，例如：

- 命中 AX 元素后使用 `AXPress`。
- 使用 `CGEvent.postToPid` 或更底层的 per-pid / SkyLight 路径。
- 对 Web/Electron 使用 CDP。

这时它已经不再是“纯截图方案”，而是“截图感知 + 后台派发”方案。

## 项目特点

- 确定性强：refs / selectors 比视觉坐标更稳定。
- token 成本低：无需每一步给模型大截图。
- 适合表单、原生控件、结构化桌面 app。
- 对 Electron 做了特别处理，自动接 CDP 是很实用的工程选择。
- 坐标点击被放在 fallback，说明作者也把它视为不够稳、也不够后台友好的路径。

## 局限

- AX tree 质量依赖目标 app。自绘 canvas、游戏、部分 WebView 或关闭 accessibility 的 Electron 页面会变差。
- `AXSetValue` 并不等价于真实输入事件。有些 app 需要 key event 才触发校验、autocomplete 或提交。
- CDP 自动重启 Electron app 可能改变 app 启动方式和安全面。
- 若 fallback 到坐标点击或 focused field keyboard simulation，就可能重新引入焦点争用。

## 本地源码复核补充

本地 clone 后复核路径：

- `research/computer-use-harness/_repos/agent-computer-use/cli/src/actions.rs`
- `research/computer-use-harness/_repos/agent-computer-use/cli/crates/agent-computer-use-macos/src/ax.rs`
- `research/computer-use-harness/_repos/agent-computer-use/cli/crates/agent-computer-use-macos/src/input.rs`
- `research/computer-use-harness/_repos/agent-computer-use/docs/src/app/background/page.mdx`

源码验证后需要把第一版判断收窄：`agent-computer-use` 不是“所有动作都后台安全”，而是“AX/CDP 能覆盖的动作后台安全”。官方 background 文档有一张很关键的表：

- Native app 中，single click 是 headless，方法是 `AXPress`。
- selector type 是 headless，方法是 `AXSetValue`。
- read text / snapshot / get value / move window / resize window / scroll-to-element 是 headless。
- key press、directional scroll 不是 headless，方法是 `CGEvent (needs focus)`。
- double-click、right-click、drag 不是 headless，使用 mouse simulation。
- screenshot 不是 headless，需要窗口 visible。
- Electron app 通过 CDP 时 click/type/key/scroll/read/snapshot 可以 headless。

`cli/src/actions.rs` 也验证了这个分层：single left click 会先 `platform.press(&press_sel)`，失败后记录“AXPress failed, falling back to coordinate click — requires window activation”，然后 `platform.activate(app_name)` 再坐标点击。type 也是先 `platform.set_value(...)`，验证 `AXValue` 是否写入成功；如果失败，则记录“using keyboard simulation — requires window activation”，再激活 app、点击字段、键盘模拟。

`agent-computer-use-macos/src/input.rs` 里还有一个值得注意的实现：`post_event_to_pid` 不是直接调用 Swift/ObjC 的 `CGEvent.postToPid`，而是把 raw field `CGEVENT_TARGET_UNIX_PROCESS_ID` 写入 CGEvent 后仍然 `event.post(CGEventTapLocation::HID)`。但项目文档仍明确说普通 key/scroll 需要 focus，因此对 harness 设计不能把它理解成 `cua-driver` 那种完整 per-pid keyboard contract。

## 对自研 harness 的启发

如果你只专注 macOS，`agent-computer-use` 给出的方向很明确：

1. 首先把 AX tree 做好，包括 refs、selector DSL、元素缓存、快照刷新。
2. action 层把 `AXPress`、`AXSetValue`、AX scroll 作为第一优先级。
3. 给每个动作结果明确标注 dispatch path：`ax_press`、`ax_set_value`、`cdp`、`global_pointer_fallback`。
4. 坐标点击只做 fallback，并且要让调用方知道它可能抢焦点。
5. Electron/Web 类 app 不要只依赖 AX，CDP 是更稳的补充。
6. 文档层面要像它一样列出每个动作是否 headless，不能只写“支持后台操作”。

## 资料来源

- [agent-computer-use 官网](https://www.agent-computer-use.dev/)
- [kortix-ai/agent-computer-use README](https://github.com/kortix-ai/agent-computer-use)
- [Apple AXUIElementPerformAction 文档](https://developer.apple.com/documentation/applicationservices/1462091-axuielementperformaction)
