# ADH Windows 平台专属设计

日期：2026-07-06

补充分层：2026-07-09

本文展开主设计文档里“不强制共享”的 Windows 平台能力部分：

- Windows 具体工具数量
- Windows action path
- Windows 诊断字段
- Windows 权限模型
- Windows 启动和 capture 技术

本文保持为 Windows 平台总览，不承载全部工程落地细节。Windows 侧的新增分层文档如下：

- `agent-computer-use-windows-runtime-design.md`
  - runtime 进程边界、`native/windows` 目录、daemon / driver / protocol / session 职责。
- `agent-computer-use-windows-dispatch-design.md`
  - background / foreground contract、action rung、silent-drop 矩阵、坐标空间、dispatch 日志。
- `agent-computer-use-windows-dev-release-design.md`
  - dev identity、doctor/repair、Windows smoke、release artifacts、签名与 CI gate。

Windows 端采用固定架构：

```text
adh.exe CLI / MCP / Robot library
        ↓ named pipe
adhd.exe
        ├─ Session Daemon
        ├─ Policy + Event Log Writer
        └─ launches / supervises
             ↓
        adh-windows-driver.exe
             ├─ UIA / MSAA
             ├─ HWND / Win32
             ├─ WGC / PrintWindow
             └─ SendInput / PostMessage
```

Windows 没有 macOS TCC app bundle 权限模型。Windows 稳定身份由签名 exe、安装路径、当前用户 session、integrity level、named pipe ACL 和 UIAccess/UIPI 诊断共同保证。

## 1. Windows 工具表

Windows 第一版暴露 28 个工具。工具名和语义固定，底层 action path 由 `adh-windows-driver.exe` 选择并写入日志。action path 的选择 contract 不在工具表中展开，见 `agent-computer-use-windows-dispatch-design.md`。

### 1.1 基础状态工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `windows.status` | 返回 daemon、driver、权限、桌面状态 | `adhd.exe` + driver | Win32 + UIA diagnostics |
| `windows.apps.list` | 枚举进程和可见 app | driver | EnumProcesses / UIA / shell |
| `windows.windows.list` | 枚举窗口 | driver | EnumWindows / DwmGetWindowAttribute |
| `windows.frontmost.get` | 获取前台窗口 | driver | GetForegroundWindow |
| `windows.cursor.get` | 获取鼠标位置 | driver | GetCursorPos |
| `windows.monitors.list` | 枚举显示器和 DPI | driver | EnumDisplayMonitors / GetDpiForMonitor |

### 1.2 观察工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `windows.observe` | 返回截图、UIA tree、HWND 状态、坐标映射 | driver | UIA + WGC |
| `windows.tree.get` | 只返回 UIA tree | driver | IUIAutomation |
| `windows.element.inspect` | 根据 element token 读取详情 | driver | UIA element cache |
| `windows.hwnd.inspect` | 根据 HWND 读取窗口详情 | driver | Win32 |
| `windows.screenshot.window` | 截取指定窗口 | driver | WGC / PrintWindow |
| `windows.screenshot.display` | 截取指定显示器 | driver | WGC / DXGI |
| `windows.ocr.region` | 对区域做 OCR | driver 调度 OCR worker | Windows.Media.Ocr 或 OCR worker |

### 1.3 动作工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `windows.click` | 点击元素或坐标 | driver | UIA Invoke / SendInput / PostMessage |
| `windows.double_click` | 双击元素或坐标 | driver | SendInput |
| `windows.type_text` | 输入文本 | driver | UIA ValuePattern / SendInput |
| `windows.key_press` | 按键组合 | driver | SendInput |
| `windows.scroll` | 滚动元素或区域 | driver | UIA ScrollPattern / SendInput wheel |
| `windows.drag` | 拖拽 | driver | SendInput |
| `windows.set_value` | 设置输入框值 | driver | UIA ValuePattern |
| `windows.invoke` | 调用按钮、菜单项等 pattern | driver | UIA InvokePattern |
| `windows.focus_window` | 激活窗口 | driver | SetForegroundWindow / AttachThreadInput |
| `windows.launch_app` | 启动 Win32 app | daemon | CreateProcess / ShellExecuteEx |
| `windows.launch_aumid` | 启动 UWP / packaged app | daemon | IApplicationActivationManager |
| `windows.close_window` | 关闭窗口 | driver | WM_CLOSE / UIA WindowPattern |

