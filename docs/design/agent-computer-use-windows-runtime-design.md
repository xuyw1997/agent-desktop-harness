# ADH Windows Runtime 与源码分层设计

日期：2026-07-09

本文补齐 Windows 端从平台能力设计到工程落地之间的层次。它不重复工具表、action path、权限字段；这些仍由 `agent-computer-use-windows-platform-design.md` 负责。本文只定义：

- Windows 进程边界
- `native/windows` 目标目录
- daemon / driver / protocol / session 的职责
- Python CLI 与 Windows native runtime 的连接方式
- Python code-first worker 与共享 SDK 的信任边界
- 当前 MVP 到 Windows first usable 的迁移顺序

## 1. Runtime 边界

Windows 端固定为四层 runtime：

```text
CLI code adapter: adh python ─┐
                              ├─ PythonExecutionService
MCP adapter: run_python ──────┘
        ├─ cell compiler / serializer / environment / context lifecycle
        └─ WorkerManager daemon client
             ↓ named pipe
adhd.exe
        ├─ owns session lifecycle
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
- `adh python` 与 MCP `start_session` / `run_python` / `reset_python` / `close_session` 共享 worker manager、cell compiler、fixed environment resolver、serializer、timeout 和 CellResult contract。
- Robot 不执行 cell，直接复用 `adh.sdk.Computer`；CLI 不提供单动作桌面命令。
- agent Python 不在 MCP、daemon 或 driver 进程内执行；只在 trusted、可终止的 worker 中执行。worker 是生命周期边界，不是安全 sandbox。
- worker 只通过 daemon 发放的当前 session capability 调用 `computer.*`；不能连接任意 pipe 或直接写 canonical event log。
- `adhd.exe` 是当前用户 session 的可信调度者，不做跨用户、跨 desktop、LocalSystem 服务。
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
        pipe_server.rs
        pipe_security.rs
        session_locator.rs
        event_log_writer.rs
        artifact_store.rs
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

Windows 第一版确定使用 Rust。Rust workspace 产出三个 Windows 原生二进制：

```text
adh.exe
adhd.exe
adh-windows-driver.exe
```

Python control plane 另产出并打包：

```text
adh-python-worker.exe
python-runtime/              # pinned python-build-standalone CPython 3.12 + ADH/Robot packages
```

`adh-python-worker.exe` 不由 Rust workspace 实现 Windows automation；它是共享 Python package 的隔离执行入口。release artifact 中它必须是独立可签名、可诊断、可由 Job Object 终止的进程身份。

Rust 实现约束：

- 使用 `x86_64-pc-windows-msvc` 作为 x64 release target。
- Alpha 只要求 `x86_64-pc-windows-msvc`。ARM64 在 native build、签名、embedded runtime、npm launcher 和真实 ARM64 smoke 全部就绪前显式标记 unavailable，且不生成 placeholder artifact。
- Win32、COM、UIA、WGC、DWM、Token API 通过 `windows` crate 绑定。
- `unsafe` 代码集中在 `adh-windows-bindings` 和少量 backend module 中，业务层使用薄 safe wrapper。
- pipe protocol DTO 使用 `serde` / `serde_json`，不得暴露 native handle。

## 3. 模块职责

| 模块 | 职责 | 不允许做的事 |
|---|---|---|
| `adh-daemon` | 当前用户 session daemon、named pipe server、driver supervision、policy gate、event/artifact 写入 | 不直接调用 UIA / WGC / SendInput |
| `PythonExecutionService` | CLI/MCP 共享的 cell contract、context lifecycle、compiler/worker/environment/serializer orchestration | 不依赖 argparse、stdout 或 MCP content 类型；不调用另一个 adapter |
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
  ipc/
    windows_client.py
  platforms/
    windows.py
  sdk/
    computer.py
    models.py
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
- 将 `adh dev smoke` 与 Windows real app case 串起来。

`adh/sdk` 负责：

- 定义 `Computer` 的稳定语义方法。
- 定义 `WindowRef` / `Observation` / `ElementRef` / `ActionResult` DTO。
- 让 CLI、Robot library 和 worker bindings 复用同一套 request/response mapping。
- 不直接拥有 UIA/Win32 capability。

`adh/python_runtime` 负责：

- 向 CLI/MCP adapter 提供 transport-neutral `PythonExecutionService`。
- 管理 CLI invocation、CLI REPL、MCP connection/task 三种 execution context；`context_id` 与 desktop `session_id` 分离，每个 context 一个 worker 和串行 cell queue。
- compile cell，并 instrument last expression/source span/control context；不做安全 allowlist。
- 只解析并验证当前 ADH release 自带的 embedded runtime 和 locked package environment；忽略 venv、user site 与外部 `PYTHONPATH`。
- 在持久 execution context 中维护 globals。
- 预置 `computer`、`session`、`emit`，同时保留完整 Python builtins 和 import 能力。
- 对 last expression、stdout、image/artifact 做有界序列化。
- 响应 action budget、timeout、故障清理和 worker reset。

共享 DTO 不等于所有入口都经过 cell：CLI/MCP code-first adapter 使用 trusted worker；Robot 直接使用 Computer SDK。只有 `computer.*` 路径必须经过 daemon policy；普通 Python OS 调用由 agent host/OS 负责。

它不做：

- 直接加载 `UIAutomationClient`。
- 直接调用 `user32.dll`。
- 直接截图。
- 直接写 UIA element cache。
- 在当前 MCP/CLI 进程内 `exec` agent source。
- 在 `adh/platforms/windows.py` 内解析或切换 Python 环境；固定 runtime 的验证职责属于 `python_runtime/environment.py`。

## 5. Session 与 native handle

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

Named pipe：

```text
release: \\.\pipe\adh-session-{user-sid}
dev:     \\.\pipe\adh-dev-session-{user-sid}
```

请求外壳：

```json
{
  "id": "cmd_001",
  "adh_version": "0.1.0",
  "runtime_id": "adh-python-cp312-win-x64-0.1.0",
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
  "adh_version": "0.1.0",
  "runtime_id": "adh-python-cp312-win-x64-0.1.0",
  "method": "python.cell.execute",
  "params": {
    "worker_generation": 3,
    "code": "for _ in range(8):\n    computer.scroll(window, dy=720)",
    "timeout_ms": 30000,
    "max_actions": 100
  }
}
```

cell 内的 `computer.scroll` 不会变成任意 protocol command。`computer` binding 发送 daemon 发放并绑定当前 session 的 capability call；daemon 根据 binding method 重新构造 typed request，再逐动作执行 policy 和日志。普通 Python 的 subprocess/socket/ctypes 不走该协议。

响应外壳：

```json
{
  "id": "cmd_001",
  "adh_version": "0.1.0",
  "runtime_id": "adh-python-cp312-win-x64-0.1.0",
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

## 7. Windows first usable 迁移顺序

当前仓库的 CLI 已有 macOS MVP，Windows 侧应按以下顺序落地：

1. 建立 `native/windows/Cargo.toml` workspace、`adh-protocol` 和能返回 `status` 的最小 `adhd.exe`。
2. 实现 named pipe ACL：dev pipe 只允许当前 user SID，release pipe 允许当前 user SID 和 Administrators。
3. 新增 `adh/platforms/windows.py` 和 `adh.sdk.Computer`，让 `adh dev doctor --json` 在 Windows 上走 daemon，而不是退出。
4. 加入 `adh-windows-driver` skeleton，支持 `driver.status`、`input.probe`、`capture.probe` 的 stub-to-real 过渡。
5. 实现 `launch/list-windows/focus`，以 Notepad 作为 S0 target。
6. 实现 `observe`：UIA tree + WGC/PrintWindow screenshot + snapshot artifact。
7. 实现 `click` 的 UIA Invoke rung 和 stale snapshot guard。
8. 实现 `type_text` 的 UIA ValuePattern rung。
9. 实现 foreground `SendInput` rung；默认 `delivery_mode=auto` 允许 background 失败后自动升级，但必须记录 fallback 和最终 `action_path`。
10. 让 Robot library 通过 `adh.sdk.Computer` 完成同一闭环；桌面诊断通过 `adh dev run_python`，不实现单动作 CLI。
11. 按跨平台 runtime 文档加入 pinned CPython 3.12、trusted `adh-python-worker.exe`、Job Object lifecycle 和 `computer.*` capability pipe。
12. 实现 transport-neutral `PythonExecutionService`，同时接入 CLI `adh python` 和 MCP `start_session` / `run_python` / `reset_python` / `close_session`。
13. 支持 CLI invocation/REPL 与 MCP connection/task context、persistent globals、循环、条件、budget、timeout 和 partial-effect response。
14. 加入 CLI/MCP CellRequest/CellResult contract parity test。
15. 打通 `adh dev smoke s0 --platform windows`、Python cell smoke 和 P0 Windows S1 cases。

完成第 1 到第 14 步后，才算 Windows M2 Python code-first first usable 的最小闭环。

## 8. 不在本文展开的内容

- Windows 工具表、action path、诊断字段：见 `agent-computer-use-windows-platform-design.md`。
- Python cell、worker 安全、共享 SDK 和 Robot/RPA 映射：见 `agent-computer-use-windows-python-execution-design.md`。
- Python runtime 来源、版本、trusted 模型和跨渠道 packaging：见 `agent-computer-use-python-runtime-packaging-design.md`。
- background / foreground dispatch、silent-drop、坐标协议：见 `agent-computer-use-windows-dispatch-design.md`。
- Windows dev install、release packaging、smoke gate：见 `agent-computer-use-windows-dev-release-design.md`。
