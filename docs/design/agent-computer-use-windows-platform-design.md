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
- `agent-computer-use-windows-python-execution-design.md`
  - Python code-first CLI/MCP 对等入口、共享 Execution Service、persistent trusted worker、cell 日志和 Robot/RPA 映射。
- `agent-computer-use-python-runtime-packaging-design.md`
  - pinned CPython 3.12 来源、trusted 模型、固定 environment、跨渠道 layout、SBOM 与更新 gate。
- `agent-computer-use-windows-dispatch-design.md`
  - background / foreground contract、action rung、silent-drop 矩阵、坐标空间、dispatch 日志。
- `agent-computer-use-windows-single-runtime-design.md`
  - 单 runtime identity、doctor/repair、Windows smoke、release artifacts、签名与 CI gate。

Windows 端采用固定架构：

```text
CLI run_python ─┐
               ├→ Python Execution Service
MCP run_python ─┘
        ↓
adh-python-worker.exe (trusted Python orchestration)
        ↓ computer.* capability pipe
adhd.exe
        ├─ Session Daemon
        ├─ Policy + Event Log Writer
        └─ launches / supervises
             ↓
        adh-windows-driver.exe
             ├─ UIA / MSAA
             ├─ HWND / Win32
             ├─ WGC / PrintWindow
             └─ SendInput / PostMessage（PostMessage 不进入 first-usable critical path）

adh.exe Python CLI / Robot library
        ↓ shared Python SDK + named pipe
adhd.exe
```

Windows 没有 macOS TCC app bundle 权限模型。Windows 稳定身份由签名 exe、安装路径、当前用户 session、integrity level、named pipe ACL 和 UIAccess/UIPI 诊断共同保证。

## 1. Windows capability / SDK 方法表

Windows platform capabilities 以 `native/windows/crates/adh-protocol/capabilities.yaml` registry 为唯一事实源；本节表格和显示数量由 generator 自动产生，不把手写数量作为 contract。CI 对 registry、Rust router、Python SDK inventory 与生成文档执行 API inventory diff。CLI 与 MCP 通过同名的 `start_session` / `run_python` / `reset_python` / `close_session` 对等复用同一 Execution Service，agent 在 cell 中调用 `computer.*`。capability 名和语义固定，底层 action path 由 `adh-windows-driver.exe` 自动选择并写入日志；CLI 不提供 expert 单动作层。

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
| `windows.click` | 点击元素或坐标 | driver | first usable：UIA Invoke / foreground SendInput；PostMessage 延后 |
| `windows.double_click` | 双击元素或坐标 | driver | SendInput |
| `windows.hover` | 将鼠标移动到元素或坐标，不按下按钮 | driver | SetCursorPos；foreground policy/guard |
| `windows.type_text` | 输入文本 | driver | UIA ValuePattern / SendInput |
| `windows.key_press` | 按键组合 | driver | SendInput |
| `windows.scroll` | 滚动元素或区域 | driver | UIA ScrollPattern / SendInput wheel |
| `windows.drag` | 拖拽 | driver | SendInput |
| `windows.set_value` | 设置输入框值 | driver | UIA ValuePattern |
| `windows.perform_secondary` | 执行 observe 暴露的 secondary action | driver | UIA / MSAA / Win32 action resolution |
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

Python facade 使用去平台前缀的稳定语义名，例如 `computer.observe`、`computer.click`、`computer.hover`、`computer.perform_secondary`。`windows.*` 名称保留在 protocol capability、诊断、日志和 CLI expert 层，不能让 Python worker 绕过 daemon 直接调用 driver command。

## 2. Windows action path

Windows action path 必须写入每一个 action log。path 不对外承诺和 macOS 一致，只承诺上层事件语义一致。

Windows action path 只描述真实底层路径，不表达是否允许抢前台。默认 `delivery_mode=auto` 会先尝试 background，再在失败、疑似 no-op 或验证失败时尝试 foreground。最终真实 `action_path`、fallback 过程和 foreground 状态必须写入 event log；v1 public `ActionResult` 只返回成功，失败抛标准异常，不直接投影这些诊断字段。详细规则见 `agent-computer-use-windows-dispatch-design.md`。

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
windows.send_input.foreground_mouse
windows.send_input.foreground_keyboard
windows.send_input.foreground_wheel
windows.send_input.foreground_drag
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
  → windows.send_input.foreground_mouse

