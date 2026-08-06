# ADH Windows Implementation Plan

状态：Windows M2/M3 唯一规范性实施计划

日期：2026-07-20

本文把 Windows 设计转成可执行工程 backlog，定义阶段依赖、代码归属、测试、产物和完成标准。Windows 平台、runtime、dispatch、Python execution 与 release 文档继续定义各自技术 contract；本文件是实施顺序和阶段 gate 的唯一事实源。其他文档不得维护第二套编号实施步骤。

公共 API、DTO、错误码或 schema 与本文冲突时，以下 reference 优先：

- [`computer-sdk-api.md`](../reference/computer-sdk-api.md)
- [`doctor-report-api.md`](../reference/doctor-report-api.md)
- [`event-log-api.md`](../reference/event-log-api.md)
- [`robot-library-api.md`](../reference/robot-library-api.md)

backlog 中列出的代码位置是规范性目标路径；目录尚不存在时，由对应 backlog task 创建，不得用长期临时路径替代后再把临时布局当作 contract。

## 1. 目标与边界

Stage 1–6 完成 Windows M2 Python code-first first usable；Stage 7 完成 Windows x64 packaging alpha；Stage 8 修复并锁定以 CLI 为主入口的跨进程 persistent session、daemon-owned worker 与 native fast path；Stage 9–12 补齐公共动作合同、Codex transport、sandbox diagnostics、bounded output 和 app discovery；Stage 13 交付 agent-authored RPA coding/debugging loop。最终用户入口固定为：

```text
CLI: adh start_session / run_python / reset_python / close_session
MCP: start_session / run_python / reset_python / close_session / init_rpa / validate_rpa / run_rpa
```

CLI 与 MCP 是对等 adapter，共同调用 `PythonExecutionService`，不得互相启动、调用或解析对方 transport。桌面操作只通过 Python cell 内的 `computer.*` 进入 daemon；不实现 `adh click`、`adh observe`、`adh type-text` 等单动作 CLI。

Stage 13 之前的已完成计划不包含 Robot/RPA；Stage 13 明确纳入 `ADHLibrary`、fixed Robot runner、validator、agent debugging loop 和 real web RPA。整体计划仍不包含：

- S2 smoke、approval、用户 cancellation。
- ARM64、MSI、winget、MSIX。
- LocalSystem service、kernel driver、UIAccess helper、跨用户 session、secure desktop。
- OCR、完整 MSAA fallback、session-to-source RPA generator、recorder 和 visual workflow designer。
- in-product updater、原位 upgrade orchestration 和自动 rollback；alpha 只支持停止进程后的完整 uninstall + reinstall。

## 2. 依赖图与执行规则

```mermaid
flowchart LR
    S1["Stage 1<br/>合同与构建基础"] --> S2["Stage 2<br/>Daemon 与 Doctor"]
    S2 --> S3["Stage 3<br/>Observe 纵向闭环"]
    S3 --> S4["Stage 4<br/>Action 纵向闭环"]
    S1 --> S5A["Stage 5A<br/>Runtime 与 Worker staging"]
    S2 --> S5B["Stage 5B<br/>Daemon/Install integration"]
    S5A --> S5B
    S4 --> S6["Stage 6<br/>Execution Service + CLI/MCP"]
    S5B --> S6
    S6 --> S7["Stage 7<br/>Packaging Alpha"]
    S7 --> S8["Stage 8<br/>Persistent CLI Repair"]
    S8 --> S9["Stage 9<br/>Action Contract"]
    S9 --> S10["Stage 10<br/>Codex Transport"]
    S10 --> S11["Stage 11<br/>Sandbox Boundary"]
    S11 --> S12["Stage 12<br/>Bounded Output + App Discovery"]
    S12 --> S13["Stage 13<br/>Agent-Authored RPA"]
```

执行规则：

1. Stage 1 是所有工作的前置 gate。
2. Stage 2–4 是 native/SDK 纵向链，必须按顺序完成。
3. Stage 5A（locks、runtime staging、worker module/launcher、environment）可在 Stage 1 后与 Stage 2–4 并行；Stage 5B（daemon supervisor、capability、Doctor 和完整 dev install）必须等待 Stage 2 与 Stage 5A。
4. Stage 6 必须等待 Stage 4 和 Stage 5B 同时完成。
5. Stage 7 只消费 Stage 6 已通过的完整 runtime，不在 packaging job 中补实现或重编译组件。
6. Stage 8 是对 Stage 5B/W5.4 与 Stage 6/W6.3 未完整落地部分的纠偏；在 Stage 8 gate 通过前，不得把同进程 `PythonExecutionService` 测试当作跨 CLI 进程 persistent session 已完成的证据。
7. “完成代码”不等于 task 完成；对应测试、诊断、文档和 stage exit gate 必须在同一变更中通过。
8. API/schema 变化必须同步更新 Rust/Python DTO、contract fixture、reference、capability registry 和 `adh_version`。
9. Stage 13 必须等待 Stage 12；它不允许从 session 自动生成业务 source，agent 是 Robot/Python 代码作者，工具链只负责 scaffold、validate、run、evidence 和 package。

## 3. 阶段总览

| Stage | 目标 | 主要产物 | Exit gate |
|---|---|---|---|
| 1 | 固定 Rust/Python 共享合同、execution DTO 与构建骨架 | Cargo workspace、protocol、SDK/Cell DTO、capability codegen、Windows baseline | Rust/Python contract fixtures 完全一致 |
| 2 | 建立 native CLI bootstrap、当前用户 daemon、session skeleton、driver supervision 与 Doctor | `adh.exe`、最小 `adhd.exe`、session registry、driver status | `S0-02` readiness 通过 |
| 3 | 打通 target management 与真实 Notepad observe | launch/list/get window、HWND/UIA、截图、snapshot/artifact | direct SDK target/observe integration 通过 |
| 4 | 打通 ElementRef click/type、press-key、scroll 与 Calculator | UIA action、foreground SendInput、异常、action payload | direct SDK first-usable action integration 通过 |
| 5 | 建立固定 trusted Python runtime、daemon session/worker core 与完整 dev install | pinned CPython、worker EXE、Job Object、session binding | runtime/worker/install contract 与 `S1-06` 前置验证通过 |
| 6 | 交付共享 Execution Service、CLI/MCP 和 smoke runner | session cell facade、CLI、四个 MCP tools、fixture runner | Windows 适用的 8 个 canonical smoke 全部通过 |
| 7 | 交付可分发安装的 x64 ZIP/npm artifacts | canonical unsigned-alpha payload、分层 manifests、SBOM、checksums、private symbols | 干净 Windows VM installation gate 通过；Authenticode 暂缓 |
| 8 | 修复 CLI 跨进程 session/worker 复用并消除 embedded adapter 冷启动 | daemon-owned persistent worker、current CLI session、native CLI fast path、跨进程 conformance | 多次独立 `adh.exe` 调用复用同一 session/worker/globals，warm overhead 达标 |
| 9–12 | 补齐动作、Codex transport、sandbox diagnostics、bounded output 与 app discovery | 完整 Windows action contract、MCP image/artifact、compact recovery、canonical app resolver | 各 stage 记录的 contract、clean refresh 和 installed probe 通过 |
| 13 | 交付 agent-authored RPA coding/debugging loop 与最小真实网页 smoke | `ADHLibrary`、fixed runner/listener、validator、stable selector、visible Edge accessibility、real-app/web cases | agent 从空白 workspace 编写、失败调试、修改并回归；百度搜索 smoke 通过 |

## 4. Stage 1：合同与构建基础

### 4.1 目标

建立可以独立编译、测试和生成 API inventory 的 Windows workspace。此阶段不调用 UIA/WGC/SendInput，不启动 agent Python。

### 4.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W1.1 | 创建 MSVC x64 Cargo workspace 与 pinned Rust toolchain | `native/windows/Cargo.toml`、`native/windows/rust-toolchain.toml` | `cargo metadata`、workspace build |
| W1.2 | 定义 request/response envelope、版本身份、错误、Doctor/Observation/ElementRef/ActionResult DTO | `native/windows/crates/adh-protocol/src/` | serde JSON golden fixtures、未知字段/错误输入 |
| W1.3 | 建立 Win32/COM safe wrapper crate，集中 `unsafe` | `native/windows/crates/adh-windows-bindings/` | handle lifetime、HRESULT/error mapping unit tests |
| W1.4 | 建立共享 Python SDK DTO 与 protocol codec | `adh/sdk/models.py`、`adh/sdk/protocol.py`、`adh/sdk/computer.py` | Python round-trip、immutability、error mapping |
| W1.5 | 建立 Windows pipe client interface，但先使用 fake transport | `adh/ipc/windows_client.py` | fake request correlation、timeout、malformed response |
| W1.6 | 建立 canonical capability registry、9-method + option readiness metadata 和生成器 | `native/windows/crates/adh-protocol/capabilities.yaml`、`tools/codegen/` | registry → Rust/Python/Doctor/docs inventory diff；ready/deferred method 与 option reason 稳定 |
| W1.7 | 建立跨语言 contract test fixture | `native/windows/tests/protocol_contract/`、`tests/contract/windows_protocol/` | Rust encode → Python decode 及反向完全一致 |
| W1.8 | 建立 runtime/base-package lock schema 与 runtime identity generator | `packaging/python-runtime.lock.json`、`packaging/python-base-requirements.lock`、`tools/packaging/runtime_manifest.py` | identity 只哈希五个锁定输入；canonical JSON 结果确定且与字段输入顺序无关；无 manifest 自引用；未 stage runtime 时 readiness 明确为 unavailable |
| W1.9 | 定义 `CellRequest` / `CellResult` / session lifecycle DTO 与 worker framing codec | `adh-protocol`、`adh/sdk/models.py`、`adh/python_runtime/protocol.py`、contract fixtures | Rust/Python semantic round-trip；只使用 `session_id`，无第二执行身份或每-cell动作计数参数；`session_busy`/`session_not_found` 稳定 |
| W1.10 | 固定 Windows/CRT alpha baseline | Rust target config、release metadata schema | Windows 11 x64 24H2/build 26100；app-local native dependency closure；ARM64 unavailable |