### 1.4 诊断工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `windows.permission.status` | 输出 integrity、UIAccess、UIPI、session 状态 | daemon + driver | Win32 token APIs |
| `windows.driver.status` | 输出 driver 版本、签名、pipe 状态 | daemon | Authenticode + process health |
| `windows.input.probe` | 验证输入链路 | driver | UIA probe + SendInput probe |
| `windows.capture.probe` | 验证截图链路 | driver | WGC / PrintWindow probe |

## 2. Windows action path

Windows action path 必须写入每一个 action log。path 不对外承诺和 macOS 一致，只承诺上层事件语义一致。

Windows action path 只描述真实底层路径，不表达是否允许抢前台。是否允许 foreground、是否允许 `SendInput`、失败时是否返回 escalation，由 `delivery_mode` 和 policy 决定，见 `agent-computer-use-windows-dispatch-design.md`。

### 2.1 action path 命名

```text
windows.uia.invoke
windows.uia.toggle
windows.uia.value_pattern
windows.uia.text_pattern
windows.uia.scroll_pattern
windows.uia.selection_item
windows.uia.window_pattern
windows.uia.expand_collapse
windows.win32.set_foreground
windows.win32.attach_thread_input
windows.win32.post_message
windows.win32.send_message
windows.win32.wm_close
windows.win32.synthetic_pointer
windows.send_input.mouse
windows.send_input.keyboard
windows.send_input.wheel
windows.send_input.drag
windows.send_input.foreground_mouse
windows.send_input.foreground_keyboard
windows.clipboard.paste
windows.wgc.display
windows.wgc.window
windows.print_window
windows.dwm.window_bounds
windows.shell.execute
windows.aumid.activate
windows.token.integrity_check
windows.uipi.diagnostic
windows.ocr
```

### 2.2 action path 选择规则

点击：

```text
target has UIA InvokePattern
  → windows.uia.invoke

target has HWND child and accepts message
  → windows.win32.post_message

target only has screen coordinates
  → windows.send_input.mouse

target belongs to elevated process and ADH is not elevated
  → windows.uipi.diagnostic
  → fail with next_action=run_target_at_same_integrity or restart_adh_as_admin

target requires real foreground input and delivery_mode=background
  → fail with code=background_unavailable
  → return escalation.recommended=foreground
```

输入文本：

```text
target supports UIA ValuePattern
  → windows.uia.value_pattern

target supports UIA TextPattern document range editing
  → windows.uia.text_pattern

target lacks structured text path and delivery_mode=background
  → fail with code=background_unavailable
  → return escalation.recommended=foreground

target is console or terminal window
  → fail with code=background_unavailable unless delivery_mode=foreground

delivery_mode=foreground and foreground swap verified
  → windows.send_input.foreground_keyboard
```

滚动：

```text
target supports UIA ScrollPattern
  → windows.uia.scroll_pattern

target lacks ScrollPattern but visible bounds exist
  → windows.send_input.wheel
```

窗口激活：

```text
normal top-level HWND
  → windows.win32.set_foreground

foreground lock blocks activation
  → windows.win32.attach_thread_input
  → windows.win32.set_foreground

foreground swap did not land on target HWND
  → abort before SendInput
  → fail with code=foreground_swap_failed
```

截图：

```text
window capture requested and WGC available
  → windows.wgc.window

display capture requested
  → windows.wgc.display

WGC unavailable for target
  → windows.print_window
```

启动：

```text
file path or command provided
  → windows.shell.execute

AUMID provided
  → windows.aumid.activate
```

## 3. Windows 诊断字段

`windows.status`、`adh doctor --json` 使用同一套诊断模型。Windows 字段不要求 macOS 也存在。