target belongs to elevated process and ADH is not elevated
  → windows.uipi.diagnostic
  → fail with next_action=run_target_at_same_integrity or restart_adh_as_admin

target requires real foreground input and delivery_mode=auto
  → windows.win32.set_foreground
  → windows.send_input.foreground_mouse

target requires real foreground input and delivery_mode=background
  → fail with code=background_unavailable
  → return fallback_available=foreground
```

输入文本：

```text
target supports UIA ValuePattern
  → windows.uia.value_pattern

target supports UIA TextPattern document range editing
  → windows.uia.text_pattern

target lacks structured text path and delivery_mode=background
  → fail with code=background_unavailable
  → return fallback_available=foreground

target lacks structured text path and delivery_mode=auto
  → verify foreground HWND
  → windows.send_input.foreground_keyboard

target is console or terminal window
  → foreground fallback unless policy denies terminal automation

delivery_mode=foreground and foreground swap verified
  → windows.send_input.foreground_keyboard
```

滚动：

```text
target supports UIA ScrollPattern
  → windows.uia.scroll_pattern

target lacks ScrollPattern but visible bounds exist
  → windows.send_input.foreground_wheel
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

`windows.status`、`adh doctor --json` 使用 `docs/reference/doctor-report-api.md` 的 canonical `DoctorReport`。下面的 Windows 专属字段全部位于 `platform_details`；调用方不得假设安装根目录一定是 Program Files。

```json
{
  "adh_version": "0.1.10",
  "platform": "windows",
  "mode": "release",
  "ready": true,
  "issues": [],
  "next_action": null,
  "install": {
    "install_channel": "windows_installer",
    "install_root": "C:\\Program Files\\ADH",
    "runtime_id": "adh-python-cp312-win-x64-0.1.10"
  },
  "platform_details": {
  "binary_identity": {
    "install_path": "C:\\Program Files\\ADH",
    "cli_path": "C:\\Program Files\\ADH\\adh.exe",
    "python_worker_path": "C:\\Program Files\\ADH\\adh-python-worker.exe",
    "daemon_path": "C:\\Program Files\\ADH\\adhd.exe",
    "driver_path": "C:\\Program Files\\ADH\\adh-windows-driver.exe",
    "stable_install_location": true,
    "authenticode": {
      "cli_signed": true,
      "python_worker_signed": true,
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
    "acl_user_only": true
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
    "windows_version": "11 24H2 (build 26100)",
    "implementation": "rust",
    "rust_target": "x86_64-pc-windows-msvc",
    "msvc_runtime": "dynamic"
  },
  "python_runtime": {
    "mode": "embedded",
    "provider": "python-build-standalone",
    "version": "3.12.x",
    "abi": "cp312",
    "target": "x86_64-pc-windows-msvc",
    "manifest_valid": true,
    "upstream_checksum_verified": true,
    "base_packages_lock_valid": true,
    "channel_hermetic": true
  },
  "python_execution": {
    "cli_adapter_ready": true,
    "mcp_adapter_ready": true,
    "adapter_parity_last_probe": "passed",
    "execution_trust_model": "host_enforced",
    "full_python": true,
    "worker_is_security_sandbox": false,
    "job_object_lifecycle": true,
    "environment_switching": false,
    "worker_ready": true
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
  }
  }
}
```

canonical 顶层必填字段由 `DoctorReport` 定义。除下面前三个 `install.*` 外，其余列出的 Windows 路径都相对于 `platform_details`：

- `install.install_channel`
- `install.install_root`
- `install.runtime_id`
- `platform_details.binary_identity.driver_path`
- `platform_details.binary_identity.python_worker_path`
- `platform_details.binary_identity.authenticode.driver_signed`
- `platform_details.binary_identity.authenticode.python_worker_signed`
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
- `python_runtime.mode`
- `python_runtime.provider`
- `python_runtime.abi`
- `python_runtime.manifest_valid`
- `python_runtime.upstream_checksum_verified`
- `python_runtime.channel_hermetic`
- `python_execution.execution_trust_model`
- `python_execution.full_python`
- `python_execution.worker_is_security_sandbox`
- `python_execution.environment_switching`
- `python_execution.job_object_lifecycle`
- `python_execution.worker_ready`
- `python_execution.cli_adapter_ready`
- `python_execution.mcp_adapter_ready`
- `python_execution.adapter_parity_last_probe`

