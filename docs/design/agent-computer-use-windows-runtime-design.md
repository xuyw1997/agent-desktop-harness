# ADH Windows Runtime 与源码分层设计

日期：2026-07-09

本文补齐 Windows 端从平台能力设计到工程落地之间的层次。它不重复工具表、action path、权限字段；这些仍由 `agent-computer-use-windows-platform-design.md` 负责。本文只定义：

- Windows 进程边界
- `native/windows` 目标目录
- daemon / driver / protocol / session 的职责
- Python CLI 与 Windows native runtime 的连接方式
- Python code-first worker 与共享 SDK 的信任边界
- 与规范 Windows implementation plan 的 stage mapping

## 1. Runtime 边界

Windows 端固定为四层 runtime：

```text
CLI code adapter: adh run_python ─┐
                              ├─ PythonExecutionService
MCP adapter: run_python ──────┘
        ├─ cell compiler / serializer / fixed environment / session client facade
        └─ WorkerManager daemon client
             ↓ named pipe
adhd.exe
        ├─ owns unified session lifecycle / execution lease / worker generation
        ├─ owns policy + event log + artifact paths
        ├─ owns named pipe ACL
        ├─ owns worker capability issuance/revocation
        ├─ supervises adh-python-worker.exe
        │       ├─ persistent Python globals
        │       ├─ trusted Python + computer bindings
        │       └─ private capability calls back to adhd.exe
        └─ supervises adh-windows-driver.exe
             ├─ UIA / MSAA
             ├─ HWND / Win32 windowing
             ├─ WGC / PrintWindow / DXGI capture
             ├─ SendInput / PostMessage / synthetic input
             └─ Windows diagnostics probes

Robot keyword adapter ──────→ adh.sdk.Computer → adhd.exe
```

设计原则：

- CLI、MCP、Robot library 不直接调用 UIA、Win32、WGC、SendInput。
- CLI 与 MCP 是对等 adapter；两者都依赖 `PythonExecutionService`，不得互相调用、启动或解析对方 transport。
- CLI 与 MCP 的 `start_session` / `run_python` / `reset_python` / `close_session` 共享 cell compiler、fixed environment resolver、serializer、daemon session protocol、timeout 和 CellResult contract。
- `adhd.exe` 是 unified session registry、session → worker mapping、top-level execution lease 与 worker generation 的唯一 owner；PythonExecutionService 只提供 transport-neutral facade。cell 持有 lease 时，只允许携带当前 cell capability/correlation 的 child `computer.*` 受控重入；外部 SDK/Robot、第二个 cell、reset/close 立即 `session_busy`，不排队。
- Robot 不执行 cell，直接复用 `adh.sdk.Computer`；CLI 不提供单动作桌面命令。
- agent Python 不在 MCP、daemon 或 driver 进程内执行；只在 trusted、可终止的 worker 中执行。worker 是生命周期边界，不是安全 sandbox。
- 官方 `computer` binding 的 endpoint locator 不接受 env/argv/user config override。daemon 必须拒绝随机、stale 及跨 session/worker generation/cell 的 capability，并在 cell end 或 worker exit 后撤销；不承诺 opaque token 对当前 trusted worker 保密，因为普通 trusted Python 可以 monkeypatch binding 或自行访问 OS pipe/socket。worker 不得直接写 canonical event log。
- `adhd.exe` 是当前用户 session 的可信调度者，不做跨用户、跨 desktop、LocalSystem 服务。
- named pipe DACL 继续只允许当前用户 SID，daemon 连接后继续校验调用方 SID 与 Terminal Session ID；不得为了 Codex shell sandbox 加入 `Everyone`、`ALL APPLICATION PACKAGES` 或其他宽泛 principal。Codex 桌面操作通过 host-managed ADH MCP 进入同一 daemon，普通 PowerShell CLI 直接连接；受限 shell token 被拒绝时返回 `sandbox_ipc_denied`，而不是误报 `daemon_unavailable` 或启动第二个 daemon。
- `adh-windows-driver.exe` 执行所有平台敏感 API，但不拥有长期产品状态。
- `snapshot_id + element_index` 的完整记录由 session 层保存；native UIA handle 只留在 driver 进程或 driver-owned cache 中。
- event log 与 artifact path 由 daemon 统一分配，避免 driver 直接决定用户可见目录结构。

## 2. `native/windows` 目标目录