### 4.3 产物

```text
native/windows/ target x86_64-pc-windows-msvc 可编译
adh.sdk DTO 可在开发 Python 3.12 中导入
capability registry 可重复生成 Rust/Python identifiers
adh_version + runtime_id exact-match validator
```

### 4.4 Exit gate

- `cargo fmt`、`cargo clippy --all-targets -- -D warnings`、`cargo test --workspace` 通过。
- Python SDK unit/contract tests 通过。
- Rust/Python 对相同 fixtures 解析后的 JSON 语义值完全一致；除非另有 canonical JSON 规范，不要求 key order 或字节序列一致。
- `version_mismatch` 与 `runtime_identity_mismatch` 在任何桌面调用前拒绝执行。
- capability inventory 无手写数量，生成结果无 drift。
- runtime/base-package locks 能生成稳定 dev `runtime_id`；是否已 stage embedded runtime 由独立 readiness 字段表达。

## 5. Stage 2：Daemon、Driver Skeleton 与 Doctor

### 5.1 目标

在当前交互用户 session 中建立稳定 dev identity，使 CLI 可以发现 daemon、验证 pipe ACL、监督 driver 并返回 canonical `DoctorReport`。

### 5.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W2.1 | 实现 Windows launcher/self-relative install root discovery 与 native bootstrap command router | `native/windows/crates/adh-cli/` | cwd/PATH/symlink-shim 不改变 sibling runtime 定位；doctor/install/start/stop/status 不依赖 Python |
| W2.2 | 实现当前用户 daemon host 与 request router | `native/windows/crates/adh-daemon/src/daemon_host.rs`、`pipe_server.rs` | request correlation、并发 client、graceful shutdown |
| W2.3 | 实现包含 user SID + Windows Terminal Session ID 的 dev/release pipe identity 与 ACL | `pipe_security.rs`、`session_locator.rs` | 当前 user/session 可连接；其他用户/session 拒绝；console/RDP 双 session 不串线 |
| W2.4 | 实现 driver supervisor 和最小 driver `status` | `driver_supervisor.rs`、`adh-windows-driver/src/` | crash/restart、版本不匹配、ready timeout |
| W2.5 | 实现 daemon-owned data root、event/artifact path allocation skeleton | `event_log_writer.rs`、`artifact_store.rs` | 所有可写路径位于 `<ADH_DATA_ROOT>`，禁止写 install root |
| W2.6 | 接入真实 Windows client/platform adapter | `adh/ipc/windows_client.py`、`adh/platforms/windows.py` | daemon unavailable、timeout、identity mismatch |
| W2.7 | 实现 canonical Windows DoctorReport、public API readiness 和 native dev lifecycle commands | daemon `doctor_command.rs`、native `adh.exe` | native-only 为 `ready=false` + `embedded_runtime_not_staged` + `repair_python_runtime`；restart/repair dry-run |
| W2.8 | 实现 product-shaped build/refresh/start/stop 的最小闭环 | native `adh.exe`、`scripts/windows/` | 显式 stop 后用 staging/backup 替换 `%LOCALAPPDATA%\Programs\ADH\payload`、进程启动、pipe probe；失败回滚；无系统 Python |
| W2.9 | 实现 registry 的最小 `runner_probe` executor | `adh/smoke_runner.py`、现有 `adh/smoke_registry.py` | `fixture=none`、timeout、cleanup、machine-readable result、`S0-02` |
| W2.10 | 实现 daemon unified session registry 与 top-level execution lease skeleton | daemon `session_registry.rs`、protocol | create/attach/close、SDK/Robot 顶层调用原子 acquire/release、busy 立即失败且不排队、daemon restart 后 `session_not_found`；暂不启动 Python worker |
| W2.11 | 建立 native dev diagnostics 与 crash evidence | Rust build config、daemon diagnostics、`<ADH_DATA_ROOT>` | `adh.exe`/`adhd.exe`/`adh-windows-driver.exe` PDB mapping、Rust backtrace、minidump、debug/release identity |

### 5.3 产物

```text
%LOCALAPPDATA%\Programs\ADH\payload\adh.exe
%LOCALAPPDATA%\Programs\ADH\payload\adhd.exe
%LOCALAPPDATA%\Programs\ADH\payload\adh-windows-driver.exe
\\.\pipe\adh-session-{user-sid}-{terminal-session-id}
adh doctor --json
```

历史 Stage 2 native-only payload 必须让 DoctorReport 报告 `ready=false`、`python_runtime.mode=unavailable`、error issue `embedded_runtime_not_staged` 和 `next_action="repair_python_runtime"`，且不得广告 CLI/MCP `run_python` ready。`S0-02` 只证明 native daemon/driver/pipe readiness，不代表产品 M2 ready。

### 5.4 Exit gate

- `scripts\windows\refresh.cmd` 能在旧进程已停止后原子替换并启动 daemon/driver skeleton，失败时恢复上一 payload。
- `adh doctor --json` 符合 `DoctorReport` reference。
- daemon/driver/CLI 的 `adh_version` 与 provisional dev `runtime_id` 一致。
- named pipe ACL、同 SID 双 Terminal Session、driver crash/restart 和非交互 session tests 通过。
- canonical `S0-02` 在 Windows 上通过。

## 6. Stage 3：Observe 纵向闭环

### 6.1 目标

通过 direct SDK developer harness 打通 `Computer.list_windows()`、`get_window()`、`launch_app()` 与 `observe()`，对真实 Notepad 返回 UIA tree、截图和 daemon-owned snapshot/artifact。

Stage 3–4 的 direct SDK harness 可以由仓库 Python 3.12 运行，但它只用于 SDK/native integration test，不是 agent execution channel，也不得因此把 CLI/MCP `run_python` 报告为 ready。

### 6.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W3.1 | 枚举窗口并实现 `list_windows/get_window` 唯一解析，规范 HWND/PID/title/class/DWM bounds | driver `windowing/`、`adh/sdk/computer.py` | 隐藏/最小化/关闭窗口、重复标题、zero/ambiguous match |
| W3.2 | 初始化 COM/UIA，walk tree 并 normalize element records | driver `uia/client.rs`、`tree_walker.rs`、`normalizer.rs` | Notepad fixture、空树、超大树、COM failure |
| W3.3 | 实现 WGC window capture 与 PrintWindow fallback | driver `capture/` | 实际 image dimensions、黑屏/空图诊断、fallback reason |
| W3.4 | 统一公开坐标为窗口截图实际像素，左上角为原点 | `coordinate_mapper.rs`、SDK geometry DTO | 100%/150% DPI、负 virtual-screen origin |
| W3.5 | 实现 daemon snapshot store 和 artifact persistence | daemon `snapshot_store.rs`、`artifact_store.rs` | include flags、atomic write、session isolation、fake-clock snapshot TTL 30m/每 session 128/LRU，以及独立 artifact retention 30d |
| W3.6 | 实现 `WindowRef`、`Observation`、`ElementRef` 映射 | `adh/sdk/computer.py`、`models.py` | compact observation、完整 snapshot 中的延迟 ElementRef |
| W3.7 | 建立真实 Notepad observe integration fixture | `native/windows/tests/fixtures/`、`tests/integration/windows/` | tree-only、screenshot-only、两者都关闭/开启 |
| W3.8 | 实现 first-usable `launch_app` | driver `windowing/aumid_resolver.rs`、launch module、`adh/sdk/computer.py` | executable name/path、canonical id、AUMID、args 不经 shell、wait timeout |
| W3.9 | 实现 `observe`、`snapshot.evicted`、`artifact.created/deleted` events | daemon `event_log_writer.rs`、`snapshot_store.rs`、`artifact_store.rs` | ordering、artifact refs、ttl/lru reason、fake-clock 30d deletion、snapshot eviction 不提前删除 artifact、redaction、crash durability |

| W3.10 | 将 UIA observe 改为 CUIAutomation8 Raw View subtree cache，并做有界结构稳定性检测 | `adh-windows-bindings/uia.rs`、Observation/DriverTree DTO、event/artifact metadata | 静态 tree 两轮稳定；name/value 变化不重试；结构持续变化最多三轮并返回最后完整树；QQ 音乐 live regression 保留 scrollbar |

### 6.3 关键 contract

- `include_tree` / `include_screenshot` 精确控制采集与 artifact 创建。
- `Observation.element(index)` 只创建绑定当前 snapshot 的 `ElementRef`，不要求 index 出现在 compact view。
- daemon 保存完整 snapshot；native UIA handle 不进入 protocol。
- tree capture 不跨轮拼接；请求 tree 时必须返回 `structure_stable`、`capture_attempts` 与 `capture_failures`。持续结构变化不是无限等待条件，最多三轮成功采集后返回最后一轮完整快照并标记不稳定；provider/cache 构建失败最多额外重试一次，恢复成功时保留失败 attempt，仍失败则返回 `uia_observation_provider_failed` 和原始 provider facts。
- active snapshot 默认 TTL 30 分钟、每 desktop session 最多 128 个并按 LRU 淘汰；accepted action 在完成前 pin snapshot。artifact retention 独立默认 30 天。该正式 contract 使用 deterministic unit/integration tests，不恢复已删除的 S2 smoke。

### 6.4 Exit gate

- direct SDK harness 能 `launch_app`、`list_windows/get_window` 唯一定位 Notepad，并完成四种 observe flag 组合。
- screenshot dimensions、public bounds 和 event metadata 的坐标转换一致。
- tree/screenshot artifact 由 daemon 分配并写入 `<ADH_DATA_ROOT>`。
- driver crash、capture failure、UIA failure 返回结构化错误，不伪造成功。
- `S1-01` 所需能力已实现；canonical case 延至 Stage 6 通过 trusted cell runner 执行。