`next_action` 为 `null` 或以下固定枚举之一：

```text
install_stable_binaries
start_daemon
restart_driver
restart_python_worker
repair_python_runtime
run_in_interactive_session
run_target_at_same_integrity
restart_adh_as_admin
repair_pipe_acl
repair_authenticode
enable_wgc_runtime
```

## 4. Windows 权限模型

Windows 不使用 macOS TCC 授权。Windows 权限模型由以下边界组成：

```text
signed binaries
  + self-relative stable product root per install channel
  + per-user daemon
  + named pipe ACL
  + process integrity level
  + UIPI diagnostics
  + foreground user session
```

### 4.1 release identity

```text
Product root:
  <install_root> resolved self-relative from the real adh.exe/runtime launcher
Executables:
  adh.exe
  adh-python-worker.exe
  adhd.exe
  adh-windows-driver.exe
Embedded Python:
  python-runtime\
Pipe:
  \\.\pipe\adh-session-{user-sid}-{terminal-session-id}
Logs:
  %LOCALAPPDATA%\ADH\logs
Data:
  %LOCALAPPDATA%\ADH
```

portable ZIP、npm 和未来 MSI 使用相同 sibling layout。ZIP 的 `install_root` 是解压目录，npm 是 package platform runtime root，MSI 才默认是 `C:\Program Files\ADH`。`DoctorReport.install` 必须报告真实 `install_channel`、`install_root` 和 `runtime_id`；cwd、PATH 或 npm shim 位置不得改变 runtime identity。

### 4.2 单一安装 identity

```text
Install path:
  %LOCALAPPDATA%\Programs\ADH\payload
Executables:
  adh.exe
  adh-python-worker.exe
  adhd.exe
  adh-windows-driver.exe
Embedded Python:
  python-runtime\
Pipe:
  \\.\pipe\adh-session-{user-sid}-{terminal-session-id}
Logs:
  <ADH_DATA_ROOT>\logs
Data:
  <ADH_DATA_ROOT>
```

### 4.3 权限边界

| 权限边界 | 产品规则 | 验证方式 |
|---|---|---|
| Named pipe ACL | 只允许当前 user SID | pipe ACL probe |
| Integrity level | medium integrity 操作 medium/low windows | token integrity probe |
| Elevated windows | 不跨 UIPI 操作 elevated windows | UIPI diagnostic |
| UIAccess | M0-M4 不启用 | manifest/signature probe |
| Interactive desktop | 必须在 `WinSta0\Default` | desktop probe |
| RDP session | 支持当前交互 RDP session | session probe |
| Agent Python worker | current-user trusted Python；host/OS 决定文件、网络、进程能力；Job Object 仅做生命周期管理 | trusted runtime + timeout/crash cleanup probe |

### 4.4 权限命令

```bash
adh doctor
adh doctor --json
adh windows driver-status --json
adh windows restart-driver
```

Windows 不提供 `grant` 语义。Windows 遇到权限边界时输出 `next_action`，让用户选择同完整性级别运行、以管理员启动目标 app、或以管理员启动 ADH。

Windows 单 runtime 的 doctor、repair、smoke 和签名 gate 见 `agent-computer-use-windows-single-runtime-design.md`。

## 5. Windows 启动技术

### 5.1 产品 runtime 启动

```text
adh.exe
  → find or start adhd.exe for current user session
  → connect \\.\pipe\adh-session-{user-sid}-{terminal-session-id}
  → adhd.exe verifies caller user SID
  → adhd.exe starts adh-windows-driver.exe
  → driver returns ready status
```

产品 runtime 启动失败时的处理：

| 失败 | next_action |
|---|---|
| 找不到安装目录 | `install_stable_binaries` |
| daemon 未运行 | `start_daemon` |
| pipe ACL 错误 | `repair_pipe_acl` |
| driver 崩溃 | `restart_driver` |
| 非交互 session | `run_in_interactive_session` |
| 目标窗口更高完整性 | `run_target_at_same_integrity` 或 `restart_adh_as_admin` |

## 6. Windows observe 与 capture 技术