目标目录：

```text
native/windows/
  Cargo.toml                    # workspace
  rust-toolchain.toml
  crates/
    adh-cli/
      Cargo.toml
      src/
        main.rs
        install_root.rs
        daemon_locator.rs
        python_launcher.rs
    adh-python-worker-launcher/
      Cargo.toml
      src/
        main.rs
        runtime_locator.rs
        worker_launcher.rs
    adh-protocol/
      Cargo.toml
      src/
        lib.rs
        command.rs
        response.rs
        observation.rs
        element_record.rs
        action_result.rs
        diagnostics.rs
        json.rs
        version_identity.rs
      capabilities.yaml        # canonical capability registry
    adh-daemon/
      Cargo.toml
      src/
        main.rs
        daemon_host.rs
        driver_supervisor.rs
        python_worker_supervisor.rs
        python_capability.rs
        session_registry.rs
        python_session.rs
        pipe_server.rs
        pipe_security.rs
        session_locator.rs
        event_log_writer.rs
        artifact_store.rs
        snapshot_store.rs
        policy_gate.rs
        doctor_command.rs
    adh-windows-driver/
      Cargo.toml
      src/
        main.rs
        driver_host.rs
        command_router.rs
        uia/
          mod.rs
          client.rs
          tree_walker.rs
          normalizer.rs
          action_dispatcher.rs
          element_resolver.rs
          pattern_reader.rs
        msaa/
          mod.rs
          fallback.rs
        windowing/
          mod.rs
          window_enumerator.rs
          foreground_guard.rs
          hwnd_inspector.rs
          dwm_bounds.rs
          aumid_resolver.rs
        capture/
          mod.rs
          wgc_capture.rs
          print_window_capture.rs
          dxgi_display_capture.rs
          coordinate_mapper.rs
          screenshot_writer.rs
        input/
          mod.rs
          dispatch_planner.rs
          post_message_input.rs
          send_input_input.rs
          key_sequence_mapper.rs
          clipboard_text_input.rs
          silent_drop_matrix.rs
        diagnostics/
          mod.rs
          token_diagnostics.rs
          uipi_diagnostics.rs
          pipe_diagnostics.rs
          capture_probe.rs
          input_probe.rs
          uia_probe.rs
        policy/
          mod.rs
          sensitive_window_policy.rs
          risk_policy.rs
        ocr/
          mod.rs
          windows_ocr.rs
    adh-windows-bindings/
      Cargo.toml
      src/
        lib.rs                  # thin safe wrappers over windows crate bindings
  tests/
    protocol_contract/
    daemon/
    windows_driver/
    fixtures/
```

Windows 第一版确定使用 Rust。Rust workspace 产出四个可独立检查和签名的 Windows 原生二进制：

```text
adh.exe
adhd.exe
adh-windows-driver.exe
adh-python-worker.exe
```

Python control plane 作为 locked base packages 打包进：

```text
python-runtime/              # pinned python-build-standalone CPython 3.12 + ADH/Robot packages
```

`adh.exe` 与 `adh-python-worker.exe` 都是薄 Rust launcher，通过 `CreateProcessW` 启动真实路径解析后的 sibling `python-runtime\python.exe`，使用隔离环境启动固定 ADH module。launcher 显式转发 stdin/stdout/stderr、exit code、Unicode argv 与 console control，并把 Python child 加入对应 Job Object；不在 Rust 进程内加载 `python312.dll`，也不选择系统 Python。worker launcher 不实现 Windows automation，release artifact 中必须可独立签名、诊断和终止。

Rust 实现约束：

- 使用 `x86_64-pc-windows-msvc` 作为 x64 release target。
- Alpha 最低支持 Windows 11 x64 24H2/build 26100；payload 提供完整 app-local native dependency closure，不依赖机器预装 VC Redist。
- Alpha 只要求 `x86_64-pc-windows-msvc`。ARM64 在 native build、签名、embedded runtime、npm launcher 和真实 ARM64 smoke 全部就绪前显式标记 unavailable，且不生成 placeholder artifact。
- Win32、COM、UIA、WGC、DWM、Token API 通过 `windows` crate 绑定。
- `unsafe` 代码集中在 `adh-windows-bindings` 和少量 backend module 中，业务层使用薄 safe wrapper。
- pipe protocol DTO 使用 `serde` / `serde_json`，不得暴露 native handle。