## 7. Stage 4：Action 纵向闭环

### 7.1 目标

通过 direct SDK developer harness 完成 ElementRef 驱动的 Notepad click/type、press-key、scroll 与 Calculator click loop；每个动作独立经过验证、dispatch 和 action event payload contract。

### 7.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W4.1 | 根据 snapshot store 解析 ElementRef、检查 stale/relocate 并在 accepted action 期间 pin | driver `uia/element_resolver.rs`、daemon `snapshot_store.rs` | `missing_snapshot`、`unknown_element_index`、`stale_element`、并发 eviction 不影响 pinned action |
| W4.2 | 实现 UIA InvokePattern 与 ValuePattern rung | driver `uia/action_dispatcher.rs`、`pattern_reader.rs` | Calculator invoke、Notepad value、unsupported pattern |
| W4.3 | 实现 foreground SendInput、key sequence mapper 和可靠输入释放 | driver `input/send_input_input.rs`、`key_sequence_mapper.rs` | press-key/chord/sequence、鼠标坐标、foreground verification、异常/timeout 后按键鼠标释放 |
| W4.4 | 实现 first-usable dispatch planner、policy gate 与 action event payload | `dispatch_planner.rs`、daemon `policy_gate.rs`、`event_log_writer.rs` | UIA semantic → foreground fallback、attempted/rejected/final path、deny reason、post-observe verify |
| W4.5 | 实现 SDK action mapping 与异常语义 | `adh/sdk/computer.py`、`adh/sdk/errors.py` | 成功仅 `ActionResult(ok=True)`；失败抛 `ADHActionError` |
| W4.6 | 建立 Notepad/Calculator direct SDK integration | `tests/integration/windows/` | 输入文本、计算 1+2、快捷键、失败后不执行后续语义步骤 |
| W4.7 | 实现 first-usable scroll | driver UIA ScrollPattern + `input/send_input_input.rs`、SDK `scroll` | element/point/window-center target、有界 Python loop、正负 dx/dy、zero 拒绝 |
| W4.8 | 强制 9-method readiness 与 deferred API unavailable errors | daemon router、generated SDK/Doctor metadata | ready method 可调用；deferred method/`include_actions=True` 稳定失败且不产生伪 success |

### 7.3 关键 contract

- action 不接受裸 `element_index`；必须传 `ElementRef`。
- v1 `ActionResult` 只公开成功；rejection/fallback/foreground 细节留在 event log。
- action 失败抛异常，只有调用方显式 `try/except ADHActionError` 才继续。
- `delivery_mode=auto` 优先可靠 UIA semantic path，必要时进行受审计 foreground SendInput fallback；PostMessage 不进入 first-usable critical path。
- 一次 Python cell 不是事务；已完成动作不因后续失败回滚。

### 7.4 Exit gate

- direct SDK Notepad click/type/new-observe 闭环通过。
- direct SDK Calculator 有界循环得到结果 `3`。
- direct SDK `press_key` shortcut 与有界循环 `scroll` 通过，并验证输入状态释放。
- stale/missing/unsupported/verification failure error mapping 通过。
- Stage 4 只验证 action event payload contract；canonical `python.cell.*` parent-child ordering 在 Stage 6 接入真实 cell parent 后 gate。
- `S1-02`、`S1-03`、`S1-04` 所需能力已实现；canonical cases 延至 Stage 6 执行。

## 8. Stage 5：Embedded Python Runtime 与 Trusted Worker

### 8.1 目标

建立 release-locked CPython 3.12 environment 和 daemon-supervised trusted worker。worker 是可终止的生命周期边界，不是安全 sandbox。

### 8.2 Backlog

Stage 5 拆成两个可独立验收的工作包：`5A` 只依赖 Stage 1，负责 runtime/worker payload，并用 fake daemon harness 验证 Stage 1 execution DTO；`5B` 同时依赖 Stage 2 和 `5A`，负责 daemon unified session/worker core、identity、Doctor 与完整 dev install。

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W5.1 (5A) | 填充并验证 Stage 1 定义的 CPython provider/version/checksum 和 base packages locks | `packaging/python-runtime.lock.json`、`packaging/python-base-requirements.lock` | hash、`pyproject.toml` 范围一致性、无遗漏/多余 direct dependency |
| W5.2 (5A) | 实现 Windows x64 runtime staging | `scripts/runtime/stage-python-runtime.ps1`、`dist/runtime-staging/windows/x64/` | interpreter/ABI/stdlib/native extension/import smoke |
| W5.3 (5A) | 使用 Stage 1 DTO 实现 worker entry、专用 inherited control handles 与预置 bindings | `adh/python_runtime/worker.py`、`bindings.py`、fake daemon harness | 单 in-flight；control 与用户 stdio 物理隔离；raw `os.write`/继承 stdio 子进程不能破坏 framing；EOF/framing、serialization |
| W5.4 (5B) | 在 Stage 2 session registry/lease 上实现 authoritative session→worker、cell lease、generation、reset/close 和 Job Object | daemon `python_session.rs`、`python_worker_supervisor.rs` | 每 session 一个 worker；cell 持有 lease，只有匹配 capability/cell correlation 的 child call 可重入；外部调用 `session_busy` 且不排队；cleanup/restart |
| W5.5 (5B) | 实现独立 capability pipe issuance/revocation | daemon `python_capability.rs`、worker `adh/python_runtime/bindings.py` | 随机、stale 及跨 session/generation/cell token 必须拒绝；cell end/worker exit 撤销；locator 不接受 env/argv/config override；不承诺 token 对当前 trusted worker 保密 |
| W5.6 (5A) | 实现固定 environment resolver | `adh/python_runtime/environment.py` | 忽略 venv、user site、外部 `PYTHONPATH`；拒绝环境切换 |
| W5.7 (5A) | 实现 runtime manifest、notices 与 runtime identity 生成器 | `tools/packaging/runtime_manifest.py` | 五个锁定输入的 canonical hash 确定性、字段顺序无关、无 manifest 自引用、可复现输出 |
| W5.8 (5A) | 构建真实 `adh-python-worker.exe` thin launcher | `native/windows/crates/adh-python-worker-launcher/` | `CreateProcessW` 启动 sibling `python.exe -I`/固定 module；专用 control handles 与用户 stdio 分离且 control 不传给子进程；exit/Job Object；runtime identity 固定；worker PDB mapping 与 Python traceback path |
| W5.9 (5B) | 实现 `adh.exe` 到 embedded Python adapter 的固定桥接 | CLI native launcher、embedded `adh` package | `CreateProcessW`、argv/stdin/stdout/stderr、exit code、Ctrl-C、Unicode、cwd；不加载 `python312.dll` 或调用系统 Python |
| W5.10 (5B) | 完整 product-shaped payload 与 Stage 5 readiness probe | `scripts/windows/refresh.cmd`、Doctor | 安装四个 EXE/runtime/manifest，worker/session probe；已有 ADH-owned process 先停止；替换或启动失败时回滚 |

### 8.3 Runtime 布局

```text
<stage_root>\
  adh.exe
  adhd.exe
  adh-windows-driver.exe
  adh-python-worker.exe
  python-runtime\
    python.exe
    python312.dll
    DLLs\
    Lib\
    base-packages\
    runtime-manifest.json
    THIRD_PARTY_NOTICES.txt
```

base runtime 运行时只读；pycache、temp、session artifact 和 Robot output 必须写入 `<ADH_DATA_ROOT>`。

### 8.4 Exit gate

- embedded runtime 不依赖系统 Python、PATH、cwd 或激活 venv。
- worker 能运行完整 trusted Python，并明确报告 `worker_is_security_sandbox=false`。
- `adh.exe` 和 `adh-python-worker.exe` 都只能按自身真实位置解析 sibling runtime；系统 Python、PATH、cwd、venv 和外部 `PYTHONPATH` 不得改变产品 runtime identity。
- timeout/crash/host-exit/reset 能终止 worker 后代并撤销 `computer.*` capability。
- CLI/daemon/driver/worker/runtime manifest 报告同一 `adh_version + runtime_id`。
- daemon 已拥有统一 session/worker core：每 session 最多一个 worker，同 session 不排队 cell，running 时返回 `session_busy`。
- Stage 5 Doctor 可以证明 runtime/worker/session core ready，但产品整体保持 `ready=false`，直到 Stage 6 adapter/conformance 完成。
- `%LOCALAPPDATA%\Programs\ADH\payload` 的完整 refresh 可重复执行；替换前显式停止旧进程，并以 staging/backup 保证失败回滚。
- `S1-06` 的 runtime assertions 可通过 worker integration harness；canonical runner 在 Stage 6 接入。

## 9. Stage 6：Python Execution Service、CLI/MCP 与 Canonical Smoke

### 9.1 目标

将 Stage 4 的桌面能力与 Stage 5 的 trusted worker/session core 汇合，交付 transport-neutral Execution Service facade、CLI/MCP 对等 adapter、persistent session 和真实 smoke runner。

