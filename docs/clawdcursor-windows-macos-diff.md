# ClawdCursor Windows 与 macOS 实现差异梳理

调研日期：2026-07-03  
仓库：`research/windows-computer-use-repos/clawdcursor`  
当前提交：`ff51c5a fix(release): stage version-sync files from the script itself; complete v1.5.8 sync`

> 说明：已对本地浅克隆执行 `git pull --ff-only`，从 `0d9f205` 更新到 `ff51c5a`。本次分析基于源码与文档阅读，未在 Windows / macOS 双平台分别运行完整端到端流程。

## 总体判断

ClawdCursor 的设计不是试图把 Windows 和 macOS 的桌面自动化能力硬统一成一套底层机制，而是：

```text
统一对外工具协议 / agent loop / safety / MCP surface
              ↓
PlatformAdapter
              ↓
Windows: nut-js + PowerShell UIA bridge + Win32
macOS: nut-js + osascript/JXA + System Events + Swift helper + TCC
```

也就是说，它统一的是“agent 怎么看、怎么点、怎么验证”的产品语义，不统一的是 OS 后端。你理解的差异是对的：macOS 的 AX tree 与 Windows 的 UIA tree 在角色、权限、焦点、坐标和动作能力上都不是同一种东西，最多只能在上层归一化成相似的 `UiElement` / `WindowInfo`。

## 一张对照表

| 维度 | Windows | macOS | 能否完全统一 |
|---|---|---|---|
| Accessibility tree | UI Automation，PowerShell 持久 bridge 调 `UIAutomationClient` / `UIAutomationTypes` | AX，通过 `osascript -l JavaScript` 跑 JXA helper，依赖 System Events | 不能，只能归一化字段和 role |
| 权限模型 | 没有 macOS TCC 式 Accessibility / Screen Recording 弹窗；代码里 `checkPermissions()` 直接返回 true | 必须处理 TCC：Accessibility、Screen Recording；有 `clawdcursor grant` 和 native permission-check helper | 不能 |
| 截图 | `@nut-tree-fork/nut-js` 的 `screen.grab()` | Swift `screenshot-helper`，避免 ReplayKit CPU spin，并用于权限探测 | 不能 |
| 鼠标 | nut-js，但 Windows adapter 还要处理 DPI 物理/逻辑坐标与点击前前台窗口保护 | nut-js 鼠标事件可送达；Retina 下 mouse driver 使用逻辑 point | 部分能，上层可统一 click/drag |
| 键盘 | nut-js keyboard；`mod` 映射为 Ctrl | `osascript` + System Events；`mod` 映射为 Cmd | 只能统一快捷键语义，不能统一实现 |
| 窗口焦点 | UIA SetFocus 不够，必须 Win32 `SetForegroundWindow`、`AttachThreadInput`、`AllowSetForegroundWindow`，并验证 foreground | JXA/System Events 按 process/window 聚焦；受 Accessibility 权限影响 | 不能 |
| 窗口状态 | UIA WindowPattern + Win32 ShowWindow/PostMessage；UWP/ApplicationFrameHost 要特殊处理 | AX 属性和 traffic-light 按钮：`AXMinimized`、`AXZoomButton`、`AXCloseButton` | 不能 |
| App launch | UWP `shell:AppsFolder`、PowerShell `Start-Process`、Start Menu search fallback | `open -a`，失败后 Spotlight fallback | 不能 |
| Clipboard | PowerShell `Get-Clipboard` / `Set-Clipboard`，写入时 UTF-16LE encoded command | `pbpaste` / `pbcopy` | 可以统一接口 |
| OCR | Windows.Media.Ocr via PowerShell script | Apple Vision via Swift script | 只能统一结果 schema |
| Browser / Electron | UIA 经常只到 chrome 外壳，CDP 是必要 fallback | AX 对 Chrome/Electron 也可能稀疏，CDP 同样必要 | CDP 层可统一 |
| 坐标单位 | 截图/ocr/a11y 多为物理像素；nut-js mouse 在当前实现注释里需要特别处理 Windows 逻辑坐标/DPI | Retina：截图是物理像素，鼠标是逻辑 point | 不能，必须有平台坐标转换 |

## Windows 路线

Windows adapter 的路线是：

```text
截图/鼠标/键盘: @nut-tree-fork/nut-js
窗口/a11y: persistent PowerShell bridge
底层焦点: Win32 user32.dll
OCR: Windows.Media.Ocr
应用启动: UWP AppsFolder / Start-Process / Start Menu search
```

核心文件：

- `src/platform/windows.ts`
- `src/platform/ps-runner.ts`
- `scripts/ps-bridge.ps1`
- `scripts/ocr-recognize.ps1`

