# Computer Use 派发方式入门

这份文档解释一个 computer use harness 里最容易混淆、但最关键的概念：**派发**。

## 1. 先建立心智模型

Computer use 一般分成两件事：

- Observation：agent 怎么“看见”当前界面，例如 screenshot、AX tree、DOM tree。
- Dispatch：agent 决定要点击/输入/滚动后，harness 怎么把这个动作真正送到目标 app。

**截图/AX tree 是眼睛，派发方式是手。**  
一个 harness 会不会抢用户电脑，主要不是由“怎么看”决定，而是由“动作怎么派发”决定。

可以把 macOS 桌面想成一栋办公楼：

- 用户当前正在用的 app 是大厅里当前打开麦克风的办公室。
- 真实鼠标键盘是整栋楼唯一一套公共遥控器。
- 每个 app 也有自己的内部电话、邮箱、接口。
- 派发方式就是：你是抢公共遥控器，还是打目标办公室的内部电话，还是直接调用目标按钮的内部接口。

## 2. 全局 HID / 真实鼠标键盘派发

典型路径：

```text
agent -> CGEventPost(kCGHIDEventTap) / CGWarpMouseCursorPosition
      -> WindowServer
      -> 当前前台 app / 屏幕坐标下的窗口
```

代表项目：`usecomputer` 的 macOS 主路径。

底层直觉：

- 这最像真人操作。
- 鼠标移动、点击、键盘输入、拖拽都通过系统全局事件流。
- 事件进入当前 frontmost app，或者进入屏幕坐标下 WindowServer 命中的窗口。

优点：

- 通用性最高。
- 复杂拖拽、游戏、Blender、Unity、3D viewport、自绘 canvas 往往只有这条路最可靠。
- 对 vision-only 模型最直接：看图，算坐标，点坐标。

缺点：

- 会移动真实鼠标。
- 会把键盘输入送进当前焦点 app。
- 用户同时用电脑时，agent 和用户会互相干扰。
- 容易切窗口、改变 frontmost app、触发 Space 跳转。

通俗说：这相当于 agent 抢过你手里的鼠标键盘亲自操作。它有效，但会抢电脑。

## 3. AX action 派发

典型路径：

```text
agent -> AXUIElementPerformAction(element, "AXPress")
      -> 目标控件自己执行 press
```

代表项目：`agent-computer-use`、`cua-driver`、`open-codex-computer-use`。

底层直觉：

- macOS Accessibility API 把 UI 元素暴露成 `AXUIElement`。
- 按钮、菜单项、checkbox 等元素可能支持 `AXPress`、`AXShowMenu`、`AXConfirm` 等 action。
- harness 不需要移动鼠标，只要请求目标元素执行 action。

优点：

- 通常不需要目标 app frontmost。
- 通常不移动真实 cursor。
- 对按钮、菜单、原生控件很稳定。
- 比截图坐标更确定，因为目标是元素，不是像素。

缺点：

- 依赖目标 app 暴露好的 AX tree。
- 自绘控件、游戏、canvas、部分 WebView 可能只有一个大区域，没有可点击语义。
- 有些元素不声明 action，或 action 返回成功但 UI 实际没变化。
- 双击、拖拽、复杂手势没有天然 AX 等价物。

通俗说：这不是 agent 去屏幕上按按钮，而是给按钮打内部电话：“请你执行按下动作”。

## 4. AX set value 派发

典型路径：

```text
agent -> AXUIElementSetAttributeValue(textField, "AXValue", "hello")
```

底层直觉：

- 不模拟键盘。
- 直接改目标文本框的 accessibility value。
- 类似直接把表格单元格内容改成某个值。

优点：

- 不需要真实键盘焦点。
- 不会把文字打到用户当前 app。
- 对表单填写很快。
- 对后台 text field 很有用。

缺点：

- 不等价于真实用户输入。
- 可能不触发 `onInput`、`onKeyDown`、autocomplete、校验、搜索建议。
- 回车提交、IME composition、shortcut 等语义无法通过 set value 表达。
- 对 Web/Electron 输入框经常需要 CDP 或 key event 补充。

通俗说：它不是“打字”，而是“直接改字段值”。快，但有时 app 不知道用户刚刚输入过。

## 5. `CGEvent.postToPid` 派发

典型路径：

```text
agent -> CGEvent.postToPid(targetPid)
      -> 目标 app 的事件队列
```

代表项目：`open-codex-computer-use` 大量使用 public `postToPid`；`cua-driver` 也把它作为 fallback 或公共 API 层的一部分。

底层直觉：

- 不把事件广播给当前前台 app。
- 尝试把键盘/鼠标/滚动事件送到指定 pid。
- 比 HID tap 更像“给目标办公室寄信”。

优点：

- 键盘事件尤其有用。
- 通常不移动真实鼠标。
- 通常不改变 frontmost app。
- 可以让 agent 给后台 app 发按键。

缺点：

- macOS 和目标 app 不保证所有事件都接受。
- 鼠标事件比键盘事件更不稳定。
- Chromium、WebGL、游戏、自绘 viewport 可能过滤 synthetic event。
- app 收到事件也可能不把它当成 trusted user input。