### 9.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W6.1 | 用 Stage 1 DTO 实现 transport-neutral `PythonExecutionService` facade | `adh/python_runtime/execution_service.py` | success/error/timeout、partial effects、last value、emit；facade 不持有 authoritative session state |
| W6.2 | 实现 compiler/instrumentation/serializer | `cell_compiler.py`、`serializer.py` | source span、last expression、bounded output、artifact serialization |
| W6.3 | 集成 Stage 5B session core 与 Execution Service lifecycle API | daemon `python_session.rs`、Python `worker_manager.py` facade | `start/run/reset/close` 只使用 `session_id`；每 session 一个 worker；busy 请求立即失败、不排队；daemon restart/orphan cleanup |
| W6.4 | 实现 CLI adapter | `adh/cli.py` | code/file/REPL、stdout/stderr/exit-code mapping |
| W6.5 | 实现 `adh mcp`、`adh install mcp`、`adh install agent` 与 MCP 四工具 adapter | `adh/mcp/`、CLI registration、shared skill install | schema、connection default session、compact content mapping、client config、skill/MCP 原子安装与回滚 |
| W6.6 | 扩展 Stage 2 runner，加入 `python_cell`、`adapter_parity`、real-app fixture/cleanup orchestration | `adh/smoke_runner.py`、`tests/smoke/` | platform/tier filter、timeout、cleanup、machine-readable result |
| W6.7 | 实现 CLI/MCP parity harness | `tests/contract/python_adapters/` | success、Python error、`ADHActionError`、timeout、emit、artifact、stdout truncation；canonical fields exact、shape fields 等价、adapter-specific fields 分离 |
| W6.8 | 删除/隔离 legacy 单动作入口和旧 hard-coded smoke | CLI/MCP registration、legacy modules | 默认 help/tool inventory 不出现单动作 API |
| W6.9 | 锁定 unified session execution lease contract | `tests/contract/python_sessions/` | cell child capability 可重入；worker-vs-SDK、worker-vs-Robot、SDK-vs-SDK、第二 cell/reset/close 均 `session_busy` 且从未排队；不同 session 隔离 |
| W6.10 | 完成 canonical Python cell event chain | daemon `event_log_writer.rs`、execution facade | `python.cell.start` 早于 child action，end/error/timeout 晚于 child；flush durability、source/value redaction |
| W6.11 | 生成 method + option first-usable readiness 并锁定 deferred 行为 | capability registry、Doctor/API inventory | 9 个 ready method；`delivery/verify/target` option matrix；deferred method/option 返回规范错误 |
| W6.12 | 建立 Windows M2 event conformance suite | `tests/contract/event_log/windows_m2/` | identity、cell/action/observe 分类与 ordering、partial effects、policy、timeout、artifact、redaction/durability、unknown field/kind |

### 9.3 Session contract

- 不存在独立 execution context；`session_id` 同时标识桌面状态、event/artifact、唯一 worker 和 Python globals。
- `adhd.exe` 是 session registry、worker mapping、top-level execution lease 和 generation 的唯一事实源；`PythonExecutionService` 只是 transport-neutral facade。
- cell 在整个执行期间持有 lease，只有匹配当前 capability、`cell_id` 与 correlation 的 child `computer.*` 可受控重入；外部 SDK/Robot 或其他 lifecycle/cell 请求立即 `session_busy`。
- `start_session` 创建 session 与唯一 worker；显式 session 不设自动 TTL，只由 `close_session` 或 daemon shutdown 清理。
- 同一 session 同一时刻最多执行一个 cell；不建立 queue，running 时新 cell/reset/close 返回 `session_busy`。
- `reset_python` 重建该 session 的 worker，不清除 session identity、event/artifact 或副作用。
- `close_session` 只关闭 idle session；daemon restart 后旧 id 返回 `session_not_found`。
- v1 不提供用户 cancellation；内部 timeout/crash/host-exit cleanup 仍必须工作。

### 9.4 Exit gate

以下命令必须使用同一个 embedded runtime 和 Execution Service：

```powershell
adh run_python --code "computer.observe(computer.get_window(app='Notepad'))"
scripts/windows/smoke.cmd run S1-03 --platform windows
scripts/windows/smoke.cmd run --tier S0 --platform windows
scripts/windows/smoke.cmd run --tier S1 --platform windows
```

MCP 默认 tool inventory 必须且只能包含：

```text
start_session
run_python
reset_python
close_session
```

Windows 适用的 canonical smoke 必须全部通过：`S0-01`、`S0-02`、`S1-01`、`S1-02`、`S1-03`、`S1-04`、`S1-06`、`S1-07`。`S0-03` 是 macOS-only，不进入 Windows gate。

`DoctorReport.ready` 必须为 `true`，且 CLI、daemon、driver、worker、runtime manifest 各自独立报告完全一致的 `adh_version + runtime_id`；不得由单一 manifest 值伪装多组件探测。

first-usable public surface 固定为 `connect`、`list_windows`、`get_window`、`launch_app`、`observe`、`click`、`type_text`、`press_key`、`scroll`。ready options 固定为 `delivery=auto|foreground`、`verify=auto|none` 及 reference 中的 target forms；`delivery=background`、显式 `verify=tree|screenshot`、`list_apps`、`focus_window`、`double_click`、`perform_secondary`、`set_value`、`drag`、`verify` 与 `observe(include_actions=True)` 保持明确 unavailable。

以上是 Stage 6/7 first-usable 的历史 gate；Stage 9 完成后由下文的新 capability inventory 覆盖，不再代表当前 readiness。

`S1-07` 必须是成功路径：CLI/MCP 均为 `status=ok`、`error=null`、至少一个 completed child action、`has_side_effects=true`、`partial_effects=false`，且 child event ids 能在各自 canonical log 中解析。每个 case 必须产生 machine-readable result、canonical event log、artifact references、cleanup result、`adh_version` 和 `runtime_id`。event conformance 使用 Windows M2 profile，只 gate identity、cell/action/observe 分类与 ordering、partial effects、policy deny、timeout、artifact、redaction/durability 和 unknown-field handling；Robot/RPA events 不进入 M2。至此完成 Windows M2 first usable。

## 10. Stage 7：Windows x64 Packaging Alpha

### 10.1 目标

从 Stage 6 已验证的源码和 locks 只构建一次 canonical x64 payload，完成显式 unsigned 状态记录、分层 manifest、静态验证、ZIP/npm 渠道封装和干净 Windows VM live gate。Authenticode 证书、publisher 和 timestamp 暂缓，不阻塞本阶段的分发安装目标。

### 10.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W7.1 | 实现唯一 Windows release payload builder | `scripts/release/build-windows.ps1` | fresh checkout reproducibility、Windows 11 24H2/build 26100 x64、app-local dependency closure、ARM64 unavailable metadata |
| W7.2 | 将 Authenticode 作为暂缓的可选后续步骤保留 | `scripts/release/sign-windows.ps1` | 默认流程不需要证书；显式调用签名时仍要求 certificate/publisher/timestamp 完整有效 |
| W7.3 | 静态验证 canonical payload identity 与 runtime layout | `scripts/release/verify-windows.ps1` | unsigned 或完整 signed 状态一致、PE identity、manifest、ABI、locks、各 EXE version probe、no system Python；拒绝混合/无效签名状态，不伪造 live `ready=true` |
| W7.4 | 从唯一 canonical payload 生成 ZIP 与 npm staging | `scripts/release/package-windows.ps1` | payload file hashes byte-for-byte reuse、channel checksum、无 ARM64 placeholder |
| W7.5 | npm launcher self-relative 发现 sibling runtime | `packaging/npm/bin/`、`packaging/npm/dist/windows/x64/` | global shim、随机 cwd、PATH/venv 不改变 identity |
| W7.6 | 生成 SBOM、THIRD_PARTY_NOTICES 和 release metadata | packaging scripts | payload coverage、lock/checksum traceability |
| W7.7 | 建立 Windows build/payload-manifest/static-verify/package CI | `.github/workflows/` | canonical unsigned-alpha payload artifact 只生成一次；ZIP/npm 下游 download + reverify，不重编译 |
| W7.8 | 建立固定拓扑的 clean Windows interactive VM E2E | CI/VM scripts | 支持的最低 Windows build、交互且未锁屏、固定 locale/DPI/display、无 Rust/系统 Python、8 个 Windows smoke |
| W7.9 | 为四个 EXE 写入并验证 PE version resource | Rust build/resource config、verify script | file/product version、architecture 与 manifest 一致；签名存在时 publisher 也必须一致 |
| W7.10 | 执行一次真实 npm package lifecycle 并保留 tested `.tgz` | npm staging/publish scripts | pinned Node/npm major、`npm pack` 一次、temp prefix global install、随机 cwd、stop/uninstall；prefix 无 package/shim，保留 `<ADH_DATA_ROOT>` |
| W7.11 | 在最低支持系统 gate Windows/CRT baseline | runtime/release metadata、CI matrix | Windows 11 24H2/build 26100 clean VM、无 VC Redist 前置依赖、app-local closure 完整 |
| W7.12 | 验证安装 payload 运行时不可变 | clean VM assertions | pycache/temp/session/Robot output 仅写 `<ADH_DATA_ROOT>`，install root hash 不变 |
| W7.13 | 验证按渠道区分的完整卸载/重装边界 | ZIP/npm lifecycle tests | ZIP：新/空目录→run→`adh stop`→删除目录；npm/dev install：running 时拒绝受支持的覆盖/卸载；完整 reinstall；无 updater/rollback |
| W7.14 | 生成分层 manifests 与最终 checksums | packaging scripts | runtime identity 只哈希五个锁定输入且无自引用；签名前 runtime manifest 不含 ADH EXE hash；签名后 payload manifest 覆盖除自身外的最终文件；ZIP/TGZ checksum 覆盖 manifest 并最后生成 |
| W7.15 | 生成并上传私有 symbols artifact | Rust release build、CI | 四个 EXE PDB/minidump build identity 可映射；ZIP/npm 不含 PDB |
| W7.16 | 建立 packaged first-usable conformance | `tests/contract/windows_first_usable/`、clean VM | 真实调用 9 个 ready method；逐项验证 deferred methods/options 错误、Doctor inventory 与 package path 一致 |

### 10.3 Release pipeline

```text
build payload + runtime-manifest
  → record all four ADH EXEs as unsigned (Authenticode held)
  → generate payload-manifest + static verify
  → upload canonical unsigned-alpha payload + private symbols artifact
  → GitHub ZIP job / npm staging job 下载同一 payload
  → ZIP checksum / npm pack once + TGZ checksum
  → clean interactive Windows VM install + live Doctor/conformance/smoke
  → publish the exact tested ZIP/TGZ
```

下游 job 不得重新编译 Windows binaries。渠道封装只允许把 canonical payload 原样放入 ZIP 或 npm package；payload 内文件 hash 必须完全一致。Alpha 不生成 ARM64 artifact、placeholder directory 或伪装成 ARM64 的 x64 payload。第三方 `python.exe`/DLL/PYD 不使用 ADH 证书重签，但必须由 pinned upstream checksum、payload manifest 和 SBOM 覆盖。

