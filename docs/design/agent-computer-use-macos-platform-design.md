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
CLI adh run_python ─┐
                ├→ Python Execution Service → trusted worker
MCP run_python ─┘                         ↓
                                   local IPC

Robot library ───────────────────────────┘
        ↓ LaunchServices + local IPC
ADH.app
        ├─ Session Agent
        ├─ macOS Native Backend
        ├─ Permission Onboarding UI
        └─ Event Log Writer
```

所有 Accessibility、Screen Recording、ScreenCaptureKit、AX action、CGEvent 调用都在 `ADH.app` 内执行。`adh` CLI 不直接触发 TCC 敏感 API。

正式 `ADH.app` 内携带 pinned python-build-standalone CPython 3.12，供 CLI、MCP、Execution Service、trusted worker、Robot/RPA 共用。详细版本、目录和渠道 contract 见 `agent-computer-use-python-runtime-packaging-design.md`。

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
| `macos.ocr.region` | 对区域做 OCR | `ADH.app` 调度 OCR worker | Vision framework 或 OCR worker |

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
| `macos.perform_secondary` | 执行 observe 暴露的 secondary action | `ADH.app` | AXPress / AXConfirm / AXShowMenu |
| `macos.focus_window` | 激活 app/window | `ADH.app` | NSRunningApplication.activate + AXRaise |
| `macos.launch_app` | 启动 app | `ADH.app` | NSWorkspace / LaunchServices |

### 1.4 授权和诊断工具

| 工具 | 用途 | 运行位置 | 主要底层 API |
|---|---|---|---|
| `macos.permission.status` | 输出 TCC、签名、bundle、路径状态 | `ADH.app` | AXIsProcessTrusted + CGPreflight |
| `macos.permission.grant` | 打开 onboarding UI 并触发系统授权 | `ADH.app` | AX prompt + CGRequest + Settings URL |
| `macos.permission.repair` | 重置当前 bundle id 的 TCC 记录 | `ADH.app` | tccutil reset |

### 1.4.1 Dev 授权自动化边界

macOS TCC 不允许普通 CLI 静默授予 Accessibility 或 Screen Recording。开发环境的“自动化”只覆盖可自动执行且不绕过系统安全模型的部分：

```bash
adh dev install-macos --user
adh dev grant --status --json
adh dev grant --repair --json
adh dev grant --open accessibility
adh dev grant --open screen-recording
```

日常开发推荐把 `ADH Dev.app` 安装到 `~/Applications/ADH Dev.app`。workspace 内的 `<workspace>/build/ADH Dev.app` 只用于沙盒、CI、一次性验证；它可以运行 smoke，但不应作为长期 TCC 授权主体。

`adh dev install-macos --user` 必须把 `ADH Dev.app` 安装到稳定路径，并在安装后签名。签名策略：

- 优先使用 `ADH_DEV_CODESIGN_IDENTITY`。
- 其次自动发现本机 `Apple Development` / `Developer ID Application` / `Mac Developer` identity。
- 没有稳定 identity 时才退回 ad-hoc 签名，并在 JSON 结果中标记 `stable_for_tcc=false`。

`adh dev grant --repair` 只允许重置当前 dev bundle id 的 TCC 记录：

```text
tccutil reset Accessibility dev.adh.agent.dev
tccutil reset ScreenCapture dev.adh.agent.dev
```

它随后触发 native permission request 并打开正确的 System Settings 页面，但最终开关仍必须由用户确认。设计目标不是绕过授权，而是避免“旧 app 记录 + 新 build 身份漂移”导致的重复弹窗和误诊断。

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

`macos.status`、`adh doctor --json`、`adh grant --status --json` 使用 `docs/reference/doctor-report-api.md` 的 canonical `DoctorReport`。下面的 macOS 专属字段全部位于 `platform_details`。

```json
{
  "adh_version": "0.1.0",
  "platform": "macos",
  "mode": "release",
  "ready": true,
  "issues": [],
  "next_action": null,
  "install": {
    "install_channel": "macos_app",
    "install_root": "/Applications/ADH.app",
    "runtime_id": "adh-python-cp312-macos-arm64-0.1.0"
  },
  "platform_details": {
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
    "socket_path": "<ADH_DATA_ROOT>/run/adh.sock",
    "reachable": true
  },
  "runtime": {
    "pid": 1234,
    "arch": "arm64",
    "macos_version": "15.5",
    "main_display_id": 1,
    "spaces_visible": true
  },
  "python_runtime": {
    "mode": "embedded",
    "provider": "python-build-standalone",
    "version": "3.12.x",
    "abi": "cp312",
    "target": "aarch64-apple-darwin",
    "manifest_valid": true,
    "upstream_checksum_verified": true,
    "base_packages_lock_valid": true,
    "channel_hermetic": true
  },
  "python_execution": {
    "execution_trust_model": "host_enforced",
    "full_python": true,
    "worker_is_security_sandbox": false,
    "environment_switching": false,
    "worker_ready": true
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
  }
  }
}
```

canonical 顶层必填字段由 `DoctorReport` 定义。以下 macOS 路径都相对于 `platform_details`：

- `app_identity.bundle_id`
- `app_identity.bundle_path`
- `app_identity.stable_install_location`
- `app_identity.code_signature.signed`
- `permissions.accessibility.granted`
- `permissions.screen_recording.granted`
- `ipc.reachable`
- `capture.last_probe`
- `accessibility.last_probe`
- `python_runtime.mode`
- `python_runtime.provider`
- `python_runtime.abi`
- `python_runtime.manifest_valid`
- `python_runtime.channel_hermetic`
- `python_execution.execution_trust_model`
- `python_execution.worker_is_security_sandbox`
- `python_execution.environment_switching`

`next_action` 为 `null` 或以下固定枚举之一：

```text
install_stable_app
codesign_release_app
open_accessibility_settings
open_screen_recording_settings
restart_app_after_screen_recording
repair_tcc_identity
start_app_agent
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
Socket: <ADH_DATA_ROOT>/run/adh.sock
Logs: <ADH_DATA_ROOT>/logs/
Data: <ADH_DATA_ROOT>/
```

### 4.2 dev identity

```text
Bundle id: dev.adh.agent.dev
Display name: ADH Dev
Install path:
  ~/Applications/ADH Dev.app