```json
{
  "platform": "windows",
  "install_identity": {
    "install_path": "C:\\Program Files\\ADH",
    "cli_path": "C:\\Program Files\\ADH\\adh.exe",
    "daemon_path": "C:\\Program Files\\ADH\\adhd.exe",
    "driver_path": "C:\\Program Files\\ADH\\adh-windows-driver.exe",
    "stable_install_location": true,
    "authenticode": {
      "cli_signed": true,
      "daemon_signed": true,
      "driver_signed": true,
      "publisher": "ADH",
      "timestamped": true
    }
  },
  "session": {
    "user_sid": "S-1-5-21-...",
    "session_id": 1,
    "interactive": true,
    "desktop": "WinSta0\\Default",
    "rdp": false
  },
  "ipc": {
    "pipe_name": "\\\\.\\pipe\\adh-session-S-1-5-21-...",
    "reachable": true,
    "acl_user_only": true,
    "protocol_version": "1"
  },
  "security": {
    "process_integrity": "medium",
    "uiaccess": false,
    "admin": false,
    "uipi_blocks_elevated_windows": true,
    "same_integrity_required": true
  },
  "runtime": {
    "daemon_pid": 1234,
    "driver_pid": 5678,
    "arch": "x64",
    "windows_version": "11 24H2",
    "dotnet_runtime": "NativeAOT"
  },
  "capture": {
    "wgc_available": true,
    "print_window_available": true,
    "display_capture_available": true,
    "last_probe": "passed"
  },
  "accessibility": {
    "uia_available": true,
    "uia_tree_available": true,
    "foreground_window_readable": true,
    "last_probe": "passed"
  },
  "input": {
    "send_input_available": true,
    "post_message_available": true,
    "last_probe": "passed"
  },
  "next_action": null,
  "ready": true
}
```

必填 Windows 诊断字段：

- `install_identity.install_path`
- `install_identity.driver_path`
- `install_identity.authenticode.driver_signed`
- `session.user_sid`
- `session.session_id`
- `session.interactive`
- `ipc.pipe_name`
- `ipc.reachable`
- `security.process_integrity`
- `security.uipi_blocks_elevated_windows`
- `capture.last_probe`
- `accessibility.last_probe`
- `input.last_probe`
- `ready`
- `next_action`

`next_action` 固定枚举：

```text
install_stable_binaries
start_daemon
restart_driver
run_in_interactive_session
run_target_at_same_integrity
restart_adh_as_admin
repair_pipe_acl
repair_authenticode
enable_wgc_runtime
none
```

## 4. Windows 权限模型

Windows 不使用 macOS TCC 授权。Windows 权限模型由以下边界组成：

```text
signed binaries
  + stable install path
  + per-user daemon
  + named pipe ACL
  + process integrity level
  + UIPI diagnostics
  + foreground user session
```

### 4.1 release identity

```text
Install path:
  C:\Program Files\ADH
Executables:
  adh.exe
  adhd.exe
  adh-windows-driver.exe
Pipe:
  \\.\pipe\adh-session-{user-sid}
Logs:
  %LOCALAPPDATA%\ADH\logs
Data:
  %LOCALAPPDATA%\ADH
```

### 4.2 dev identity

```text
Install path:
  %LOCALAPPDATA%\ADH Dev
Executables:
  adh.exe
  adhd.exe
  adh-windows-driver.exe
Pipe:
  \\.\pipe\adh-dev-session-{user-sid}
Logs:
  %LOCALAPPDATA%\ADH Dev\logs
Data:
  %LOCALAPPDATA%\ADH Dev
```

### 4.3 权限边界

| 权限边界 | release 规则 | dev 规则 | 验证方式 |
|---|---|---|---|
| Named pipe ACL | 只允许当前 user SID 和 Administrators | 只允许当前 user SID | pipe ACL probe |
| Integrity level | medium integrity 操作 medium/low windows | medium integrity 操作 medium/low windows | token integrity probe |
| Elevated windows | 不跨 UIPI 操作 elevated windows | 不跨 UIPI 操作 elevated windows | UIPI diagnostic |
| UIAccess | M0-M4 不启用 | M0-M4 不启用 | manifest/signature probe |
| Interactive desktop | 必须在 `WinSta0\Default` | 必须在 `WinSta0\Default` | desktop probe |
| RDP session | 支持当前交互 RDP session | 支持当前交互 RDP session | session probe |

