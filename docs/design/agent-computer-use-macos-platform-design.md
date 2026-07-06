# ADH macOS 平台专属设计

日期：2026-07-06

本文展开主设计文档里“不强制共享”的 macOS 部分：

- macOS 具体工具数量
- macOS action path
- macOS 诊断字段
- macOS 权限模型
- macOS 启动和 capture 技术

macOS 端采用固定架构：

```text
adh CLI / MCP / Robot library
        ↓ LaunchServices + local IPC
ADH.app
        ├─ Session Agent
        ├─ macOS Native Backend
        ├─ Permission Onboarding UI
        └─ Event Log Writer
```

所有 Accessibility、Screen Recording、ScreenCaptureKit、AX action、CGEvent 调用都在 `ADH.app` 内执行。`adh` CLI 不直接触发 TCC 敏感 API。

## 1. macOS 工具表

macOS 第一版暴露 22 个工具。工具名和语义固定，底层 action path 由 backend 选择并写入日志。

### 1.1 基础状态工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `macos.status` | 返回 ADH.app、IPC、权限、前台 app 状态 | `ADH.app` | Bundle、NSRunningApplication、TCC probes |
| `macos.apps.list` | 枚举运行中 app | `ADH.app` | NSWorkspace |
| `macos.windows.list` | 枚举窗口 | `ADH.app` | CGWindowListCopyWindowInfo + AX |
| `macos.frontmost.get` | 获取前台 app/window | `ADH.app` | NSWorkspace + AX |
| `macos.cursor.get` | 获取鼠标位置 | `ADH.app` | CGEvent / NSEvent |

### 1.2 观察工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `macos.observe` | 返回截图、AX tree、窗口状态、坐标映射 | `ADH.app` | AX + ScreenCaptureKit |
| `macos.tree.get` | 只返回 AX tree | `ADH.app` | AXUIElement |
| `macos.element.inspect` | 根据 element token 读取详情 | `ADH.app` | AXUIElementCopyAttributeValue |
| `macos.screenshot.window` | 截取指定窗口 | `ADH.app` | ScreenCaptureKit / CGWindow image |
| `macos.screenshot.display` | 截取指定显示器 | `ADH.app` | ScreenCaptureKit |
| `macos.ocr.region` | 对区域做 OCR | `ADH.app` 调度 helper | Vision framework 或 helper OCR |

### 1.3 动作工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `macos.click` | 点击元素或坐标 | `ADH.app` | AXPress / CGEvent / foreground assist |
| `macos.double_click` | 双击元素或坐标 | `ADH.app` | CGEvent |
| `macos.type_text` | 输入文本 | `ADH.app` | AXSetValue / CGEvent keyboard |
| `macos.key_press` | 按键组合 | `ADH.app` | CGEvent keyboard |
| `macos.scroll` | 滚动元素或区域 | `ADH.app` | AXScroll / CGEvent scroll |
| `macos.drag` | 拖拽 | `ADH.app` | CGEvent mouse drag |
| `macos.set_value` | 设置输入框值 | `ADH.app` | AXValue attribute |
| `macos.invoke` | 触发按钮、菜单项等默认动作 | `ADH.app` | AXPress / AXConfirm / AXShowMenu |
| `macos.focus_window` | 激活 app/window | `ADH.app` | NSRunningApplication.activate + AXRaise |
| `macos.launch_app` | 启动 app | `ADH.app` | NSWorkspace / LaunchServices |

### 1.4 授权和诊断工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `macos.permission.status` | 输出 TCC、签名、bundle、路径状态 | `ADH.app` | AXIsProcessTrusted + CGPreflight |
| `macos.permission.grant` | 打开 onboarding UI 并触发系统授权 | `ADH.app` | AX prompt + CGRequest + Settings URL |
| `macos.permission.repair` | 重置当前 bundle id 的 TCC 记录 | `ADH.app` | tccutil reset |

## 2. macOS action path

macOS action path 必须写入每一个 action log。path 不对外承诺跨平台一致，只承诺上层事件语义一致。

### 2.1 action path 命名

```text
macos.ax.press
macos.ax.set_value
macos.ax.focus
macos.ax.raise
macos.ax.scroll
macos.ax.show_menu
macos.cg_event.mouse
macos.cg_event.keyboard
macos.cg_event.scroll
macos.cg_event.drag
macos.screencapturekit.display
macos.screencapturekit.window
macos.cg_window.image
macos.launchservices.open
macos.nsworkspace.activate
macos.tcc.preflight
macos.tcc.request
macos.tcc.reset
macos.vision.ocr
```