通俗说：这像把事件投递到指定 app 的邮箱。邮箱可能收，也可能拒收；收了也不一定当成真人操作。

## 6. SkyLight / `SLEventPostToPid` 私有派发

典型路径：

```text
agent -> SkyLight private SPI
      -> SLEventPostToPid / auth message / window-local stamping
      -> 目标 app / WindowServer 内部路径
```

代表项目：`cua-driver`。

底层直觉：

- SkyLight 是 macOS WindowServer 相关的私有框架。
- `cua-driver` 通过 `dlopen` / `dlsym` 解析私有符号，例如 `SLEventPostToPid`。
- 它还会给事件附加 authentication message、窗口 local point、focus-without-raise 等信息。
- 目标是让后台 app 收到更接近“可信输入”的事件，同时不 raise 窗口、不移动真实鼠标。

优点：

- 比 public `postToPid` 更强。
- 对 Chromium/Electron 背景输入更实用。
- 可以支持 pixel click 到非 AX surface。
- 是 no-focus + 更高通用性的关键工程路线。

缺点：

- 使用 private SPI，macOS 版本兼容风险更高。
- 实现复杂，调试困难。
- 仍然不是万能。Blender、Unity、游戏、某些 viewport 仍可能只接受 HID tap。
- 由于不是公开稳定 API，产品化要准备降级策略。

通俗说：这是走大楼内部的特殊通道，把事件送到目标办公室，还尽量不惊动大厅里的用户。

## 7. CDP / DOM 派发

典型路径：

```text
agent -> Chrome DevTools Protocol
      -> DOM click / Input.insertText / Input.dispatchKeyEvent / JS scroll
```

代表项目：`agent-computer-use` 对 Electron 的 CDP 支持，`cua-driver` 的 browser/page 工具思路。

底层直觉：

- 对浏览器或 Electron，不一定要通过 macOS 桌面事件。
- 可以直接连接 Chromium DevTools Protocol。
- 在浏览器引擎层操作 DOM、输入文本、执行 JS、读取页面结构。

优点：

- 不移动真实鼠标。
- 不依赖 macOS frontmost。
- 对 Web app 语义强，通常比 AX tree 更接近真实 DOM。
- 很适合浏览器、Electron、Tauri/WebView 类目标。

缺点：

- 只适合 Web/Chromium/WebKit 类 app。
- 需要 debugging port / inspector 权限。
- 真实 user activation、拖拽、文件选择、安全敏感输入仍可能有差异。
- 对原生 macOS app 没用。

通俗说：不是在屏幕上点网页，而是直接进网页引擎后台说：“这个 DOM 元素 click 一下”。

## 8. 为什么有些派发方式可以 no focus

no focus 通常希望保持：

- 用户当前 frontmost app 不变。
- 真实 cursor 不动。
- 目标窗口不 raise。
- 当前 Space 不跳转。

AX action、AX set value、CDP、部分 `postToPid` / SkyLight 可以做到，是因为它们绕开了“用户那套公共鼠标键盘”。

它们把动作送到：

- 指定 AX element。
- 指定 app pid。
- 指定 DOM/runtime。
- 指定窗口事件通道。

所以它们理论上能和用户当前操作并行。

全局 HID 做不到这一点，因为它使用的是整个桌面共享的真实输入通道。

## 9. 为什么项目还要使用会抢电脑的派发方式

因为后台派发不是万能的。真实 app 的 UI 很不统一。

常见原因：

- 目标没有可用 AX 元素，例如 canvas、游戏、视频区域、自绘界面。
- `AXPress` 不等于真实点击，有些控件返回成功但没效果。
- `AXSetValue` 不触发业务逻辑，字段看起来变了，但 app 没跑输入事件。
- `postToPid` 被 app、renderer 或引擎过滤。
- 复杂手势必须像真人，例如拖拽、绘图、3D viewport、游戏操作。
- 如果 agent 运行在 VM / 独立桌面里，全局 HID 反而是最简单、最通用、最合理的路径。

所以一个成熟 harness 不应该只有一种派发方式，而应该是分层 router：

```text
优先：AX / CDP / postToPid / SkyLight
失败：尝试更接近真实输入的路径
最后：全局 HID，必须明确告诉用户这会抢电脑
```

## 10. 记忆口诀

- 截图是眼睛，不是手。
- AXPress 是直接让按钮自己按下。
- AXSetValue 是直接改字段值。
- postToPid 是把事件寄给指定 app。
- SkyLight 是更底层、更强但更脆的指定投递。
- HID tap 是抢过真实鼠标键盘操作。
- CDP 是绕过桌面，直接操作网页/Chromium 引擎。

## 11. 对 harness 的建议

建议每个 action 都返回实际派发路径：

```json
{
  "ok": true,
  "dispatch": "ax_press",
  "background_safe": true,
  "cursor_moved": false,
  "frontmost_changed": false,
  "fallback_used": false
}
```

如果降级到真实鼠标键盘：

```json
{
  "ok": true,
  "dispatch": "hid_click",
  "background_safe": false,
  "cursor_moved": true,
  "frontmost_changed": true,
  "fallback_used": true
}
```

这样 agent 和用户都能知道：这一步到底是后台安全操作，还是开始碰用户电脑了。