### 6.0 UIA Raw View 快照一致性

Windows observe 使用 `CUIAutomation8`、`CreateTrueCondition` Raw View 和 subtree cache request，一次读取父子关系及公开属性。不得按 control/content view、可见性、名称是否为空或交互性预先过滤节点；scrollbar 和空 pane 必须保留。cache capture 是一次完整候选结果，但 UIA provider 不提供事务冻结，因此 driver 使用有界稳定性检测：最多采集三轮成功结果，仅比较 `parent_index + role + automation_id + class_name` 拓扑；连续两轮相同即稳定。持续变化时返回最后一轮完整树并设置 `structure_stable=false`，不得返回跨轮混合树或无限等待。provider/cache 单轮无法完整构建时最多额外重试一次；恢复成功时保留失败 attempt，仍失败时返回 `uia_observation_provider_failed` 及原始 provider facts，不返回半棵树。

`Observation.structure_stable` 在请求 tree 时为 boolean，未请求时为 `null`；`capture_attempts` 分别为实际轮数或 `0`，`capture_failures` 保留有界采集过程中已经发生的 provider/cache failure facts。这些字段描述 UIA 结构一致性，不承诺 name/value/bounds 等动态属性静止。动作仍必须在 daemon snapshot store 中解析 ElementRef，并对后续变化返回 relocate、`stale_element` 或 `unknown_element_index`。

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
  → expose screenshot actual pixels; retain DPI transforms as internal metadata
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

每个 action log 必须记录上层语义、真实 action path、delivery mode、foreground 变化和安全边界。来自 Python cell 的动作还必须记录 `actor=agent_python`、`cell_id`、source span 和 control context。完整 dispatch 日志字段见 `agent-computer-use-windows-dispatch-design.md`。

最小 action log 示例：

```json
{
  "platform": "windows",
  "actor": "agent_python",
  "entry_adapter": "cli",
  "execution_mode": "python_cell",
  "cell_id": "cell_0042",
  "source_span": {"start_line": 2, "end_line": 2},
  "control_context": [
    {"kind": "for", "loop_id": "loop_1", "iteration": 3, "bound": 8}
  ],
  "tool": "click",
  "semantic_action": "click",
  "delivery_mode": "auto",
  "action_path": "windows.send_input.foreground_mouse",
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
    "after_hwnd": "0x00012345",
    "changed": true,
    "verified": true
  },
  "dispatch": {
    "pid": 1234,
    "attempted_paths": ["windows.uia.invoke", "windows.send_input.foreground_mouse"],
    "rejected_paths": [
      {
        "path": "windows.uia.invoke",
        "reason": "verification_failed"
      }
    ],
    "fallback_used": true,
    "fallback_from": "background",
    "fallback_to": "foreground"
  },
  "result": {
    "status": "ok",
    "effect": "confirmed",
    "verification": "post_observe_changed"
  }
}
```

public `ScreenInfo.width/height`、元素 bounds 和 point actions 都使用 `image.width/height` 对应的实际截图像素，以窗口截图左上角为 `(0, 0)`。`window_rect_physical`、`logical_to_physical` 等字段仅供平台 metadata、内部 dispatch 转换与 event log 使用。

## 8. Windows 不进入 M0-M4 的内容

以下能力不进入 M0-M4：

- CDP browser backend
- UIAccess signed assistive app mode
- kernel driver
- service running as LocalSystem
- cross-user-session desktop control
- hidden control of elevated windows from medium-integrity ADH
- remote control over network

## 9. 全局桌面输入与多显示器增量设计

更新时间：2026-07-30。

为支持 PowerToys Text Extractor 等不暴露稳定顶层 `WindowRef` 的系统覆盖层，Computer SDK 增加以下 first-usable 能力：

- `list_displays()` 与 `get_display(window=...)`：枚举当前显示器拓扑，或解析窗口所在显示器；
- `observe_desktop(display)`：按单块显示器采集当前桌面 PNG，不采集或伪造 UIA tree；
- `project_to_desktop(window_observation, rect)`：把窗口截图内区域投影成显示器本地像素区域；
- `press_global_key(key, expected_foreground=...)`：在不抢回普通窗口前台的情况下发送系统组合键，并可校验发送前前台窗口；
- `drag_desktop(observation, start, end)`：对当前 input desktop 执行显示器本地坐标拖拽，不经过窗口 foreground guard。