### 2.2 action path 选择规则

点击：

```text
target has AXPress
  → macos.ax.press

target has stable frame but no AXPress
  → macos.cg_event.mouse

target is inside inactive app
  → macos.nsworkspace.activate
  → macos.ax.raise
  → macos.ax.press or macos.cg_event.mouse
```

输入文本：

```text
target supports AXValue and editable
  → macos.ax.set_value

target is secure field
  → macos.cg_event.keyboard

target lacks AXValue
  → macos.cg_event.keyboard
```

滚动：

```text
target supports AXScroll
  → macos.ax.scroll

target lacks AXScroll but has visible frame
  → macos.cg_event.scroll
```

截图：

```text
window capture requested and ScreenCaptureKit works
  → macos.screencapturekit.window

display capture requested
  → macos.screencapturekit.display

ScreenCaptureKit window route unavailable
  → macos.cg_window.image
```

启动：

```text
bundle id provided
  → macos.launchservices.open

path provided
  → macos.launchservices.open

already running but not active
  → macos.nsworkspace.activate
```

## 3. macOS 诊断字段

`macos.status`、`adh doctor --json`、`adh grant --status --json` 使用同一套诊断模型。macOS 字段不要求 Windows 也存在。

```json
{
  "platform": "macos",
  "app_identity": {
    "bundle_id": "dev.adh.agent",
    "display_name": "ADH",
    "bundle_path": "/Applications/ADH.app",
    "executable_path": "/Applications/ADH.app/Contents/MacOS/adh",
    "stable_install_location": true,
    "code_signature": {
      "signed": true,
      "team_id": "ABCDE12345",
      "hardened_runtime": true,
      "notarized": true,
      "stapled": true,
      "developer_id_application": true
    }
  },
  "permissions": {
    "accessibility": {
      "granted": true,
      "runtime_preflight": true,
      "prompt_available": true,
      "settings_url": "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
    },
    "screen_recording": {
      "granted": true,
      "runtime_preflight": true,
      "request_available": true,
      "settings_url": "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    }
  },
  "ipc": {
    "socket_path": "~/Library/Application Support/ADH/adh.sock",
    "reachable": true,
    "protocol_version": "1"
  },
  "runtime": {
    "pid": 1234,
    "arch": "arm64",
    "macos_version": "15.5",
    "main_display_id": 1,
    "spaces_visible": true
  },
  "capture": {
    "screencapturekit_available": true,
    "window_capture_available": true,
    "display_capture_available": true,
    "last_probe": "passed"
  },
  "accessibility": {
    "ax_tree_available": true,
    "frontmost_app_readable": true,
    "last_probe": "passed"
  },
  "next_action": null,
  "ready": true
}
```

必填 macOS 诊断字段：

- `app_identity.bundle_id`
- `app_identity.bundle_path`
- `app_identity.stable_install_location`
- `app_identity.code_signature.signed`
- `permissions.accessibility.granted`
- `permissions.screen_recording.granted`
- `ipc.reachable`
- `capture.last_probe`
- `accessibility.last_probe`
- `ready`
- `next_action`

`next_action` 固定枚举：

```text
install_stable_app
codesign_release_app
open_accessibility_settings
open_screen_recording_settings
restart_app_after_screen_recording
repair_tcc_identity
start_app_agent
none
```

## 4. macOS 权限模型

macOS 权限主体固定为 `ADH.app`。

### 4.1 release identity

```text
Bundle id: dev.adh.agent
Display name: ADH
Install path priority:
  1. /Applications/ADH.app
  2. ~/Applications/ADH.app
Socket: ~/Library/Application Support/ADH/adh.sock
Logs: ~/Library/Logs/ADH/
Data: ~/Library/Application Support/ADH/
```

### 4.2 dev identity

```text
Bundle id: dev.adh.agent.dev
Display name: ADH Dev
Install path:
  ~/Applications/ADH Dev.app
Socket: ~/Library/Application Support/ADH Dev/adh-dev.sock
Logs: ~/Library/Logs/ADH Dev/
Data: ~/Library/Application Support/ADH Dev/
```