## 3. 模块职责

| 模块 | 职责 | 不允许做的事 |
|---|---|---|
| `adh-cli` | 产出 `adh.exe`；native 实现 Stage 2 doctor/install/start/stop/status；解析真实 install root；Stage 5 后将 Python/MCP/smoke 命令交给 fixed embedded adapter | 不实现 UIA/WGC/SendInput；不从 cwd/PATH 猜测 sibling runtime；native bootstrap 不依赖 Python |
| `adh-python-worker-launcher` | 产出 `adh-python-worker.exe`，用 `CreateProcessW` 从 fixed embedded runtime 启动 Python worker module并转发 stdio/control/exit | 不选择系统 Python、venv、user site 或外部 `PYTHONPATH` |
| `adh-daemon` | 当前用户 session daemon、named pipe server、authoritative unified session registry/execution lease/generation、driver/worker supervision、policy gate、event/artifact 写入 | 不直接调用 UIA / WGC / SendInput；不解释 Python source |
| `PythonExecutionService` | CLI/MCP 共享的 transport-neutral cell facade、compiler/environment/serializer 和 daemon session client | 不在 adapter 进程维护第二套 session registry；不依赖 argparse、stdout 或 MCP content 类型；不调用另一个 adapter |
| `adh-daemon Python worker supervisor` | 以当前用户 token 启动 trusted worker、分配 `computer.*` capability、处理 timeout、故障清理和 reset | 不在 daemon 内解释 Python source，不声称限制普通 Python 权限 |
| `WorkerManager` | `PythonExecutionService` 使用的 daemon worker protocol client | 不复制 daemon process lifecycle，不把 Job Object 宣称为 sandbox |
| `adh-python-worker` | 执行 trusted Python cell、维护 globals、DTO 序列化、提供 `computer` binding | 不写 canonical action log；普通 Python 绕过 `computer.*` 的副作用不进入 ADH 审计 |
| `adh-protocol` | pipe DTO、错误类型、JSON codec、版本身份、capability registry、contract fixtures | 不引用 Win32/UIA native handle |
| `adh-windows-driver` | Windows 平台 API 聚合与 command routing | 不决定持久 session 目录 |
| `adh-windows-bindings` | `windows` crate 绑定、COM/Win32 unsafe 边界、handle wrapper | 不写产品策略和日志语义 |
| `UIA` | UIA tree walk、normalize、pattern/action、element resolve/relocate | 不把 UIA raw tree 直接暴露给 MCP |
| `MSAA` | UIA 不足时的 legacy fallback | 不作为第一选择覆盖 UIA selector |
| `Windowing` | HWND 枚举、DWM bounds、foreground guard、AUMID/AppX 识别 | 不做无日志、无验证的 foreground takeover |
| `Capture` | WGC、PrintWindow、DXGI、截图 artifact、坐标映射 | 不吞掉黑屏/空图原因 |
| `Input` | action rung 选择、PostMessage、SendInput、键盘映射、剪贴板 fallback、silent-drop 判断 | 不在未记录 attempted/rejected path 的情况下 fallback 到 foreground |
| `Diagnostics` | integrity、UIPI、UIAccess、pipe ACL、WGC、UIA、input probes | 不修改系统状态，repair 命令另行处理 |
| `Policy` | sensitive app/window deny、foreground/global input risk、agent host 防误点 | 不吞掉 deny reason |
| `OCR` | Windows OCR worker 调度 | 不作为 UIA tree 缺失的第一 fallback |

## 4. Python 侧边界

目标 Python 目录：

```text
adh/
  cli.py
  smoke_runner.py
  ipc/
    windows_client.py
  mcp/
    server.py
  platforms/
    windows.py
  sdk/
    computer.py
    models.py
    errors.py
    conditions.py
    protocol.py
  python_runtime/
    execution_service.py
    worker_manager.py
    bindings.py
    cell_compiler.py
    environment.py
    serializer.py
    worker.py
```

`adh/platforms/windows.py` 只做：

- 启动或发现 `adhd.exe`。
- 连接当前 user SID 对应 named pipe。
- 发送稳定 protocol command。
- 把 daemon 返回转成共享 `Observation` / `ActionResult` 模型。
- 将 `scripts/windows/smoke.cmd` 与 Windows real app case 串起来。

`adh/sdk` 负责：