Socket: <ADH_DATA_ROOT>/run/adh-dev.sock
Logs: <ADH_DATA_ROOT>/logs/
Data: <ADH_DATA_ROOT>/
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
  → wait for socket <ADH_DATA_ROOT>/run/adh.sock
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
  → wait for socket <ADH_DATA_ROOT>/run/adh-dev.sock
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

## 8. macOS 源码分层

macOS 最终形态不是一个 Swift 单文件程序，而是一个签名 `.app` 内的多模块 Swift package。`adh` CLI 只负责启动、IPC、输出格式和 session/RPA 的共享逻辑；所有 TCC-sensitive 能力都在 `ADH.app` / `ADH Dev.app` 内执行。

### 8.1 native/macos 目录

目标目录：

```text
native/macos/
  Package.swift
  ADH.entitlements
  Resources/
    Info.plist
    Assets.xcassets/
  Sources/
    ADHApp/
      main.swift
      AppDelegate.swift
      MenuBarController.swift
      AgentLifecycle.swift
    ADHCore/
      Models/
        Command.swift
        Response.swift
        Observation.swift
        ElementRecord.swift
        ActionResult.swift
        Diagnostics.swift
      Errors/
        ADHError.swift
      Utilities/
        JSONCodec.swift
        Logger.swift
        Clock.swift
    ADHIPC/
      SocketServer.swift
      ProtocolVersion.swift
      RequestRouter.swift
      CommandHandlers.swift
    ADHSession/
      SessionManager.swift
      SnapshotStore.swift
      ElementHandleStore.swift
      EventLogWriter.swift
      ArtifactWriter.swift
    ADHMacOSBackend/
      Apps/
        AppLauncher.swift
        RunningApps.swift
        WindowEnumerator.swift
        FocusManager.swift
      Accessibility/
        AXClient.swift
        AXTreeWalker.swift
        AXNormalizer.swift
        AXActionDispatcher.swift
        AXElementResolver.swift
      Capture/
        ScreenCaptureKitCapture.swift
        CGWindowCapture.swift
        ScreenshotWriter.swift
        CoordinateMapper.swift
      Input/
        CGEventMouse.swift
        CGEventKeyboard.swift
        ClipboardTextInput.swift
        KeySequenceMapper.swift
      Permissions/
        PermissionDiagnostics.swift
        PermissionRequester.swift
        TCCRepair.swift
      Policy/
        SensitiveAppPolicy.swift
        RiskPolicy.swift
      OCR/
        VisionOCR.swift
    ADHOnboarding/
      OnboardingWindow.swift
      PermissionStepView.swift
      DiagnosticsView.swift
  Tests/
    ADHCoreTests/
    ADHIPCTests/
    ADHMacOSBackendTests/
```

### 8.2 模块职责