### 4.4 权限命令

release：

```bash
adh doctor
adh doctor --json
adh windows permission status --json
adh windows driver status --json
```

dev：

```bash
adh dev doctor
adh dev windows driver-status
adh dev windows restart-driver
```

Windows 不提供 `grant` 语义。Windows 遇到权限边界时输出 `next_action`，让用户选择同完整性级别运行、以管理员启动目标 app、或以管理员启动 ADH。

Windows dev / release 的 doctor、repair、smoke 和签名 gate 见 `agent-computer-use-windows-dev-release-design.md`。

## 5. Windows 启动技术

### 5.1 release 启动

```text
adh.exe
  → find or start adhd.exe for current user session
  → connect \\.\pipe\adh-session-{user-sid}
  → adhd.exe verifies caller user SID
  → adhd.exe starts adh-windows-driver.exe
  → driver returns ready status
```

release 启动失败时的处理：

| 失败 | next_action |
|---|---|
| 找不到安装目录 | `install_stable_binaries` |
| daemon 未运行 | `start_daemon` |
| pipe ACL 错误 | `repair_pipe_acl` |
| driver 崩溃 | `restart_driver` |
| 非交互 session | `run_in_interactive_session` |
| 目标窗口更高完整性 | `run_target_at_same_integrity` 或 `restart_adh_as_admin` |

### 5.2 dev 启动

```text
adh dev ...
  → find %LOCALAPPDATA%\ADH Dev\adhd.exe
  → connect \\.\pipe\adh-dev-session-{user-sid}
  → start dev driver if needed
```

dev 启动失败时的处理：

| 失败 | next_action |
|---|---|
| dev binaries 缺失 | `adh dev build-windows` |
| dev daemon 未运行 | `adh dev windows restart-daemon` |
| dev driver 崩溃 | `adh dev windows restart-driver` |
| pipe ACL 错误 | `adh dev windows repair-pipe` |

## 6. Windows capture 技术

### 6.1 capture 路由

```text
window screenshot
  → Windows Graphics Capture window route
  → fallback: PrintWindow

display screenshot
  → Windows Graphics Capture display route
  → fallback: DXGI desktop duplication

observe
  → UIA tree
  → HWND metadata
  → WGC screenshot
  → DPI coordinate transform
  → merged observation
```

### 6.2 capture 输出

```json
{
  "capture": {
    "path": "windows.wgc.window",
    "target": {
      "kind": "window",
      "hwnd": "0x00012345",
      "pid": 678
    },
    "image": {
      "artifact_id": "art_shot_001",
      "width": 1512,
      "height": 982,
      "dpi": 144,
      "scale_factor": 1.5,
      "pixel_format": "BGRA8"
    },
    "coordinates": {
      "virtual_screen_origin": {"x": -1920, "y": 0},
      "window_rect_physical": {"x": 120, "y": 80, "w": 1512, "h": 982},
      "logical_to_physical": 1.5
    }
  }
}
```

## 7. Windows 日志要求

每个 action log 必须记录上层语义、真实 action path、delivery mode、foreground 变化和安全边界。完整 dispatch 日志字段见 `agent-computer-use-windows-dispatch-design.md`。

最小 action log 示例：

```json
{
  "platform": "windows",
  "tool": "click",
  "semantic_action": "click",
  "delivery_mode": "background",
  "path_hint": null,
  "action_path": "windows.uia.invoke",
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
    "after_hwnd": "0x00011111",
    "changed": false
  },
  "dispatch": {
    "pid": 1234,
    "attempted_paths": ["windows.uia.invoke"],
    "rejected_paths": [],
    "fallback_used": false
  },
  "result": {
    "status": "ok",
    "effect": "confirmed",
    "verification": "post_observe_changed"
  }
}
```

## 8. Windows 不进入 M0-M4 的内容

以下能力不进入 M0-M4：

- CDP browser backend
- UIAccess signed assistive app mode
- kernel driver
- service running as LocalSystem
- cross-user-session desktop control
- hidden control of elevated windows from medium-integrity ADH
- remote control over network