### 1. UIA 通过持久 PowerShell bridge

`ps-runner.ts` 常驻一个 `powershell.exe`，用 newline-delimited JSON 通信。这样 UIA assembly 只加载一次，避免每个 a11y 操作都承担 PowerShell 冷启动和 assembly load 成本。

`scripts/ps-bridge.ps1` 加载：

- `UIAutomationClient`
- `UIAutomationTypes`
- Win32 P/Invoke：`GetForegroundWindow`、`SetForegroundWindow`、`WindowFromPoint`、`AttachThreadInput` 等。

它提供的能力包括：

- 获取顶层窗口和 focused window UI tree。
- fuzzy find element。
- invoke / toggle / select / set-value / get-value。
- focus window。
- click 前根据坐标激活窗口。

这说明 Windows 上不能只靠 UIA pattern。UIA 能读树、能 Invoke，但真实键盘输入仍跟随全局 foreground window，所以必须处理 Win32 foreground lock。

### 2. Windows 的“焦点”是硬问题

Windows adapter 里有一段非常典型的现实问题：

UIA `SetFocus()` 只代表 accessibility focus，不保证后续 `SendInput` / nut-js 的键盘事件进入目标窗口。ClawdCursor 因此在 PowerShell bridge 里走完整链路：

```text
WindowPattern restore
SetFocus
ShowWindow(SW_RESTORE)
SetWindowPos topmost/notopmost
AttachThreadInput
AllowSetForegroundWindow
BringWindowToTop
SetForegroundWindow
GetForegroundWindow verify
Alt tap fallback
```

这和 macOS 完全不是一类问题。Windows 的 foreground lock 是做 Windows computer use 一定会撞到的坑。

### 3. 点击前要 `activate-at-point`

Windows `mouseClick()` 不是简单移动鼠标并点击。它会：

1. 把物理坐标转换成逻辑坐标。
2. 通过 `WindowFromPoint(x, y)` 找到该点所在窗口。
3. 若不是前台窗口，尝试 SetForegroundWindow。
4. 若命中 denylist 的 agent host / 自己窗口，则不激活，避免把输入打回 agent 宿主。
5. 返回 activation verdict，供上层阻止“焦点没切成功但继续输入”的危险流程。

这是 Windows 上非常重要的防错设计：截图时看到的目标窗口和点击时实际接收输入的窗口可能不是同一个。

### 4. DPI 与坐标空间是 Windows 特有大坑

Windows 里 `screen.grab()` 返回物理像素，而 `System.Windows.Forms.Screen.Bounds` 返回 DPI-scaled logical pixels。ClawdCursor 用两者比出 `dpiRatio`。

Windows adapter 注释里强调：调用方传入的 a11y/OCR/screenshot 坐标是物理像素，但 nut-js mouse 和 `WindowFromPoint` 在它的运行环境下使用逻辑坐标，所以 mouse entry point 会做：

```text
physical → logical = coord / dpiRatio
```

这类处理不能和 macOS 混成一套规则。macOS Retina 也是物理/逻辑双坐标，但鼠标、AX、截图的关系不同。

### 5. UWP / Store app 需要单独路线

Windows app launch 分三层：

1. UWP：`explorer.exe shell:AppsFolder\<id>`
2. classic app：PowerShell `Start-Process`
3. fallback：Start Menu search，按 Win 键、输入应用名、回车

UWP/ApplicationFrameHost 还影响窗口状态控制：直接 `ShowWindow` 可能 no-op，所以代码优先用 UIA `WindowPattern.SetWindowVisualState()`。

## macOS 路线

macOS adapter 的路线是：

```text
截图: Swift screenshot-helper
权限: Swift permission-check + TCC
窗口/a11y: osascript -l JavaScript + System Events / AX
鼠标: nut-js
键盘: osascript + System Events
OCR: Apple Vision via Swift
应用启动: open -a / Spotlight
```

核心文件：

- `src/platform/macos.ts`
- `scripts/mac/*.jxa`
- `native/Sources/ScreenshotHelper/main.swift`
- `native/Sources/PermissionCheck/main.swift`
- `scripts/mac/ocr-recognize.swift`

### 1. TCC 决定 macOS 不可能像 Windows 那样“免配置”

macOS 有两个关键权限：

- Accessibility：读 AX tree、System Events 键盘/窗口控制。
- Screen Recording：截图。

`checkPermissions()` 会实际 probe：

- 用 JXA 访问 frontmost process/window 测 Accessibility。
- 用 `screenshot-helper` 截一张临时图测 Screen Recording。

`requestPermissions()` 会运行 native `permission-check` 触发系统权限弹窗。这个差异无法通过 MCP schema 抹平；产品上必须提供 `clawdcursor grant` 这样的引导。