- 定义 `Computer` 的稳定语义方法。
- 定义 `WindowRef` / `Observation` / `ElementRef` / `ActionResult` DTO。
- 让 CLI、Robot library 和 worker bindings 复用同一套 request/response mapping。
- 不直接拥有 UIA/Win32 capability。

`adh/python_runtime` 负责：

- 向 CLI/MCP adapter 提供 transport-neutral `PythonExecutionService`。
- 把 CLI invocation、CLI REPL 和 MCP connection/task 映射到 daemon-owned unified session；不创建独立 context，不拥有 queue 或 worker lifecycle。
- compile cell，并 instrument last expression/source span/control context；不做安全 allowlist。
- 只解析并验证当前 ADH release 自带的 embedded runtime 和 locked package environment；忽略 venv、user site 与外部 `PYTHONPATH`。
- worker module 在 persistent session 的唯一 worker 内维护 globals；Execution Service 本身不维护 globals。
- 预置 `computer`、`session`、`emit`，同时保留完整 Python builtins 和 import 能力。
- 对 last expression、stdout、image/artifact 做有界序列化。
- 响应 timeout、`session_busy`、故障清理和 worker reset。

共享 DTO 不等于所有入口都经过 cell：CLI/MCP code-first adapter 使用 trusted worker；Robot 直接使用 Computer SDK。只有 `computer.*` 路径必须经过 daemon policy；普通 Python OS 调用由 agent host/OS 负责。

它不做：

- 直接加载 `UIAutomationClient`。
- 直接调用 `user32.dll`。
- 直接截图。
- 直接写 UIA element cache。
- 在当前 MCP/CLI 进程内 `exec` agent source。
- 在 `adh/platforms/windows.py` 内解析或切换 Python 环境；固定 runtime 的验证职责属于 `python_runtime/environment.py`。

## 5. Session 与 native handle

Windows `include_tree=true` 由 driver 使用 CUIAutomation8 Raw View subtree cache 一次取得父子关系和属性，不再逐节点读取 live tree。driver 最多执行三轮完整 cache capture，仅用 parent topology、role、automation id 和 class name 比较结构；连续两轮相同即设置 `structure_stable=true`。三轮仍变化时只返回最后一轮完整 capture 并设置 `structure_stable=false`，不得跨轮合并或无限等待。播放进度、name/value、bounds 和状态变化不影响结构稳定性。未请求 tree 时 `structure_stable=null`、`capture_attempts=0`。

Windows 必须和共享 element index 设计对齐：

```text
observe
  → daemon allocates snapshot_id
  → include_tree=true: driver walks UIA/MSAA/HWND and returns normalized element records + native cache ids
  → include_tree=true: daemon writes tree.txt / elements.jsonl / snapshot.meta.json
  → include_screenshot=true: driver captures and daemon writes screenshot.png
  → unrequested tree/screenshot data is neither collected nor persisted
  → agent only sees the requested compact tree/screenshot projection
```

动作解析：

```text
click / type_text / set_value
  → SDK/bindings send snapshot_id + element_index
  → daemon loads snapshot metadata
  → driver validates native cache id / selector
  → driver relocates if safe
  → driver selects action rung
  → daemon writes event log
```

`element_token` 可作为 opaque convenience handle，但不能替代 `snapshot_id + element_index` 成为核心术语。日志必须始终能追溯到 snapshot 和 element index。

## 6. IPC 协议

Named pipe 同时绑定 user SID 与 Windows Terminal Session ID，避免同一用户的 console/RDP session 连接到错误 desktop：

```text
release: \\.\pipe\adh-session-{user-sid}-{terminal-session-id}
all channels: \\.\pipe\adh-session-{user-sid}-{terminal-session-id}
```

daemon singleton scope 是 `(user_sid, terminal_session_id)`。client 必须验证 server process 位于预期 interactive session；跨 session 重连不得静默发生。若无法获得唯一 interactive session，DoctorReport 返回 `run_in_interactive_session`。

请求外壳：

```json
{
  "id": "cmd_001",
  "adh_version": "0.1.10",
  "runtime_id": "adh-python-cp312-win-x64-0.1.10",
  "method": "observe",
  "params": {
    "app": "notepad",
    "include_screenshot": true,
    "include_tree": true
  }
}
```

Python cell 使用独立 protocol method：