多显示器约束：

- public 桌面坐标统一使用 `display_screenshot` 实际像素，每块显示器左上角均为 `(0, 0)`；
- `DisplayRef.bounds` 和 `display_origin` 保留 Windows virtual-screen physical pixel 元数据，副屏位于主屏左侧或上方时可以为负数；agent 不直接计算或发送该全局负坐标；
- driver 保持 per-monitor DPI aware，并负责从显示器本地实际像素转换为 `SetCursorPos`/`SendInput` 所需的 virtual-screen physical pixel；不得再次乘除 `scale`；
- `topology_generation` 绑定显示器 id、排列、尺寸和 work area，插拔或重新排列显示器后旧引用返回 `stale_display_topology`；
- first usable 只接受单显示器区域和单显示器拖拽，区域跨屏返回 `cross_display_region`，不裁剪、不默认选择面积最大的显示器；
- 桌面动作仍执行 input-desktop、secure surface、integrity/UIPI policy gate；全局快捷键提供 `expected_foreground` 防止焦点竞争导致误发。

本次不增加 `wait_desktop()`。等待和重试由 agent-authored Python/Robot RPA 使用 `time.sleep()`、`observe_desktop()` 和有界循环实现；后续只有在重复代码形成稳定公共语义时再提升为 SDK 方法。

## 10. Observation 绑定的瞬态坐标点击

更新时间：2026-07-31。

瞬态控件可能在 UIA 枚举与动作执行之间销毁并重建。Windows first-usable 不新增公共 `click_live(role/name)`，因为 role/name 仍可能产生多候选，而且会把 selector resolver 的歧义隐藏到点击动作中。稳定控件继续使用 fresh observation 上的 semantic selector；瞬态控件第一次返回 `stale_element` 后，agent 可以退化为 observation-guarded point click。

调用方必须同时提供窗口截图坐标、产生该坐标的 `Observation` 和最长观察年龄。daemon pin 对应 snapshot 并校验 session/window ownership、截图存在和年龄；driver 在发送输入前再次校验坐标位于截图内、窗口 bounds/DPI 未变、窗口仍在同一 display、`topology_generation` 未变且目标仍是前台窗口。任何不一致返回 `stale_observation`（前台竞争可返回 `foreground_mismatch`），不得发送鼠标输入。

该能力只绑定“当前观察”与“一次点击”，不保存坐标，也不尝试从 role/name 自动选择候选。可复用 Robot RPA 每次运行都必须从当次 observation bounds、声明的 target-relative geometry 或 agent-authored pure helper 重新计算点；探索阶段坐标不能进入源码。点击完成后以独立后置条件验证结果。

## 11. 动作触发窗口的有界等待

更新时间：2026-08-13 21:05（Asia/Shanghai）。

Windows 输入动作完成与新顶层窗口可枚举是两个不同的时刻。特别是浏览器或桌面应用唤起原生“打开”“保存”对话框时，一次即时 `get_window` 可能发生在对话框创建之前；这类空结果不能证明对话框没有打开。

本次不新增顶层公开接口，也不修改 native protocol。现有 `Computer.get_window` 增加可选的 `exclude_ids`、`timeout` 和 `interval`：

- `timeout=0` 保持原有即时 `computer.get_window` 调用和错误语义，确保兼容现有调用方；
- 显式等待或排除旧窗口时，Python SDK 使用 `list_windows()` 的轻量快照有界轮询，不采集 screenshot 或 UIA tree；
- `exclude_ids` 接受动作前的 `WindowRef` 或窗口 id，排除之前已经存在的同名窗口，避免重试遗留窗口被误选；
- 每次快照继续要求恰好一个未排除匹配。多个匹配立即返回 `window_ambiguous`；到达 deadline 仍无匹配则返回 `window_not_found`，诊断包含查询、排除集合、timeout/interval 和实际等待时长；
- 找到目标只证明顶层窗口身份候选成立。调用方随后仍必须 focus + observe，并验证文件名字段等内容标记后才能输入或点击。

该等待解决窗口枚举与异步创建之间的竞态，不替代业务前置条件判断。例如页面已达到上传数量上限时，正确行为是处理该状态，而不是等待一个不会创建的对话框。