### 2. macOS 的 AX tree 通过 JXA 获取

ClawdCursor 没有在 Node 里直接调 AX API，而是用：

```text
osascript -l JavaScript scripts/mac/get-screen-context.jxa
osascript -l JavaScript scripts/mac/find-element.jxa
osascript -l JavaScript scripts/mac/invoke-element.jxa
```

JXA 返回的数据再被 `normalizeElement()` 映射成统一的 `UiElement`。

macOS 元素字段天然不同，例如：

- `AXRole` / `AXSubrole`
- `AXDescription`
- `AXValue`
- `AXSecureTextField`
- `AXMinimized`
- `AXZoomButton`

所以项目在 `ui-map-normalize.ts` 里专门把 AX role 同 UIA role 做归一化，比如：

- `AXTextField` / `AXTextArea` → `input`
- `AXLink` → `link`
- `AXCheckBoxCell` → `checkbox`
- `AXTable` / `AXOutline` → `list`

这说明上层可以统一“input/button/link/listitem”，但底层 role vocabulary 必须平台分支。

### 3. macOS 键盘不用 nut-js，而是 System Events

`macos.ts` 里键盘动作通过 AppleScript：

```text
tell application "System Events" to keystroke ...
tell application "System Events" to key code ...
```

原因在文件注释里写得很直接：macOS 上 helper 的 CGEvent 键盘会被 TCC 挡，System Events 是更可靠的路线。鼠标仍使用 nut-js，因为 nut-js mouse events 可以送达。

因此跨平台快捷键只能统一在语义层，例如 `mod+s`：

- Windows：`ctrl+s`
- macOS：`cmd+s`

不能统一到底层 key injection。

### 4. macOS 截图需要 native helper

macOS adapter 不直接用 nut-js 截图作为主路线，而是寻找：

```text
native/ClawdCursor.app/Contents/MacOS/screenshot-helper
node_modules/.clawdcursor/ClawdCursor.app/Contents/MacOS/screenshot-helper
~/.clawdcursor/ClawdCursor.app/Contents/MacOS/screenshot-helper
```

缺失时会报出构建指引：`cd native && ./build.sh`。这也是为什么 macOS install 需要 Xcode Command Line Tools，Windows 则不需要。

### 5. macOS 窗口状态没有 Windows 的 HWND 语义

macOS window 操作用 AX/System Events：

- close：点击 `AXCloseButton`
- minimize：设置 `AXMinimized`
- maximize：点击 `AXZoomButton`
- normal：取消 `AXMinimized`

这和 Windows 的 HWND / ShowWindow / WindowPattern 完全不同。特别是 macOS “maximize”更像 zoom/fullscreen 语义，不等价于 Windows `SW_MAXIMIZE`。

## 项目如何“统一”这些差异

### 1. 用 PlatformAdapter 统一能力入口

`src/platform/{windows,macos,linux}.ts` 都实现同一组接口：

- `getScreenSize`
- `listDisplays`
- `screenshot`
- `screenshotRegion`
- `listWindows`
- `getActiveWindow`
- `focusWindow`
- `setWindowState`
- `setWindowBounds`
- `getUiTree`
- `findElements`
- `invokeElement`
- `mouseClick`
- `typeText`
- `keyPress`
- `readClipboard`
- `writeClipboard`
- `launchApp`

这层是工程上最值得借鉴的：上层不要关心 PowerShell、JXA、Swift、Win32，而只关心“我需要窗口列表、UI tree、点击、输入、验证”。

### 2. 用 role normalization 统一 UIA / AX 词表

Windows 返回 `ControlType.Button`、`ControlType.Edit`、`ControlType.Hyperlink`。macOS 返回 `AXButton`、`AXTextField`、`AXLink`。

ClawdCursor 把这些归一化为：

```text
button / input / link / checkbox / list / listitem / tab / text
```

这是必要但不充分的统一。它能帮 agent 选择动作，但不能保证动作实现一致。例如：

- UIA Button 可能有 `InvokePattern`。
- AXButton 可能需要 AXPress / System Events click。
- 某些 Electron/WebView 控件两边 accessibility tree 都可能稀疏。

### 3. 用坐标转换层统一“模型看到的图”和“系统接收的点”

`coord-scale.ts` 明确区分：

- image space：模型看到的 1280 宽截图坐标。
- screen space：OS mouse driver 接收的坐标。

关键差异：

- macOS：mouse driver 使用 logical points。
- Windows/Linux：上层 image scale 先映射到 physical；Windows adapter 内部再按 `dpiRatio` 处理物理/逻辑转换。

结论是：不要把“坐标”当成跨平台 primitive。应该把坐标标注清楚：