### 10.4 Exit gate

- GitHub Release ZIP 与 npm package 消费同一 canonical unsigned-alpha x64 payload；npm publish 使用 clean VM 实际测试过的同一个 `.tgz`。
- 四个 exe 的 unsigned 状态、file/product version 与 manifest 一致；不得混入部分签名或无效签名。Authenticode、publisher、timestamp 作为后续 gate 暂缓。
- ZIP/npm 不依赖系统 Python；随机 cwd 与 npm global shim 可工作。
- live release-mode DoctorReport `ready=true`、packaged first-usable conformance、CLI/MCP parity 和 Windows 适用的 8 个 canonical smoke 在干净 VM 通过。
- checksums、manifest、SBOM、notices 覆盖完整 native/Python payload。
- clean VM 验证 supported minimum Windows build、固定 `en-US` locale/DPI/display、交互且未锁屏；S1 real-app fixture 的可见文本属于该固定 fixture contract，后续再用 automation id/control type 消除 locale 依赖。
- install root 在运行后 hash 不变；cache/temp/session/Robot output 只写 `<ADH_DATA_ROOT>`。
- ZIP 渠道不宣称阻止 Explorer/PowerShell 强制删除，只支持新/空目录解压、`adh stop`、删除目录和完整重新解压；npm/dev install 在受支持的命令路径中检查 running process。alpha 不包含 updater、原位 upgrade orchestration 或自动 rollback。
- 至此完成 Windows M3 packaging alpha。

## 11. Stage 8：CLI Persistent Session 与 Native Fast Path 修复

### 11.1 背景与目标

Stage 5B/W5.4 与 Stage 6/W6.3 的规范要求 `adhd.exe` 成为 session registry、session → worker mapping、top-level execution lease、worker generation 与 worker lifecycle 的唯一事实源；每个 persistent session 必须由 daemon 监督唯一 `adh-python-worker.exe`，Python globals 必须跨 adapter 进程存活。

Stage 8 已把 session/lease、worker supervisor、globals、cell id、timeout 与 cell event 的事实源收敛到 daemon。`adh run_python --session-id <id>` 只 attach daemon session identity；多个独立 CLI 进程复用同一 worker 与 globals，合同测试验证 worker pid/generation。

Stage 8 的用户目标是：

```powershell
adh run_python --code "value = 40"
adh run_python --code "value += 2; emit(value)"
# 两次是独立 adh.exe 进程，但返回相同 session_id/worker_generation，第二次结果为 42

adh reset_python
adh close_session

adh start_session
adh run_python --file one-shot.py
adh close_session
```

无 `--session` 的 `--code` / `--file` 默认使用 daemon-scoped current CLI session，不存在时惰性创建；`--session <id>` 使用显式 persistent session；只有 `--ephemeral` 创建、执行并关闭一次性 session。current CLI session 按 `(user_sid, terminal_session_id, development/release identity)` 隔离，由 daemon 保存指针，不写入项目目录或依赖父 shell 环境。daemon restart 后 current 指针与 session registry 一起消失；下一次隐式调用创建新 session，显式旧 id 返回 `session_not_found`。

### 11.2 Backlog

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W8.1 | 固定 CLI persistent/default/ephemeral 合同并记录当前实现偏差 | 本文、`agent-computer-use-windows-python-execution-design.md`、CLI/reference docs | 文档命令、lifecycle、错误和清理语义一致；不再宣称 `--code` 默认一次性 |
| W8.2 | 扩展 Rust/Python execution protocol，增加 daemon `python.run` 与 worker-internal execute/capability context DTO | `adh-protocol/src/execution.rs`、`adh/sdk/models.py`、`adh/sdk/protocol.py`、`adh/python_runtime/protocol.py` | Rust/Python golden round-trip；public `CellRequest` 与 internal worker envelope 分离；unknown/malformed frame 拒绝 |
| W8.3 | 完成 daemon-owned worker control/capability channel | `adh-daemon/src/python_worker_supervisor.rs`、`python_capability.rs`、`adh-python-worker-launcher/`、`adh/python_runtime/worker.py`、`bindings.py` | control 与用户 stdio 物理隔离；child handle inheritance；cell capability 只在匹配 session/generation/cell 时有效；EOF/framing/crash 清理 |
| W8.4 | 将 `session.create/run/reset/close` 与 persistent worker lifecycle 串联 | `adh-daemon/src/python_session.rs`、`request_router.rs`、`daemon_host.rs` | create 启动唯一 worker；跨请求 globals 保留；reset 保留 session id、generation +1 并清空 globals；close/daemon shutdown 终止 worker/descendants |
| W8.5 | 把 lease、timeout、crash 与 canonical cell event 移到 daemon | `python_session.rs`、`python_worker_supervisor.rs`、`event_log_writer.rs`、`request_router.rs` | 同 session 第二 cell/reset/close 立即 `session_busy` 且不排队；timeout/crash 撤销 capability、清 lease、推进 generation；不自动重放；event ordering/redaction/durability |
| W8.6 | 将 Python `PythonExecutionService`/`WorkerManager` 改为无权威状态的 daemon client facade | `adh/python_runtime/execution_service.py`、`worker_manager.py` | adapter 不创建 `TrustedWorker`、不保存 session map/globals、不过滤成第二套 lease/event owner；两个独立 facade attach 后看到同一 globals |
| W8.7 | 实现 current CLI session 与完整 lifecycle UX | `adh/cli.py`、daemon session registry/protocol | `--code/--file` 默认 current；`--session` 显式隔离；`--ephemeral` 无遗留；`session start/current/use/list/reset/close` 语义和 JSON 输出稳定 |
| W8.8 | 在 Rust `adh.exe` 中实现四个 execution command 的 native fast path，直接调用 daemon protocol | `adh-cli/src/main.rs`、`adh-daemon/src/client.rs`、`adh-protocol` | code/file/timeout/session/emitted/stdout/stderr/exit code parity；运行 cell 时不启动 embedded Python adapter，用户 Python 仍只在固定 worker runtime 执行 |
| W8.9 | 建立真实跨进程 persistent-session conformance | `tests/contract/python_sessions/`、`tests/integration/windows/`、`tests/contract/python_adapters/` | 至少三个独立 `adh.exe` 进程复用同一 session id、worker PID、generation 和 globals；测试能在旧 adapter-local 实现上失败 |
| W8.10 | 加入 CLI 性能与输出回归门槛 | Windows integration benchmark、smoke runner | warm no-op 外层 overhead 当前开发机目标 P50 < 1s，12-cell workflow 相比修复前约 84s 外层开销至少下降 5 倍；结果体不无意重复 observation/artifact 大对象 |
| W8.11 | 同步 dev/release payload、Doctor、CLI 文档和分发 skill | dev/release scripts、Doctor、README、`skills/adh/` | 四 EXE/runtime identity 一致；stable install path；ZIP/npm/dev install 均包含新 daemon/CLI/worker；skill 明确 start/reuse/reset/close 与 `--ephemeral` |

### 11.3 实施顺序

1. 先完成 W8.1–W8.2，固定合同和跨语言 DTO。
2. 完成 W8.3–W8.5，使 daemon 能独立拥有并驱动 persistent worker；在此之前不得用 CLI 层缓存掩盖 worker 仍位于 adapter 进程的问题。
3. 完成 W8.6–W8.7，移除 adapter-local authoritative state，并开放 current/explicit/ephemeral CLI lifecycle。
4. 完成 W8.8，使每次独立 CLI 调用不再为 adapter 冷启动 embedded Python；persistent worker 仍使用 release-locked embedded runtime。
5. 完成 W8.9–W8.11，通过跨进程、故障、性能、安装与分发 gate 后再声明修复完成。

开发和验证期间保持 `native/windows/target` 稳定，不运行 `cargo clean`；若公司端点安全软件阻止新的或变化后的 build/worker EXE，立即停止该次执行，保留命令与稳定路径供人工临时放行，不切换临时 target 或替代执行路径。

### 11.4 Session 与故障合同

- daemon 中每个 persistent session 恰好映射一个 live worker；adapter 进程退出不得结束显式/current CLI session。
- current CLI session 最多一个，避免隐式调用无限产生 orphan session；并行 agent/task 必须使用显式 session id。
- `reset` 只在 idle 时成功，终止旧 worker/descendants、撤销 capability、推进 generation 并启动新 worker；session identity、event 与 retained artifacts 保留。
- `close` 只在 idle 时成功，终止 worker/descendants、撤销 capability、删除 session，并在关闭 current 时清空 current 指针。
- cell timeout、worker crash、control/capability EOF 或 framing 错误必须失败当前 cell、保留 `partial_effects` 事实、清理 worker、推进 generation，且绝不自动重放。
- worker stdout/stderr 与 control/capability framing 物理隔离；普通 trusted Python 不是安全 sandbox，权限仍由 agent host 与 OS 决定。
- daemon shutdown 清理所有 worker；daemon restart 后旧显式 id 不自动复活。

### 11.5 Exit gate

以下独立进程序列必须通过：

```powershell
adh start_session
adh run_python --code "value = 40"
adh run_python --code "value += 2; emit(value)"
adh reset_python
adh run_python --code "emit('value' in globals())"
adh close_session
```

必须证明：

- 前四次 persistent 调用使用相同 `session_id`、worker PID 与 `worker_generation`，结果依次包含 `40`、`42`、`42`；
- reset 后 session id 不变、worker PID 变化、generation 增加且 `value` 不存在；
- close 后 worker 与后代退出，旧 id 返回 `session_not_found`；
- ephemeral 调用结束后 daemon 无对应 session/worker；
- 同 session 并发 cell/reset/close 立即 `session_busy`，不同 session 可并行；
- timeout、worker crash、daemon restart、stale capability、malformed frame 与 CLI 中断测试通过且无 orphan worker；
- native CLI fast path 不启动 adapter Python，随机 cwd、PATH、venv 与外部 `PYTHONPATH` 不改变 worker runtime identity；
- CLI/MCP `CellResult` canonical fields 保持 parity，Windows canonical smoke、packaged first-usable conformance、dev install 和 release static verification 全部通过；
- warm no-op CLI 调用在当前开发机达到 W8.10 性能门槛，并保存机器可读 benchmark evidence。