## 12. 可信桌面操控提示层

更新时间：2026-08-14 15:51:57 +08:00（Asia/Shanghai）。

Windows ADH 在 Agent 实际控制桌面期间显示 daemon-owned 的可信提示层：每块显示器边缘绘制蓝色半透明发光边框，并在顶部显示“ADH is using your computer”。提示层由 `adhd.exe` 通过 `adh-windows-bindings` 的原生 Win32 overlay 管理，不是 `Computer` SDK、Robot Library、CLI 或 MCP 的公开方法；Agent 不能修改文案、颜色或主动隐藏提示层。

原生窗口必须是 per-monitor、topmost、tool-window、no-activate、layered 和 input-transparent：不得取得前台焦点，不得拦截鼠标/键盘，不进入任务栏或 Alt+Tab。顶层窗口必须同时使用 `WS_EX_LAYERED | WS_EX_TRANSPARENT`；不能仅依赖 `WM_NCHITTEST -> HTTRANSPARENT`，因为后者只保证向同一线程的下层窗口继续命中测试。图层显示后必须在提示条和可见边框位置执行 `WindowFromPoint` 穿透验证；任一点仍命中 overlay 自身时立即销毁图层，并以 `control_indicator_unavailable` fail closed，禁止开始桌面副作用。daemon 启用 per-monitor DPI awareness，显示器拓扑变化后重建对应窗口。透明内容由 DirectComposition surface 合成，Direct2D 绘制抗锯齿的细亮边缘和多级 alpha 柔光衰减，DirectWrite 绘制紧凑的圆角半透明提示条；不得恢复 GDI 三层实色粗框。

overlay 使用 `WDA_EXCLUDEFROMCAPTURE` 排除于支持该能力的系统截图路径，避免自身边框污染 ADH observation。创建窗口时必须检查 `SetWindowDisplayAffinity` 的返回值，并立即通过 `GetWindowDisplayAffinity` 回读验证精确值；设置或验证失败时提示层创建失败，`action.start` 以 `control_indicator_unavailable` fail closed，不得静默继续控制桌面。

Overlay window class 是 ADH 内部保留 identity。Windows window enumeration 必须在 canonical `enumerate_windows` 事实源按该 class 排除提示层，且按 opaque HWND 直接 `resolve_window` 时同样返回 not found；因此 `list_windows`、app/window selector 和后续 observe/action 都不能把提示层暴露为公开 `WindowRef`。

提示层使用独立的 control episode，而不是 Python cell 作为生命周期：

- session 第一个 `action.start`（包括 launch、focus、click、hover、键盘、滚动和拖拽）出现前必须成功显示提示层；显示失败时以 `control_indicator_unavailable` fail closed，不执行桌面副作用；
- 同一 session 后续多个 `run_python`、observe/discovery 调用和 Agent 推理间隔共享该 control episode，cell 返回不隐藏提示层，因此正常探索流程不会在每个 tool call 之间闪烁；
- 任一 session activity 刷新该 episode 的 monotonic `last_activity_at`；多个 session 同时活跃时共享同一物理提示层，只有最后一个 episode 结束后才隐藏；
- `close_session` 成功、MCP default session 随 server EOF 关闭、daemon shutdown 或 daemon 进程退出时隐藏；进程异常退出时 Windows 自动销毁 daemon-owned HWND；
- daemon watchdog 每秒检查一次。control episode 连续 5 分钟无 activity 且对应 session 没有 active cell/top-level lease 时，隐藏提示层并记录 `control_indicator.idle_timeout`；busy cell/lease 不得被 idle watchdog 隐藏；
- idle timeout 只结束 control episode，不关闭 session、不终止 worker、不清空 Python globals/snapshot/artifact。之后若出现新的 `action.start`，提示层重新显示；
- session 的正式生命周期合同保持不变：显式 session 不增加自动 TTL。未来若要回收 orphan session，必须采用独立且更长的 retention contract，不能复用 5 分钟视觉提示超时。

Canonical event log 记录 `control_indicator.shown`、`control_indicator.hidden` 和 `control_indicator.idle_timeout`。这些事件用于审计安全提示状态，不计入 completed desktop action，也不改变 cell 的 `has_side_effects`/`partial_effects`。