### 4.3 权限边界

| 权限 | release 主体 | dev 主体 | 触发方式 | 验证方式 |
|---|---|---|---|---|
| Accessibility | `ADH.app` | `ADH Dev.app` | `AXIsProcessTrustedWithOptions(prompt=true)` | AX tree probe + AX action probe |
| Screen Recording | `ADH.app` | `ADH Dev.app` | `CGRequestScreenCaptureAccess()` | ScreenCaptureKit screenshot probe |
| Automation / Apple Events | 不进入 M0-M4 | 不进入 M0-M4 | 不触发 | 不检查 |
| Input Monitoring | 不进入 M0-M4 | 不进入 M0-M4 | 不触发 | 不检查 |

### 4.4 授权命令

release：

```bash
adh grant
adh grant --status --json
adh grant --open accessibility
adh grant --open screen-recording
adh grant --repair
```

dev：

```bash
adh dev grant
adh dev doctor
adh dev reset-tcc
```

`adh grant --repair` 执行：

```bash
tccutil reset Accessibility dev.adh.agent
tccutil reset ScreenCapture dev.adh.agent
```

`adh dev reset-tcc` 执行：

```bash
tccutil reset Accessibility dev.adh.agent.dev
tccutil reset ScreenCapture dev.adh.agent.dev
```

## 5. macOS 启动技术

### 5.1 release 启动

```text
adh CLI
  → find /Applications/ADH.app or ~/Applications/ADH.app
  → LaunchServices open ADH.app
  → wait for socket ~/Library/Application Support/ADH/adh.sock
  → send command over local IPC
```

release 启动失败时的处理：

| 失败 | next_action |
|---|---|
| 找不到稳定 app | `install_stable_app` |
| app 未签名或签名错误 | `codesign_release_app` |
| socket 不存在 | `start_app_agent` |
| socket 存在但协议不匹配 | `start_app_agent` |
| TCC 权限绑定旧副本 | `repair_tcc_identity` |

### 5.2 dev 启动

```text
adh dev ...
  → find ~/Applications/ADH Dev.app
  → LaunchServices open ADH Dev.app
  → wait for socket ~/Library/Application Support/ADH Dev/adh-dev.sock
  → send command over local IPC
```

dev 启动失败时的处理：

| 失败 | next_action |
|---|---|
| 找不到 ADH Dev.app | `adh dev install-macos` |
| Debug binary 缺失 | `adh dev build-macos` |
| TCC 缺失 | `adh dev grant` |
| socket 不可达 | `adh dev restart-app` |

## 6. macOS capture 技术

### 6.1 capture 路由

```text
window screenshot
  → ScreenCaptureKit window stream
  → fallback: CGWindowListCreateImage

display screenshot
  → ScreenCaptureKit display stream

observe
  → AX tree
  → ScreenCaptureKit screenshot
  → coordinate transform
  → merged observation
```

### 6.2 capture 输出

```json
{
  "capture": {
    "path": "macos.screencapturekit.window",
    "target": {
      "kind": "window",
      "window_id": 12345,
      "pid": 678
    },
    "image": {
      "artifact_id": "art_shot_001",
      "width": 1512,
      "height": 982,
      "scale_factor": 2.0,
      "color_space": "sRGB"
    },
    "coordinates": {
      "screen_origin": {"x": 0, "y": 0},
      "window_origin": {"x": 120, "y": 80},
      "logical_to_physical": 2.0
    }
  }
}
```

## 7. macOS 日志要求

每个 action log 必须记录：

```json
{
  "platform": "macos",
  "action": "click",
  "action_path": "macos.ax.press",
  "target": {
    "element_token": "e_123",
    "role": "AXButton",
    "title": "OK"
  },
  "permission_state": {
    "accessibility": true,
    "screen_recording": true
  },
  "dispatch": {
    "pid": 1234,
    "bundle_id": "com.apple.TextEdit",
    "frontmost_before": false,
    "frontmost_after": true
  },
  "result": {
    "status": "ok",
    "verification": "post_observe_changed"
  }
}
```

## 8. macOS 不进入 M0-M4 的内容

以下能力不进入 M0-M4：

- CDP browser backend
- Apple Events / osascript automation
- Input Monitoring 权限
- kernel extension / driver
- remote control over network
- hidden background control for apps that reject AX and CGEvent