Stage 8 gate 通过后，才可以恢复“Stage 5/6 persistent worker 已完整交付”的声明，并重新生成 Windows 分发产物。

### 11.6 Stage 8 完成记录（2026-07-21）

状态：`gate_passed`。

- daemon 已成为 session、worker、generation、cell lease、capability 和 canonical cell event 的唯一 owner；Python adapter 仅保留无状态 client facade。
- `adh start_session/run_python/reset_python/close_session` 已走 Rust native fast path；默认 current、显式 `--session-id`、reset/close/timeout/exit-code 合同已落地。
- 五项真实 Windows 集成测试使用独立 `adh.exe` 进程验证了 session id、worker PID、generation、globals、reset、ephemeral、timeout recovery 和 `session_busy` 不排队。
- 当前开发机 12-cell warm benchmark 为 P50 `149.37ms`、workflow `2474.10ms`，相对修复前约 `84000ms` 外层开销提升 `33.95x`；机器可读证据写入 `.adh-dev/logs/stage8-cli-benchmark.json`。
- Python 项目测试 `66 passed, 7 skipped`；Windows contract gate `60 passed`；Rust workspace 的 daemon/protocol/bindings/driver 测试全部通过。
- dev install、canonical unsigned-alpha payload、ZIP 和 npm 已重新生成并验证；payload 为 4678 个文件，skill 只依赖 `SKILL.md` 与 references，不再分发 `agents/openai.yaml`。

本记录只关闭 Stage 8 CLI/persistent-session 修复；Codex host 的 screenshot/image content transport、应用发现和其他独立问题仍由对应设计工作项跟踪。

## 11.7 Stage 9：补齐 Windows 动作合同

状态：`gate_passed`（2026-07-21）。

目标：实现先前 deferred 的 `focus_window`、`double_click`、`perform_secondary`、`set_value`、`drag`、`verify`，并启用 `observe(include_actions=True)`。`list_apps` 仍独立留在应用发现 backlog；`delivery=background` 与显式 `verify=tree|screenshot` 不在本 stage 扩围。

| ID | 工作 | 代码位置 | 必须测试 |
|---|---|---|---|
| W9.1 | 扩展 daemon/driver action protocol 与 capability inventory | `adh-protocol`、daemon router、generated capability files | 15 个 ready method；仅 `list_apps` deferred；Rust/Python inventory 无 drift |
| W9.2 | 实现显式窗口聚焦、真实 pointer 双击与连续拖动 | Windows bindings/driver | 前台切换被验证；双击不退化为两次 Invoke；拖动始终释放左键 |
| W9.3 | 采集并执行 snapshot 披露的 secondary action | UIA cached Raw View、snapshot store、daemon resolver | action id/label 大小写不敏感匹配；未披露 action 稳定返回 `unsupported_action` |
| W9.4 | 实现结构化 `set_value` | UIA ValuePattern | 直接替换并可验证；不支持 ValuePattern 时不做键盘 fallback |
| W9.5 | 实现单次观察的结构化 `verify` | daemon router、Python SDK | 六种 v1 condition；不匹配返回 `ok=true, matched=false, attempts=1` |
| W9.6 | 同步 SDK、CLI worker、packaged conformance、reference 与分发 skill | Python SDK、tests、docs、`skills/adh/` | direct SDK/CLI 调用一致；开发安装和 release payload 包含同一能力表 |

Stage 9 exit gate：

- `focus_window` 使用 `SetForegroundWindow`/`AttachThreadInput` 路径，并记录 foreground before/after；
- `double_click` 和 `drag` 只使用窗口截图坐标或 snapshot 元素 bounds，执行前必须通过 policy/foreground gate；
- `observe(include_actions=True)` 从同一次 cached Raw View observation 生成 actions，`perform_secondary` 只能执行该 snapshot 披露的 id/label；
- `set_value` 仅使用 UIA ValuePattern，`verify=auto` 校验最终值；
- `verify` 恰好触发一次 tree observation，支持 `text_visible`、`tree_contains`、`window_title_contains`、`element_exists`、`element_enabled`、`element_focused`；
- Python contract、Rust workspace、Notepad packaged conformance 与动作事件测试通过后，Stage 9 才能标记 `gate_passed`。

完成证据：Rust workspace tests 全部通过（daemon 27、protocol contract 8、Windows bindings 28、driver 3）；Python 全量 `68 passed, 8 skipped`；skill validator 通过；完整 `refresh.cmd` 成功；安装后的 CLI 在记事本新标签页真实执行并返回 `perform_secondary/focus_window/set_value/double_click/drag ok=true`，`verify attempts=1, matched=true`。

## 11.8 Stage 10：Codex MCP 注册与图片/artifact transport

状态：`gate_passed`（2026-07-21 20:54:30 +08:00）。

目标：关闭集成测试问题 P0-5、P0-7 与 P2-1，使 Windows 开发安装能把 ADH 作为本地 STDIO MCP server 注册到 Codex、验证四工具 inventory，并让 observation screenshot 以真正的 MCP image content 进入模型；CLI-only host 通过稳定 artifact id 导出同一份 daemon-owned artifact，不再猜测或复制内部 data-root 路径。

合同：

- `adh install mcp --client codex --scope user|project` 写入 Codex `config.toml` 的 `[mcp_servers.adh]`，command 必须是当前安装 identity 下的绝对 `adh.exe`，args 固定为 `["mcp"]`；重复安装幂等，不破坏其他配置。
- `adh install agent --client <client> --scope user|project` 在上述 MCP 配置和 inventory probe 成功后原子替换 `~/.agents/skills/adh`；失败恢复原配置和原 skill，且不得触碰其他共享 skill。
- `adh mcp` 无子命令时仍启动 STDIO server；`adh mcp status --client codex` 同时检查配置和真实 server `tools/list`。当前 inventory 必须且只能为 `start_session/run_python/reset_python/close_session/init_rpa/validate_rpa/run_rpa`。
- Windows dev `refresh` 安装 CLI/runtime/skill 后同步注册 user-scoped Codex MCP，并在 verify 阶段执行 status probe；使用者需重启 Codex host 才能刷新工具清单。
- worker 将 cell 内 daemon 创建的 artifact refs 汇总到 `CellResult.artifacts`，按 artifact id 去重；MCP adapter 选择最后一个非 redacted screenshot artifact 作为主图。
- MCP `run_python` 只通过 `content` 返回结果：第一个 text block 是 compact agent-facing JSON，图片只出现在后续标准 image block，不返回 `structuredContent`。Windows BMP 在 adapter 内确定性转为 PNG；图片缺失、过大、损坏或不可读时保留 cell 状态并返回明确 textual fallback，不把成功 cell 伪装成失败。MCP STDIO 固定使用 UTF-8，不能继承中文 Windows 上的 GBK code page。
- image block、`CellResult.artifacts` 与 emitted observation 必须引用同一 daemon artifact id；单次 tool result 最多内联一个主截图，避免多个 observation 造成无界图片输出。
- CLI 提供 `adh artifact get <id>` 与 `adh artifact export <id> --output <path>`；get 返回规范 `ArtifactRef`，export 从 daemon 校验后的 artifact path原子复制到 host 指定路径并返回 exported path、size 与 sha256。默认拒绝覆盖，显式 `--force` 才可替换。
- artifact id 不能解释为路径；daemon 只允许查询自己 data root 中已登记或可重新发现的直接子文件，CLI 不接受任意 source path。

Stage 10 exit gate：

- Codex user/project config 安装、幂等更新、其他配置保留和错误配置诊断测试通过；
- 真实 installed `adh.exe mcp` 初始化和 `tools/list` probe 返回且只返回当前七个工具；
- MCP adapter 对 BMP→PNG、image content、单图选择、去重、size limit 和 textual fallback 的合同测试通过；
- CLI artifact get/export 覆盖不存在、拒绝覆盖、`--force`、hash/size 一致与 daemon restart 后重新发现；
- 完整 refresh 在沙箱外通过，`adh mcp status --client codex` 报告 configured/probe/inventory 全部 ready；
- Codex 重启后的新任务中七个 ADH 工具可见，`run_python` 能收到可解码 screenshot，`init_rpa/validate_rpa/run_rpa` 能返回结构化初始化/校验/运行结果。

验证证据（2026-07-21 20:54:30 +08:00）：聚焦 Python contract `9 passed`；完整 Python suite `76 passed, 9 skipped`；Rust workspace 共 67 项通过；`refresh.cmd` 五阶段通过；installed `adh.exe mcp status --client codex --scope user` 返回 configured/probe ready 且 inventory 精确为四工具；真实 installed MCP/Notepad transport 测试 `1 passed`，收到可解码 PNG，并以同一 artifact id 通过 CLI 导出 BMP、校验 size 与 SHA-256。Codex host 需在安装后重启或新建任务以重新加载 MCP 工具清单。

## 11.9 Stage 11：Codex sandbox 与 daemon IPC 边界

状态：`gate_passed`（2026-07-22 17:23:27 +08:00）。

目标：关闭集成测试问题 P0-6，不放宽当前用户 SID + Terminal Session 的 named-pipe 安全边界，同时让 Codex 默认 sandbox 下的桌面工作流通过 host-managed ADH MCP 稳定访问 daemon，并让 shell CLI 对访问拒绝给出准确诊断。

合同：