```json
{
  "id": "cmd_042",
  "adh_version": "0.1.10",
  "runtime_id": "adh-python-cp312-win-x64-0.1.10",
  "method": "python.cell.execute",
  "params": {
    "session_id": "s_001",
    "worker_generation": 3,
    "code": "for _ in range(8):\n    computer.scroll(window, dy=720)",
    "timeout_ms": 30000
  }
}
```

daemon 与 worker 使用物理分离的 channel：

- cell/control protocol 使用专用 inherited control handles（Windows anonymous pipes）承载 length-prefixed UTF-8 JSON framing；control handles 不作为 stdin/stdout/stderr 暴露，也不得继承给用户 subprocess；
- 用户 stdin/stdout/stderr 使用独立 OS pipes。worker capture 用户输出并写入 `CellResult`，即使 trusted Python、native extension 或子进程直接写 stdout/stderr，也不会进入 control framing；
- `computer.*` capability channel 使用独立 private named pipe，携带 correlation id、opaque token、`session_id`、`worker_generation` 和当前 `cell_id`；daemon 仅允许当前 lease owner 的 child call 重入，并负责 backpressure、EOF/crash detection 和 capability revocation。

任一 control/capability channel EOF、framing error、lease mismatch 或 generation mismatch 都使当前 cell 失败并触发 worker cleanup，不自动重放。用户 stderr 只进入诊断/`CellResult.stderr`，不是 protocol 或 canonical event 输入。

cell 内的 `computer.scroll` 不会变成任意 protocol command。`computer` binding 发送 daemon 发放并绑定当前 session 的 capability call；daemon 根据 binding method 重新构造 typed request，再逐动作执行 policy 和日志。普通 Python 的 subprocess/socket/ctypes 不走该协议。

响应外壳：

```json
{
  "id": "cmd_001",
  "adh_version": "0.1.10",
  "runtime_id": "adh-python-cp312-win-x64-0.1.10",
  "ok": true,
  "result": {},
  "error": null
}
```

协议约束：

- `adh-protocol` DTO 是 CLI/MCP/worker/daemon/driver 的唯一共享边界。
- UIA `IUIAutomationElement`、HWND raw structs、WGC objects 不进入 protocol。
- Computer API、Python execution、daemon protocol 与 DoctorReport 不维护独立 contract version，全部随 `adh_version` 整体升级。
- CLI/MCP/worker/daemon/driver 必须同时满足 `adh_version` 与 `runtime_id` 完全一致，否则分别返回 `version_mismatch` 或 `runtime_identity_mismatch` 并拒绝执行，不做跨版本降级。

### 6.1 capability registry

`native/windows/crates/adh-protocol/capabilities.yaml` 是 Windows public capability inventory 的唯一事实源。代码生成器从 registry 生成 Rust/Python identifiers、平台设计中的 capability 表格和总数；文档不得手写数量。

CI 执行 API inventory diff：registry、生成的 SDK 表面、daemon router 与文档表格任一漂移即失败。新增、删除或重命名 capability 必须在同一个变更中更新 registry、contract fixture 与 `adh_version`。

## 7. Windows Implementation Plan

Windows 的阶段依赖、backlog ID、crate/Python module 映射、测试和完成标准统一见 [`agent-computer-use-windows-implementation-plan.md`](agent-computer-use-windows-implementation-plan.md)。该文件是实施顺序的唯一事实源；本文只维护 runtime 边界和源码职责，不复制阶段步骤。

本文件定义的内容主要落在 implementation plan 的 Stage 1–5；Stage 6 将 native/SDK 与 trusted worker 汇合，Stage 7 消费完整 runtime 做 packaging。Robot library 保留直接复用 `adh.sdk.Computer` 的架构边界，但不属于当前短期 Windows smoke gate。

## 8. 不在本文展开的内容

- Windows 工具表、action path、诊断字段：见 `agent-computer-use-windows-platform-design.md`。
- Python cell、worker 安全、共享 SDK 和 Robot/RPA 映射：见 `agent-computer-use-windows-python-execution-design.md`。
- Python runtime 来源、版本、trusted 模型和跨渠道 packaging：见 `agent-computer-use-python-runtime-packaging-design.md`。
- background / foreground dispatch、silent-drop、坐标协议：见 `agent-computer-use-windows-dispatch-design.md`。
- Windows 单 runtime refresh、release packaging、smoke gate：见 `agent-computer-use-windows-single-runtime-design.md`。