```text
image coords / physical screen coords / logical mouse coords / viewport coords
```

### 4. 用 CDP 补 browser / Electron 的不可统一区

`src/tools/a11y.ts` 在 a11y tree 稀疏、且当前窗口是浏览器/CDP 已连接时，会追加 `BROWSER DOM (via CDP)`。

这对 Windows 特别重要，因为 Edge/Chrome UIA 常停在 browser chrome 外壳，看不到页面内部。macOS AX 对 Chrome/Electron 也会遇到类似稀疏问题。CDP 是少数能跨 OS 统一的强语义后端。

不过 CDP 坐标是 viewport-relative，不是屏幕绝对坐标，工具输出会明确标注，避免 agent 直接拿来当 screen coords。

## 不可强行统一的系统差异

1. **权限模型不可统一**
   - Windows 默认可截图、输入、读 UIA。
   - macOS 必须获得 Accessibility / Screen Recording。

2. **a11y tree 不可统一**
   - UIA 有 ControlType、AutomationId、NativeWindowHandle、Pattern。
   - AX 有 AXRole、AXSubrole、AXDescription、AXValue、TCC gate。

3. **输入投递不可统一**
   - Windows 键鼠本质跟 foreground window 和 SendInput 相关。
   - macOS 键盘要走 System Events，鼠标可以走 nut-js。

4. **窗口身份不可统一**
   - Windows 有 HWND、PID、ApplicationFrameHost、UWP。
   - macOS 主要是 application process + window index/title + AX attributes。

5. **坐标不可统一**
   - Windows 有 DPI virtualization、多显示器、physical/logical 混合。
   - macOS 有 Retina physical pixel / logical point。

6. **启动应用不可统一**
   - Windows 有 exe、UWP AppUserModelID、Start Menu search。
   - macOS 有 bundle name、`open -a`、Spotlight。

7. **窗口状态语义不可统一**
   - Windows maximize/minimize/restore/close 是 HWND/UIA WindowPattern 语义。
   - macOS maximize/zoom/fullscreen 语义和 Windows 并不等价。

## 对你做自己的 Windows CLI/MCP 的启发

如果目标是 Windows-only，不必照搬 ClawdCursor 的 macOS 复杂度。应该重点借鉴 Windows 侧这些设计：

1. **保持持久 UIA bridge**
   - 无论你用 C#、Rust、TS+PowerShell，都不要每次 action 冷启动 UIA。
   - 常驻进程维护 element registry、window cache、snapshot generation。

2. **不要把 UIA SetFocus 当成真实焦点**
   - 动作前后都要验证 foreground window。
   - 对会输入文本的操作尤其要严格，否则容易把内容打到终端、agent host 或错误窗口。

3. **点击前做 activate-at-point**
   - `WindowFromPoint` 找该点窗口。
   - denylist agent host / 自己窗口。
   - 返回 activation verdict，上层据此决定是否继续键盘输入。

4. **坐标必须显式分层**
   - `screenshot_physical`
   - `uia_bounds`
   - `mouse_logical`
   - `image_1280`
   - `cdp_viewport`

5. **UWP / Store app 单独处理**
   - 保留 `shell:AppsFolder\<id>`。
   - 窗口状态优先 UIA WindowPattern，再 fallback Win32。

6. **把 CDP 当作一级后端**
   - Windows 上大量“桌面应用”其实是 WebView2/Electron。
   - UIA tree 稀疏时，不要直接退到 OCR；先检测 webview/browser 并尝试 CDP。

7. **MCP 工具要统一，后端不用统一**
   - 对外可以是 `snapshot`、`find`、`act`、`wait`。
   - 内部按 target source 分派：UIA / Win32 / CDP / OCR / coordinate。

## 最简架构建议

```text
wcu.exe / wcu-mcp
  ├─ MCP stdio surface
  ├─ CLI surface
  ├─ Session state
  │   ├─ windows
  │   ├─ snapshots
  │   ├─ element leases
  │   └─ coordinate spaces
  ├─ Windows backend
  │   ├─ UIA provider
  │   ├─ Win32 focus/input provider
  │   ├─ screenshot provider
  │   ├─ CDP provider
  │   └─ OCR provider
  └─ Safety/verification
      ├─ foreground guard
      ├─ stale element guard
      ├─ secure field redaction
      └─ post-action verify
```

从 ClawdCursor 的跨平台实现看，最重要的经验不是“找到一个跨平台库一把梭”，而是建立一个稳定的上层语义，然后接受底层平台差异。Windows 版应该把 UIA、Win32 foreground、DPI、UWP、CDP 作为一等公民，而不是把它们藏在一个泛化的 `click(x,y)` 后面。