- daemon pipe DACL 保持当前用户 SID only，连接后继续校验 caller SID 与 Terminal Session ID；禁止加入宽泛 principal 来兼容 sandbox。
- Codex task 已加载 `start_session/run_python/reset_python/close_session` 时，skill 与仓库执行约定要求桌面操作优先走 MCP；CLI-only、人类 PowerShell和原生 conformance 仍直接连接 daemon。
- Windows CLI 将 named-pipe `ERROR_ACCESS_DENIED`/`PermissionDenied` 映射为标准错误 `sandbox_ipc_denied`，恢复动作固定为 `use_registered_mcp_or_run_cli_outside_sandbox`；pipe 不存在或超时仍为 `daemon_unavailable/start_daemon`。
- `adh doctor --json` 在访问拒绝时返回 pipe、原始 OS error、client SID、Terminal Session、desktop 与 integrity 诊断；`adh start` 遇到该错误立即返回，不得误启动第二个 daemon。
- skill/AGENTS 明确：MCP 已加载时使用 MCP；未加载时仅在 sandbox 外检查/安装 MCP 并重启 Codex；不得削弱 ACL 或切换非 ADH 桌面路径。

Stage 11 exit gate：

- 错误分类单元测试覆盖 access denied 与 missing pipe，生成的 Python/Rust/fixture error-code registry 无漂移；
- 默认 Codex shell 中 `adh doctor` 返回 `sandbox_ipc_denied` 和正确 recovery，不再返回 `daemon_unavailable/start_daemon`；
- 同一任务的 host-managed ADH MCP 能在无需 shell 提权的情况下完成 `start_session/run_python/close_session`；
- 普通 sandbox 外 PowerShell 的 `adh doctor` 仍为 `ready=true`；
- 原有 same-user/session allow 与 cross-user/session deny 安全测试继续通过，pipe DACL 无宽化。

验证证据（2026-07-22 17:23:27 +08:00）：固定路径 debug CLI 在默认 Codex shell sandbox 内返回 `sandbox_ipc_denied` 和 `use_registered_mcp_or_run_cli_outside_sandbox`，包含 pipe 与 restricted desktop/client identity；同一二进制在 sandbox 外返回 `ready=true`、daemon PID `1880`、`acl_user_only=true`、pipe reachable。当前 Codex task 通过 host-managed ADH MCP 无 shell 提权完成 `start_session/run_python/close_session`。Rust `adh-daemon` 30 项、`adh-protocol` 8 项、`adh-windows-bindings` 28 项通过，Python generation/packaging contract 16 项通过；错误码生成检查与 `git diff --check` 无漂移/错误。初始尝试新增 CLI bin unit-test target 时，endpoint policy 拒绝首次出现的哈希测试 EXE（`os error 786`）；测试随后移入已有 `adh-daemon` library target，避免为本修复永久增加额外 CLI test executable 路径，最终所有目标测试通过。

## 11.10 Stage 12：Bounded output、compact recovery 与 Windows app discovery

状态：`gate_passed`（2026-07-22 21:50:37 +08:00）。

目标：关闭 Codex 集成测试问题 P1-2、P1-4 与 P1-5，使 code-first CLI/MCP 输出具有协议级硬预算，让失败一次即可返回可执行的 compact recovery，并让 Agent 只通过 `Computer` API 发现和启动 Windows 应用，不再调用 `Get-StartApps` 或猜测安装路径。

合同：

- `CellResult.emitted` 使用 32 KiB UTF-8 compact JSON 硬预算。worker 在安全序列化后按 canonical JSON 对完全相同的 emit item 去重，保留首次出现顺序；超过预算时只返回能完整装入的 item，不产生无效 JSON 或截断半个对象，并通过 daemon 私有 Artifact writer 保存完整 emitted JSON，MCP 仅返回有界预览、大小和 ArtifactRef。
- `CellResult` 增加 `emitted_truncated`、`emitted_bytes`、`emitted_original_bytes`、`emitted_dropped_count`、`emitted_duplicate_count` 与 `emitted_limit_bytes`。预算丢弃不会把成功 cell 改成失败；调用者通过这些协议字段明确知道结果不完整。stdout/stderr 的既有独立预算保持不变。
- `window_ambiguous` / `app_ambiguous` 的 `details.candidates` 最多 8 项，只含 canonical id、name/app、title、pid 等决策字段；同时返回 `candidate_count`、`candidates_truncated=true|false` 与 `retry_same_query=false`。字符串有独立 compact 上限，禁止错误结果携带完整窗口/应用状态。
- `app_not_found`、`launch_failed` 和 `window_not_found` 返回 query/resolution stage、已尝试 launch kind、可执行 recovery 与 `retry_same_query=false`；相同失败不得建议盲重跑完整 workflow。
- Windows `list_apps()` ready。driver inventory 原生合并当前运行应用、用户/系统 Start Menu shortcuts、App Paths 注册和当前用户 packaged app entries，按 canonical id 去重并返回 running first、随后 name/id 稳定排序。
- Windows canonical app id 固定为 `exe:<absolute-path>` 或 `aumid:<AppUserModelId>`。`launch_app(AppRef)` 直接消费该 id；字符串 query 按 canonical id、绝对路径/AUMID、executable filename/stem、显示名的确定性优先级解析，同一优先级多候选返回 `app_ambiguous`，零候选返回 `app_not_found`。args 始终作为原始 token 传递，不经 shell。
- resolver 可以使用 `SearchPathW` 补充 PATH executable，但不得启动 PowerShell、cmd、`Get-StartApps` 或通过 shell 猜测路径。

Stage 12 exit gate：

- emitted 预算边界、UTF-8、多 item、重复 item、单个超大 item、错误 cell 和 MCP/CLI DTO parity 合同测试通过；最终 `CellResult` frame 始终小于 worker 16 MiB transport limit。
- window/app ambiguity 与 not-found 错误的 candidate count、8 项上限、字符串上限、recovery 和 `retry_same_query=false` 测试通过。
- capability registry、Python SDK、Rust protocol/daemon/driver、doctor inventory 与 packaged conformance 均将 `list_apps` 标为 ready，无生成漂移。
- 真实 Windows 验收至少覆盖：`list_apps()` 找到一个 PATH 外 Start Menu executable 和一个 packaged AUMID；按 display name/canonical id 启动或复用窗口；模糊查询返回 compact `app_ambiguous`；不存在应用返回 `app_not_found` 且不启动 shell。
- Rust workspace、Python contract、skill validation、完整 refresh 与 installed MCP/CLI probe 通过后，P1-2、P1-4、P1-5 才能关闭。

Exit gate 记录（2026-07-22 21:50:37 +08:00）：Rust workspace test 通过（daemon 30、protocol contract 8、bindings 29、driver 4），workspace clippy `-D warnings` 通过；Python 全量 78 passed、9 skipped，generation check 无 drift，完整 refresh 5/5 通过。installed CLI 发现 115 个应用与 43 个 AUMID，正确返回 `QQ音乐` 的 `exe:C:\Program Files (x86)\Tencent\QQMusic\QQMusic.exe`，按显示名启动后按 canonical id 复用；`Microsoft` 模糊查询返回 8/21 个 compact candidates 且 `retry_same_query=false`，不存在查询返回 `app_not_found`；210,142-byte emit 实测压到 76 bytes 并正确报告 duplicate/drop/truncation。refresh 的 Codex MCP status/inventory probe 通过。P1-2、P1-4、P1-5 关闭。

## 11.11 Stage 13：Agent-Authored RPA Alpha

状态：`not_started`。

规范性设计：[`agent-computer-use-rpa-authoring-design.md`](agent-computer-use-rpa-authoring-design.md)。

目标：让 agent 像 coding agent 一样从空白 workspace 编写 Robot/Python RPA，使用固定工具链 validate/run，读取 canonical failure evidence，修改源码并回归；ADH 不从 session log 自动生成业务 source。

### Backlog

| ID | 内容 | 代码/文档位置 | 完成标准 |
|---|---|---|---|
| W13.1 | 实现直接复用 `adh.sdk.Computer` 的 `ADHLibrary` | `adh/robot/`、`docs/reference/robot-library-api.md` | keyword signature/error mapping/session lifecycle 与 reference 一致；不经过 cell worker |
| W13.2 | 实现固定 Robot runner、listener 与 MCP 入口 | embedded runtime、`adh/robot/`、`validate_rpa`、`run_rpa` | CLI/MCP 复用 release-locked validate/run；写 `robot.run.*`、`robot.keyword.*` 并关联 child action events |
| W13.3 | 实现 neutral workspace scaffold | `adh rpa init`、MCP `init_rpa`、`adh/rpa/` | CLI/MCP 复用同一实现；只创建空 task/schema/README/testdata 占位；不读取 session，不生成业务动作 |
| W13.4 | 实现 deterministic validator | `adh rpa validate`、`adh/rpa/validation/` | syntax/schema/import/signature/secret/path/permission 检查；拒绝 ephemeral refs 和未标注绝对坐标；绝不重写 source |
| W13.5 | 实现持久 semantic selector 与 runtime resolver | protocol DTO、SDK、Robot keywords、selector resolver | agent-authored selector 在 fresh observation 上解析；零/多候选稳定失败并返回 compact candidates |
| W13.6 | 实现 agent-facing RPA failure evidence | Robot listener、event/artifact report | 返回 source location、keyword/action chain、partial effects、failure observe/tree/screenshot、action path、verification 和 cleanup |
| W13.7 | 实现 CLI/MCP 共用的 RPA init/validate/run | neutral scaffold、fixed runner、`adh rpa init/validate/run`、MCP `init_rpa/validate_rpa/run_rpa` | scaffold、vars/output contract、runtime identity、结构化结果和 screenshot transport；不暴露仅做 ZIP 的 package 命令 |
| W13.8 | 更新 agent authoring workflow | `skills/adh/`、examples、docs | skill 明确要求 agent 创建/编辑源码、validate、run、读取证据、修改和回归；不调用 draft/refine generator |
| W13.9 | 建立真实桌面 RPA conformance | `tests/rpa/`、Notepad/Calculator/File Explorer fixtures | agent-authored task 在 clean VM 至少经历一次故意失败、源码修复与成功 rerun；无 ephemeral refs |
| W13.10 | 实现 visible Edge web semantic backend 的 smoke 子集 | Windows UIA/accessibility tree、stable ancestor selector、desktop dispatch | webpage navigation/observation 与 role/name/document ancestor selector；set value/click；DOM/CDP backend 延后到 Input Forms challenge |
| W13.11 | 建立最小真实网页 smoke | `tests/rpa/web/`、百度搜索 task fixture | agent-authored task 打开或复用可见浏览器，导航到 `https://www.baidu.com/`，输入参数化关键词、提交并验证结果页；无坐标、Tab 次数、nth item 或 transient id |