| 模块 | 职责 | 不允许做的事 |
|---|---|---|
| `ADHApp` | app lifecycle、menu bar、启动 socket server、打开 onboarding | 不直接实现 AX/Capture/Input 细节 |
| `ADHCore` | Swift DTO、错误类型、JSON codec、共享工具 | 不调用 macOS TCC-sensitive API |
| `ADHIPC` | Unix domain socket server、协议版本、request routing | 不保存 native AX handle |
| `ADHSession` | native session cache、snapshot、element handle、event/artifact 写入 | 不决定 action path 策略 |
| `ADHMacOSBackend/Apps` | LaunchServices、NSWorkspace、CGWindowList app/window 管理 | 不返回进程列表噪声给 CLI |
| `ADHMacOSBackend/Accessibility` | AX tree、AX normalize、AX action、element resolve/relocate | 不直接写 CLI 输出 |
| `ADHMacOSBackend/Capture` | ScreenCaptureKit、CGWindow fallback、坐标映射 | 不绕过 permission diagnostics 静默失败 |
| `ADHMacOSBackend/Input` | CGEvent mouse/keyboard、clipboard fallback、key mapping | 不无日志使用全局输入或剪贴板 |
| `ADHMacOSBackend/Permissions` | AX/Screen Recording preflight、request、TCC repair | 不混入业务 action 逻辑 |
| `ADHMacOSBackend/Policy` | sensitive app deny、risk escalation、foreground/cursor policy | 不吞掉 deny reason |
| `ADHOnboarding` | 权限引导和诊断 UI | 不作为 CLI protocol 的唯一诊断来源 |

### 8.3 Swift 类型边界

IPC 请求和响应使用稳定 DTO，不直接暴露 AXUIElement、CGWindow dictionary、ScreenCaptureKit object：

```swift
struct ADHCommand: Codable {
    var id: String
    var method: String
    var params: JSONValue
    var protocolVersion: String
}

struct ADHResponse: Codable {
    var id: String
    var ok: Bool
    var result: JSONValue?
    var error: ADHErrorPayload?
}
```

native handle 只存在于 app 进程内：

```text
snapshot_id + element_index
  → SnapshotStore
  → ElementHandleStore
  → AXUIElement / selector / frame / action paths
```

CLI、MCP、Robot library 只能看到 protocol DTO、artifact path、event log，不看到 native handle。

### 8.4 从当前 MVP 迁移

当前 MVP 的 `adh/native/macos/adh_macos_smoke.swift` 只作为 M0 smoke 验证代码保留。迁移顺序：

1. 建立 `native/macos/Package.swift` 和 `ADH Dev.app` 最小 app shell。
2. 把 `doctor`、permission diagnostics、app identity 搬到 `ADHMacOSBackend/Permissions`。
3. 把 `launch/list-windows/focus` 搬到 `ADHMacOSBackend/Apps`。
4. 把 `observe` 拆成 `AXTreeWalker`、`AXNormalizer`、`ScreenCaptureKitCapture`、`CoordinateMapper`。
5. 把 `click/type_text/press_key` 拆到 `AXActionDispatcher` 和 `Input/*`。
6. 引入 `ADHIPC/SocketServer`，Python `adh/platforms/macos.py` 改为 socket client。
7. 引入 `ADHSession/SnapshotStore` 和 `ElementHandleStore`，避免每个 CLI 命令重新 walk tree。
8. 删除或降级单文件 smoke 程序，只保留为 replay 调试工具，不能作为正式 runtime。

迁移完成后，`adh dev smoke s0` 必须继续通过；`adh dev doctor --json` 的权限主体必须从 Python/Terminal 变成 `ADH Dev.app`。

## 9. macOS Python Runtime 与签名边界

正式 app layout：

```text
ADH.app/Contents/
  MacOS/
    ADH
    adh
    adh-python-worker
  Resources/
    python-runtime/
      bin/python3
      lib/python3.12/
      base-packages/
      runtime-manifest.json
```

- Homebrew Cask、DMG 和 npm macOS package 必须交付同一 app-bundled runtime。
- nested Mach-O/dylib/framework/worker 必须随 `ADH.app` codesign、notarize 和 staple。
- worker 是 trusted Python 生命周期边界，不是 sandbox；普通 Python 的文件、网络和 subprocess 权限由 agent host/OS 决定。
- `computer.*` 仍通过 `ADH.app` 执行并记录 AX/Capture/Input action path。
- trusted Python 若直接调用 ctypes/subprocess 等触发 macOS/TCC 行为，不属于 ADH 支持的 permission identity 或 action log contract。
- pipx/uv/source 使用 host Python 3.12，属于 non-hermetic developer channel。

## 10. macOS 不进入 M0-M4 的内容

以下能力不进入 M0-M4：

- CDP browser backend
- Apple Events / osascript automation
- Input Monitoring 权限
- kernel extension / driver
- remote control over network
- hidden background control for apps that reject AX and CGEvent