### 关键合同

- Agent 是 RPA source 的唯一业务作者；ADH 工具链不推断变量、循环、分支、selector 或恢复策略，也不静默改写源码。
- canonical events 是 agent debug/audit evidence，不是自动 source generation input。
- Robot 负责编排；agent Python helper 可做文件解析和纯计算；所有 desktop/web UI side effects 必须通过 ADH library/capability。
- `adh rpa init/validate/run` 是唯一产品 CLI；不实现 `package`、`draft --session`、`refine` 或自动 `explain`。
- RPA task 不是事务。失败结果必须暴露 completed actions 和 partial effects，skill 要求 agent 观察当前真实状态后再修改/重跑。
- 最小百度 smoke 使用 visible Edge 的 Windows accessibility tree 和语义 ancestor selector；禁止坐标或 Tab 顺序。DOM/CDP backend 是 Input Forms challenge 的后续能力，不阻塞本 smoke。

### 2026-07-29 实现进度

- W13.4 的 syntax/import/signature dry-run、Draft 2020-12 variables schema 和显式 output root 已实现；secret/redaction 与 permission/consequential-action declaration 本轮不扩展，仍是后续 gate。
- W13.6 的 RPA keyword/action 父子事件、completed action/partial effects、失败 tree/screenshot evidence、verification event 和 RPA-owned window cleanup 已实现。2026-08-04 起主流程和 RPA 返回同形 `diagnostics`，RPA event 使用 canonical envelope，并把同一 session 中 daemon action terminal event 的 `event_id`、dispatch、resolved target、outcome 和错误详情投影到 per-run `action.end/error`。`adh-rpa-events.jsonl` 是按 `execution_id` 隔离的 portable canonical stream；`adh-rpa-run.json` 只保留派生摘要，`adh-rpa-evidence.json` 与 `failure.json` 已删除。
- W13.7 的 CLI/MCP variables、output scope、结构化 evidence 和 screenshot transport 已实现。

### Exit gate

- fixed Robot runner、`ADHLibrary`、validator、selector resolver、event listener 和 MCP validate/run contract tests 全部通过。
- validator 对故意注入的 `element_index`、`snapshot_id`、secret、未标注坐标和越界 output path 明确拒绝。
- agent 从 neutral scaffold 编写真实 app task，运行失败后只凭 canonical evidence 定位问题，修改 source 并成功 rerun。
- Robot keyword 与所有 Computer child action events 形成可解析 parent-child chain；failure artifact 完整且 source/value redaction 通过。
- clean VM real-app case 可重复通过，cleanup 不影响用户目录或其他窗口。
- visible Edge accessibility backend 通过 role/name/document ancestor selector conformance；百度搜索 smoke 完成导航、参数化关键词输入、提交、结果页验证和最终截图导出。
- RPA Challenge Input Forms 作为后续挑战目标，不阻塞 Stage 13；规范见 [`agent-computer-use-rpa-challenge-input-forms-design.md`](agent-computer-use-rpa-challenge-input-forms-design.md)。

### 2026-07-31 Observation 绑定瞬态坐标点击进度

- 已扩展现有 `click(at=...)`，以可选 `Observation` 和最长年龄绑定一次坐标动作；未新增公共 `click_live(role/name)`。
- daemon 已实现 snapshot pin、session/window ownership、截图存在和年龄检查；Windows driver 已实现截图边界、窗口 bounds/DPI、display id/topology 与 foreground 的执行前检查。
- 已增加稳定错误码 `stale_observation`、Robot `Click Observed Point` 关键字、agent skill 的首次 stale fallback 规则，以及 SDK/Robot/Rust unit/contract 覆盖。
- 可复用 RPA 的坐标必须在每次运行中从当次观察几何或纯计算 helper 生成；探索阶段坐标禁止持久化，动作后仍需独立验证。

## 12. Canonical Smoke 映射

[`tests/smoke/cases.yaml`](../../tests/smoke/cases.yaml) 是唯一 case inventory；本表只映射首次具备执行条件的 stage，不重新定义 case 内容。

| Case | Windows | 首次完整执行 stage | 阻塞 gate |
|---|---:|---:|---|
| S0-01 Runtime and DoctorReport identity | yes | 6 | M2、M3 |
| S0-02 Windows daemon and driver readiness | yes | 2 | Stage 2、M2、M3 |
| S0-03 macOS signed app and TCC readiness | no | N/A | 不进入 Windows gate |
| S1-01 Observe requested artifacts | yes | 6；能力在 Stage 3 完成 | M2、M3 |
| S1-02 ElementRef click and type loop | yes | 6；能力在 Stage 4 完成 | M2、M3 |
| S1-03 Windows Notepad closed loop | yes | 6；能力在 Stage 4 完成 | M2、M3 |
| S1-04 Windows Calculator bounded loop | yes | 6；能力在 Stage 4 完成 | M2、M3 |
| S1-06 Trusted Python runtime capabilities | yes | 6；worker 在 Stage 5 完成 | M2、M3 |
| S1-07 CLI and MCP CellResult parity | yes | 6 | M2、M3 |

case 增删或平台范围变化只修改 registry、case resources 和 smoke 设计生成视图；本文通过 CI 检查引用，不复制断言。

## 13. 每个 Pull Request 的完成定义

进入本计划的 Windows PR 必须：

1. 标注对应 backlog ID，例如 `W3.2`。
2. 不跨越未完成的 stage gate 引入 public ready capability。
3. 同时提交实现、unit/contract/integration test、诊断字段和必要文档。
4. 不修改与任务无关的现有用户 worktree 变更。
5. 通过适用的本地 gate：

```powershell
cargo fmt --manifest-path native/windows/Cargo.toml --check
cargo clippy --manifest-path native/windows/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path native/windows/Cargo.toml --workspace
python -m pytest
scripts/windows/smoke.cmd validate
scripts/windows/smoke.cmd docs --check
```

6. protocol/API 变更附 Rust/Python golden fixture 和 API inventory diff。
7. action 行为变更附 canonical child event assertion；不得只断言 CLI 文本。
8. runtime/package 变更附 manifest、lock、checksum 和 clean-environment evidence。

### 2026-07-31 组合键与截图提取文字流程更新

- SDK 与 Windows 输入层区分单个组合键（`key="CTRL+V"`）和顺序输入
  （`keys=["CTRL", "V"]`），并拒绝带空 token 的组合键。
- 组合键里的加号和减号使用稳定命名 token：`PLUS`、`MINUS`、
  `NUMPAD_ADD` 和 `NUMPAD_SUBTRACT`。
- 正式 ADH skill 现在要求在全局快捷键或桌面拖拽后重新发现窗口；overlay
  暴露稳定窗口后，后续操作切换到语义 UIA 控件。
- `skills/adh/subskills/screenshot-text-extraction/SKILL.md` 记录完整的 Windows
  `Win+Shift+T` 多显示器坐标投影、OCR overlay 发现、语义“复制所有文本”、
  剪贴板验证和有界恢复流程。

### 2026-08-03 图片文字提取路由与应用前台门槛更新

- 主 ADH skill 将“从可见图片或屏幕像素中提取文字”设为前置路由：必须在应用
  发现、应用启动、依赖选择或 `init_rpa` 之前读取截图文字提取 sub-skill，不能
  等图片已经打开后再决定。
- 截图文字提取 sub-skill 同时覆盖交互探索和可复用 Robot RPA。RPA 先完成单张
  图片的端到端 vertical slice，再扩展批处理、表单填写和恢复逻辑；默认不得安装
  OCR 包或绕过 Windows Text Extractor。
- 所有 GUI 应用的启动、复用或窗口选择结果都只作为候选证据。执行者必须按
  app/title/pid/新窗口证据确认目标，显式 `Focus Window`，并用 screenshot + tree
  验证目标内容；遮挡目标的授权弹窗或 overlay 清理后必须重新发现、聚焦和观察。
- 合同测试固定上述路由、前台验证、禁止按 `launched.windows[0]` 位置盲选，以及
  Robot/Computer SDK 关键字映射，避免安装后的 skill 再退化为旧行为。

### 2026-08-03 Robot 基础动作与执行环境一致性更新

- 删除 `ADHLibrary.Open Web Page`。Robot Library 不再选择默认应用、解析应用名或
  替 agent 组装网页启动参数；agent 使用 `List Apps`、`List Windows`、`Open App`、
  `Focus Window` 和 `Observe Window` 组合网页启动与目标验证。
- 可复用工作流在探索前记录通用执行环境契约，包括 canonical 应用身份、
  account/profile/session、目标资源、相关配置和 display/window context。探索、调试和
  最终运行必须保持该契约一致。
- 任一环境字段发生变化时，旧 selector、geometry、timing、state evidence 和 probe
  success 全部失效；agent 必须在新环境重新跑通最小端到端 vertical slice，不能把
  相似应用中的探索结果直接带入正式 RPA。

## 14. 进度记录规则

本文定义计划，不手工维护百分比。进度以 backlog ID 和 stage exit gate 为单位：

```text
not_started → in_progress → implemented → gate_passed
```

只有 exit gate 全部通过，stage 才能标记 `gate_passed`。实现存在但依赖 stub、host Python、手工启动、缺少 fixture 或跳过 canonical smoke 时，只能标记 `implemented`，不能进入下一 milestone。
