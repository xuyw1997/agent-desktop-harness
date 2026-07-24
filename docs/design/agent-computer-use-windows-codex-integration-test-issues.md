# ADH Windows Codex 集成测试问题记录

状态：Stage 8 CLI/session、Stage 10 MCP/screenshot/artifact 与 Stage 11 Codex sandbox/IPC 修复项已关闭；应用发现等独立问题仍 Open
发现日期：2026-07-20
最后核对时间：2026-07-22 17:23:27 +08:00
触发测试：`codex://threads/019f7f64-87d8-75d3-b665-e60e8f83b045`
范围：Windows CLI、Python execution session、persistent worker、Codex CLI 接入效率

完成记录（最后核对：2026-07-22 21:50:37 +08:00）：P0-1～P0-7、P1-1～P1-5 与 P2-1 已关闭，仅 P1-6 仍为部分修复。Stage 8 通过真实跨进程、故障、性能、dev install 和 release packaging gate；Stage 10 完成 Codex MCP 注册/四工具探针、MCP PNG image content 与 CLI artifact get/export；Stage 11 保持 user-only pipe ACL，以 host-managed ADH MCP 跨越 Codex shell sandbox；Stage 12 完成 64 KiB emitted budget/去重/截断元数据、compact structured recovery，以及 native Windows `list_apps`/launch resolver，并通过 installed CLI/refresh 与全量回归。

## 1. 文档目的

本文件记录一次 Codex 通过 ADH CLI 操作 QQ 音乐的真实测试中暴露的问题，作为后续修复、测试和验收的统一问题清单。

本文不是新的总体架构设计。目标架构仍以以下文档为准：

- `agent-computer-use-windows-python-execution-design.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-implementation-plan.md`

如果本文件中的修复建议与上述设计冲突，应先更新设计文档和 implementation plan，再修改实现。

## 2. 测试现象与测量结果

测试任务总耗时约 `305.8s`，共发生 26 次工具调用。

关键统计：

| 指标 | 结果 |
| --- | ---: |
| ADH 相关 shell wall time | 约 `103.6s` |
| ADH cell 内部 `duration_ms` 合计 | 约 `19.3s` |
| cell 计时之外的 ADH/CLI 集成耗时 | 约 `84.3s` |
| 工具调用之间的模型分析、调度和结果处理时间 | 约 `184.8s` |
| `adh python` 独立进程调用次数 | 12 |
| 不同 `session_id` 数量 | 12 |
| ADH 输出字符数 | 约 97,335 |
| 全部工具输出字符数 | 约 113,000 |
| 失败的 ADH 调用 | 3 |

典型调用的 wall time 与 cell 内部计时差异：

| 操作 | shell wall time | ADH cell 内部时间 |
| --- | ---: | ---: |
| `list_windows` | 约 `5.0s` | 约 `16ms` |
| 使用完整路径启动 QQ 音乐 | 约 `5.1s` | 约 `280ms` |
| 完整 observe | 约 `6.4s` | 约 `1469ms` |
| 点击歌手 | 约 `9.7s` | 约 `3516ms` |

注意：`duration_ms` 只覆盖 worker 内执行 cell 的时间，不覆盖 Codex 调度、PowerShell/sandbox 准备、`adh.exe` 启动、embedded Python 启动和导入、session attach/create/close、JSON 输出捕获以及模型读取结果。因此，`19.3s` 不能解释为完整 ADH CLI 成本，`84.3s` 也不能全部解释为 ADH desktop action 本身。

### 2.1 与内置 Computer Use 的对照

| 指标 | ADH 测试会话 | 内置 Computer Use 对照会话 |
| --- | ---: | ---: |
| 总耗时 | `305.8s` | `100.9s` |
| 工具调用 | 26 次 | 8 次 MCP |
| 工具内部执行耗时 | 约 `19.3s` | 约 `19.2s` |
| 执行会话 | 12 次 `adh python`，12 个 session | persistent `node_repl` |
| 工具输出 | 全部约 113,000 字符，其中 ADH 约 97,335 字符 | 主要为筛选后的候选内容和直接图片 |

两次任务不是严格 benchmark：ADH 使用 GPT-5.6 Sol/high，Computer Use 使用 GPT-5.5/high，而且对照会话开始时 QQ 音乐已经打开。但内置任务更复杂且总耗时仍约为 ADH 测试的三分之一，足以说明主要差距发生在 session、进程、权限、图片和输出集成层，而不是单次 desktop action 的内部执行时间。

本次对照只能说明两边工具内部计时接近，不能证明所有未计入 `duration_ms` 的 ADH 成本都属于无用开销。

### 2.2 证据位置

- Codex task：`codex://threads/019f7f64-87d8-75d3-b665-e60e8f83b045`
- rollout：`C:\Users\85736\.codex\sessions\2026\07\20\rollout-2026-07-20T19-58-43-019f7f64-87d8-75d3-b665-e60e8f83b045.jsonl`
- 启动和权限轨迹：rollout 约第 26 条记录开始
- 首个 repeated one-shot CLI：rollout 约第 54 条记录
- 大型完整 Observation：rollout 约第 82 条记录
- 首次 screenshot/view failure：rollout 约第 95 条记录

## 3. 主要问题

### P0-1：实现没有满足 daemon-owned persistent worker 设计

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** Stage 8 已将 session registry、worker lifecycle、execution lease、generation 和 canonical cell execution 收归 daemon；CLI/MCP adapter 只作为薄客户端。以下内容保留为修复前问题基线。

设计文档要求：

- `session_id` 同时标识桌面状态、事件、artifact、唯一 worker 和 Python globals；
- `adhd.exe` 是 session registry、session → worker mapping、execution lease 和 worker generation 的唯一 owner；
- `adh-python-worker.exe` 在 persistent session 内跨 cell 保留 Python globals；
- CLI 和 MCP 只是对等 adapter，不在自身进程内维护另一套 worker/session state。

当前实现却在 `adh/python_runtime/worker_manager.py` 中直接创建进程内 `TrustedWorker`，并用 adapter 进程内的 `_sessions` 字典保存 worker。daemon 的 `PythonSessionRegistry` 主要保存 session 元数据、lease、generation 和可选 PID，`PythonWorkerSupervisor` 也尚未与真实 cell 执行、control channel 和 capability channel 完整连接。

结果：persistent worker 的实际生命周期仍依赖当前 CLI/MCP Python adapter 进程，而不是 daemon。

### P0-2：每次非交互 CLI 调用默认创建并关闭临时 session

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** 非交互 CLI 默认复用 daemon-owned current session；只有显式 `--ephemeral` 才创建并在调用结束后关闭隔离 session。以下内容保留为修复前问题基线。

当前 `adh python --code` / `--file` 在没有 `--session` 时执行：

```text
start_session
run_python
close_session
process exit
```

本次测试执行了 12 次独立 CLI 调用，因此产生 12 个不同的 `session_id`。这不是随机 session Bug，而是当前一次性 CLI 语义的直接结果。

这种默认行为适合单次脚本，不适合 Agent 的 observe/action/observe 多步工作流。

### P0-3：显式复用 `session_id` 仍不能跨 CLI 进程复用 Python globals

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** 不同 `adh.exe` 进程 attach 同一 session 时会复用同一 daemon-supervised worker、generation 和 Python globals。以下内容保留为修复前问题基线。

当前虽然支持：

```powershell
adh python --session <session_id> --code "..."
```

但每个 CLI 进程都会创建新的 `PythonExecutionService` 和新的进程内 `WorkerManager`。`attach_session()` 只 attach daemon session identity，然后在当前进程重新创建 `TrustedWorker`。

因此，不同 CLI 进程之间不能可靠保留：

- 普通 Python 变量；
- 已取得的 `WindowRef`；
- 已取得的 `Observation`；
- import 后的模块状态；
- Agent 为后续 cell 保存的辅助对象。

只保存并重复传递 `session_id` 不能解决该问题。

### P0-4：现有测试没有覆盖跨进程 session 复用

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** 已新增真实多进程 CLI conformance，覆盖 globals、worker PID/generation、reset、close、busy、timeout、crash、daemon restart、ephemeral 和性能回归。以下内容保留为修复前测试缺口。

`tests/contract/windows_protocol/test_stage6_execution.py` 中的 globals persistence 测试在同一个 `PythonExecutionService` 对象内连续调用两次 `run_python()`，因此只能证明同一个 adapter 进程内的 `TrustedWorker` 能保存 globals。

当前缺少以下关键测试：

- 启动两个或更多独立 `adh.exe` 进程；
- 使用同一个 `session_id`；
- 验证 Python globals、worker PID 和 generation 保持一致。

这导致 Stage 6 的 persistent session gate 在实现偏离设计时仍然能够通过。

### P0-5：测试会话没有加载 ADH MCP 工具

**状态：已关闭（2026-07-21 20:54:30 +08:00）。** `refresh.cmd` 现在把 installed `adh.exe mcp` 注册到 Codex user config；`adh mcp status --client codex --scope user` 会同时验证配置和真实 `initialize/tools/list`，并已确认 inventory 严格为 `start_session`、`run_python`、`reset_python`、`close_session`。native MCP 入口可在 daemon 未启动时自动拉起服务。已运行中的 Codex host 不热加载 MCP 配置，安装后仍需重启 Codex 或新建任务刷新工具清单。

测试会话中没有出现 `start_session`、`run_python`、`reset_python`、`close_session` 四个 ADH MCP 工具。模型因此只能通过 shell 执行 `adh python --code`，持久 MCP connection 和 default session 完全没有发挥作用。

复制 skill 到 `.agents/skills` 只会告诉 Agent 如何使用 ADH，不会自动把 ADH MCP Server 注册到 Codex。当前开发安装、skill 安装和 MCP 注册是三个不同动作，容易让使用者误以为复制 skill 后 MCP 已经可用。

即使当前产品重心转向 CLI，这仍是本次测试暴露出的独立安装/接入问题，必须记录，不能用未来 CLI 优化掩盖。

需要明确：

- 开发安装脚本是否应同时注册 `scripts/dev/windows/mcp.cmd`；
- Codex 启动后如何验证四个 ADH MCP 工具确实出现在工具清单；
- skill 安装成功但 MCP 未注册时，doctor/status 是否能给出明确提示；
- CLI-first 与 MCP-enabled 两种安装模式各自的完成标准。

### P0-6：Codex sandbox 与 daemon/named pipe 权限边界不一致

**状态：已关闭（2026-07-22 17:23:27 +08:00）。** 根因已实测为 Codex shell restricted token/resource policy：sandbox client 与普通 PowerShell client 使用相同用户 SID、Terminal Session ID 和 medium integrity，但 sandbox desktop/token 不能打开 user-only ADH named pipe；同一任务的 host-managed ADH MCP 可以连接同一 daemon。因此修复没有放宽 DACL：Codex 桌面工作流优先使用已注册的四个 MCP 工具，CLI 将 `ERROR_ACCESS_DENIED`/`PermissionDenied` 映射为 `sandbox_ipc_denied`，recovery/`next_action` 为 `use_registered_mcp_or_run_cli_outside_sandbox`，并返回 pipe、OS error、client SID/session/desktop/integrity。`adh start` 遇到该错误立即返回，不再误启动第二个 daemon。以下内容保留为修复前现象与验收基线。

验证证据：最终固定路径 CLI 在默认 Codex shell sandbox 内返回 `sandbox_ipc_denied`，在 sandbox 外返回 `ready=true`、daemon PID `1880`、`acl_user_only=true`、pipe reachable；当前 Codex task 的 host-managed MCP 在无 shell 提权下完成 `start_session → run_python → close_session`。Rust `adh-daemon` 30 项、`adh-protocol` 8 项、`adh-windows-bindings` 28 项通过；Python generation/packaging contract 16 项通过。测试继续证明 pipe DACL 只允许当前用户，caller 必须同时匹配 SID 与 Terminal Session。

测试启动阶段出现以下序列：

- sandbox 内 `doctor` 返回 `daemon_unavailable`；
- sandbox 内启动 daemon 失败；
- 升级权限后 daemon 启动成功；
- 普通 sandbox 内的 `doctor` 仍不能访问该 daemon；
- 后续 ADH shell 操作都必须在升级权限边界中执行。

这部分在第一次有效 desktop observation 前消耗了约 90 秒。问题不仅是首次 daemon 启动，还包括启动进程、调用进程和 named pipe ACL/Windows session identity 没有处于一致权限边界。

需要区分并测试：

- daemon 是否以当前交互用户、正确 Terminal Session ID 启动；
- sandbox token 与 pipe ACL 是否匹配；
- elevated shell 启动的 daemon 是否应允许非 elevated 同用户 client 连接；
- CLI/MCP host 是否需要处在与 daemon 相同的权限边界；
- 一次 readiness 检查成功后，后续调用是否仍会重复触发权限升级。

### P0-7：截图实际上没有传给模型

**状态：已关闭（2026-07-21 20:54:30 +08:00）。** MCP `run_python` 现在把最新非 redacted screenshot artifact 转成单个标准 PNG image block；base64 不进入 JSON text content，image metadata、`CellResult.artifacts` 和 emitted observation 共享同一 artifact/snapshot identity。缺失、损坏、不支持或超限图片保留 cell 结果并返回 textual tree fallback。Windows STDIO 已强制 UTF-8，避免 UIA 私用区字符在中文系统的 GBK stdout 上导致 MCP 崩溃。真实 installed MCP/Notepad 验收已收到并解码 PNG。

本次 ADH observation 返回的是本地 BMP artifact/path。模型两次调用 `view_image`，两次都因为 Windows sandbox 包装或路径读取失败而没有获得图片；把 BMP 复制到当前 task 目录后仍然失败。因此，这次任务中模型实际主要依赖 accessibility tree 和文本输出进行判断，没有看到 ADH 截图像素。

这会造成两个直接影响：

- 不能把本次体验解释为“模型同时使用了 screenshot + tree”；
- 对缺少可靠 UIA 语义、图标型控件、画布或复杂视觉布局的应用，Agent 无法使用视觉信息补足 tree。

修复前的 MCP server 只返回动作计数文字与 `structuredContent`：

```python
"content": [{"type": "text", "text": summary}]
```

它没有把 observation 中的 screenshot artifact 转换成 MCP `ImageContent`。所以即使把 MCP Server 正确注册到 Codex，现状下截图仍不会像内置 Computer Use 一样直接进入模型。

这不是普通 artifact path 可读性问题，而是完整的图片传递合同缺失，涉及：

- ADH observation 如何标记主 screenshot artifact；
- CLI 宿主如何把本地图片稳定交给模型；
- MCP `run_python` 如何同时返回 text、structured content 和 image content；
- BMP 是否转换为更适合模型和传输的 PNG；
- 图片大小、压缩、生命周期和失败 fallback；
- 同一截图不应既作为大型 base64 塞进 structured JSON，又重复作为 image content 返回。

### P1-1：每个 CLI cell 都承担完整冷启动成本

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** Stage 8 已实现 native CLI fast path，cell 请求由 `adh.exe` 直接发往 daemon，不再为每次调用启动 embedded Python adapter；12-cell 外层开销实测约 2.47 秒。以下内容保留为修复前性能基线。

当前一次 `adh python --code` 的主要启动链为：

```text
Codex shell tool
→ PowerShell
→ native adh.exe
→ sibling embedded python.exe
→ import adh.cli / execution modules
→ construct PythonExecutionService / WorkerManager
→ connect daemon named pipe
→ create or attach session
→ execute cell
→ serialize and print JSON
→ process exit
```

本次测试表现出每次约 `4–5.5s` 的固定外围成本。操作本身越简单，固定成本占比越高。

即使只修复 session ID 复用，如果仍为每个 cell 启动 embedded Python adapter，CLI wall time 仍可能明显慢于常驻 Computer Use/MCP 工具。

公司终端安全软件可能对新进程和 executable/module load 做无弹窗扫描，从而进一步放大冷启动，但本次数据不足以把固定成本全部归因于安全软件。

### P1-2：CLI 输出过大，增加模型读取和下一步规划时间

**状态：已关闭（2026-07-22 21:50:37 +08:00）。** Cell 协议保持 emit-only 与 tree-first/default-no-elements projection，并为整个 compact JSON `emitted` 数组增加 64 KiB UTF-8 硬预算。完全相同的 JSON item 按 canonical fingerprint 去重并保留首次顺序；超预算 item 整体丢弃，后续较小 item 仍可返回。`CellResult` 显式报告 bytes/original bytes、limit、duplicate/drop count 和 truncation。installed CLI 实测把 210,142 bytes 原始 emit 压到 76 bytes：去重 1 项、丢弃 1 个超大项、保留尾部小对象。

本次测试中 ADH 输出约 97,335 个字符。完整 observation、accessibility tree、screenshot/artifact 信息和格式化 JSON 被多次返回给模型。

影响包括：

- shell 捕获和 JSON 序列化时间增加；
- Codex 读取结果的 token 和推理成本增加；
- observe/action 循环之间的非工具耗时增加；
- 更容易因上下文噪声选错目标或重复 observe。

需要明确 compact/default 输出与显式 full/debug 输出的边界，并优先通过 `emit()` 返回后续决策真正需要的字段。

### P1-3：CLI 使用指引鼓励了多次 one-shot 调用

**状态：已关闭（2026-07-21 19:47:47 +08:00）。** CLI README、开发文档和分发 skill 已明确：普通 `--code/--file` 跨进程复用 current session，并行任务使用显式 session，真正一次性隔离执行使用 `--ephemeral`，任务结束按需 reset/close。以下内容保留为修复前指引缺口。

面向 Agent 的 skill/开发指引允许非交互场景直接使用：

```powershell
adh python --code <code> --json
```

但没有充分说明：

- 该调用当前是一次性 session；
- 多步 Agent workflow 不应连续执行多个无 `--session` 的 one-shot cell；
- `--session` 在当前实现下也不等于跨进程保留 Python globals。

在实现修复前，指引应明确限制；在实现修复后，skill 应最后同步到新的 CLI session contract，不能反过来作为内部架构事实源。

### P1-4：失败与重试放大整体耗时

**状态：已关闭（2026-07-22 21:50:37 +08:00）。** app/window not-found 与 ambiguity 使用结构化 compact recovery：候选最多 8 项、字符串最多 160 字符，并报告 `candidate_count`、`candidates_truncated`、`resolution_stage` 与 `retry_same_query=false`。daemon child `ErrorInfo` 现在完整透传到 Python `ADHError` 和 `CellResult.error`，不再退化成 `worker_crashed`；预期 ADH 失败不再把重复 Python traceback 写入 stderr。installed CLI 用 `Microsoft` 实测返回 8/21 个候选、`recovery=launch_with_canonical_app_id`、空 stderr；不存在应用返回 `app_not_found`、`recovery=list_apps` 且不可盲重试。

测试中存在 3 次失败调用，包括 executable 解析失败和窗口选择歧义等情况。失败后需要重新 list/observe/定位，增加了额外 CLI 冷启动、截图读取和模型规划时间。

需要分别改进：

- `launch_app` 对 executable name、完整路径、AUMID 的错误和 recovery 信息；
- `get_window` / `observe` 对窗口歧义返回 compact candidates；
- Agent 指引要求失败或 UI 变化后重新 observe，但避免盲目重复完整 workflow；
- 对重复失败保留结构化诊断，不输出无关的大型状态。

### P1-5：Windows 应用发现和启动解析能力不足

**状态：已关闭（2026-07-22 21:50:37 +08:00）。** `computer.list_apps()` 已 ready，native inventory 合并当前窗口、用户/系统 Start Menu、App Paths registry 与当前用户 packaged app entries，不启动 PowerShell/cmd。canonical id 为 `exe:<normal-absolute-path>` 或 `aumid:<AUMID>`；`launch_app` 统一解析 canonical id、绝对路径、PATH executable、filename/stem、显示名和 AUMID，同优先级多候选明确失败。带参数 shortcut 不伪装成仅 executable 的 AppRef。installed CLI 实测发现 115 个应用、43 个 AUMID 和 PATH 外的 `QQ音乐`；按显示名首次启动获得窗口，再按 canonical id 调用复用同一窗口。

`computer.launch_app("QQMusic.exe")` 失败后，模型不得不：

- 调用 PowerShell `Get-StartApps`；
- 检查两个常见安装路径；
- 重复检查路径；
- 最终使用绝对 executable path 启动。

当前 Windows first-usable API 没有 `list_apps`，`launch_app` 对 executable name、PATH 之外的安装位置、Start Menu app、AUMID 和卸载注册信息的统一解析也不足。

需要在以下两个方向中正式选定合同：

- 增加 `computer.list_apps()`，返回 compact、可直接用于 `launch_app` 的 canonical app references；
- 或增强 `launch_app()` resolver，使常见显示名、可执行名、Start Menu entry、AUMID 和已安装应用注册信息能稳定解析。

无论采用哪种方式，都必须避免 Agent 退化为通过 shell 猜测安装路径。

### P1-6：Agent 执行策略存在可避免的绕路

本次测试还出现了以下非底层性能问题：

- `get_window(app="qqmusic.exe")` 匹配到多个窗口后才改用更精确条件；
- 第一次输入只点击文本框，随后调用不带 `element` 的 `type_text`，导致搜索没有生效；
- 两次继续尝试读取已经证明不可用的 screenshot path；
- 搜索结果已经足够回答任务，却又进入歌手主页、等待、重新 observe，最后再返回搜索页；
- UI 状态变化后输出了多次大型完整 observation，而不是 compact candidates。

需要更新 Agent 使用指引：

- 文本框元素可用时，`type_text` 必须显式携带该 element；
- 窗口歧义时直接使用上一轮返回的稳定 window identity；
- screenshot transport 失败一次后切换到结构化 fallback，并记录 transport error；
- 搜索/查询任务达到可靠答案后立即停止，不做无必要的二次页面核验；
- observe 默认只 emit 候选元素、必要文本和 artifact reference，禁止无目的 `emit(state)`。

### P2-1：本地 artifact 路径缺少稳定的宿主读取合同

**状态：已关闭（2026-07-21 20:54:30 +08:00）。** daemon 新增按 opaque artifact id 查询的 `artifact.get`，并能在重启后重新发现自身 data root 中的 artifact；CLI 新增 `adh artifact get <id>` 与 `adh artifact export <id> --output <path> [--force]`。export 由 daemon 验证 source，原子复制到宿主指定路径，默认拒绝覆盖，并返回导出路径、大小和 SHA-256；CLI 不再要求 Agent 猜测内部 data-root 路径。

除了 P0-7 的 MCP image content 缺失外，CLI 路径本身也缺少稳定的 artifact consumption contract。需要确认：

- artifact path 是否位于调用宿主可读取的位置；
- CLI 是否应返回稳定、规范化的 artifact reference，而不是要求 Agent 猜测或复制路径；
- Codex 接入层是否能直接消费 artifact reference；
- Windows sandbox 包装是否允许读取 ADH data root；
- 失败时是否应回退到 compact textual observation，而不是重复完整截图流程。

## 4. 根因总结

本次问题不是单一的“session ID 每次变化”，而是三层问题叠加：

1. **生命周期层错误**：persistent worker 实际由 adapter 进程持有，而不是由 daemon 持有。
2. **CLI 合同不适合 Agent**：非交互 CLI 默认一次性 session，多步工作流被拆成多个冷启动进程。
3. **权限与传输层错误**：sandbox/daemon pipe 权限不一致，screenshot 既不能通过 CLI artifact 稳定读取，也没有通过 MCP image content 返回。
4. **能力层缺口**：缺少可靠应用发现，导致 Agent 通过 PowerShell 和路径猜测绕行。
5. **Agent 策略问题**：输出过大、目标参数不完整和无必要页面核验继续放大模型侧耗时。

只修改 `ephemeral = session_id is None` 或取消 `close_session()` 会遗留 worker 所有权、globals 丢失、orphan session 和冷启动性能问题，不能作为完整修复。

## 5. 目标状态

### 5.1 Session 与 worker

- daemon 是 session、worker PID、generation、cell lease 和 capability 的唯一事实源；
- 一个 persistent session 对应一个 persistent worker；
- 不同 CLI 进程 attach 同一 session 后可以复用 Python globals；
- reset 保留 session ID、增加 generation、重建 worker并清空 globals；
- close 只关闭 idle session，并终止 worker及其后代；
- daemon restart 后旧 session ID 返回 `session_not_found`；
- 同一 session 并发 cell 立即返回 `session_busy`，不排队。

### 5.2 CLI 建议合同

建议将 CLI 优先设计为：

```powershell
# 默认使用 daemon 管理的 current CLI session，不存在则惰性创建
adh python --code "value = 40"
adh python --code "value += 2; value"

# 显式 session
adh python session start
adh python --session <id> --code "..."

# 一次性隔离执行
adh python --ephemeral --file workflow.py

# 生命周期
adh python session current
adh python session use <id>
adh python session list
adh python session reset [id]
adh python session close [id]
```

current session 应由 daemon 管理，并按 Windows user SID + Terminal Session ID 隔离。并行 Agent 任务应使用显式 session ID，避免共享 globals。

最终命令语义必须先写入设计文档和 parser contract，再修改实现。

### 5.3 性能

- persistent worker 避免每个 cell 重建 Python namespace；
- CLI 最终应具备 native fast path，由 `adh.exe` 直接发送 `CellRequest` 给 daemon；
- 用户 Python 代码仍只在固定 embedded runtime 的 `adh-python-worker.exe` 内执行；
- warm no-op CLI 调用的外围开销目标低于 1 秒，或至少比当前实测降低 5 倍；
- 12 步工作流只使用一个 session 和一个稳定 worker PID；
- compact 输出成为 Agent 常规调用默认值，full/debug 输出显式开启。

### 5.4 图片与 artifact

- CLI 返回的 screenshot artifact 可以被 Codex 宿主稳定读取；
- MCP `run_python` 在结果包含主截图时返回真正的 image content，而不只是本地路径；
- 图片与 structured observation 使用同一个 snapshot identity；
- 图片传递失败时返回结构化错误和 compact textual fallback；
- 默认不把完整图片 base64 重复塞入 structured JSON。

### 5.5 应用发现

- Agent 可以通过 ADH API 获得可启动应用候选或让 `launch_app` 可靠解析常见应用标识；
- QQ 音乐等 Start Menu/已安装应用无需 PowerShell `Get-StartApps` 或猜测安装目录；
- resolver 返回 canonical app identity、显示名、launch kind 和歧义候选。

## 6. 建议修复顺序

### Work package 1：修订合同

- 更新 Python execution、runtime 和 implementation plan；
- 固定默认 current session、显式 session、`--ephemeral`、reset/close 行为；
- 增加 worker internal request DTO 和 daemon `python.run` contract；
- 明确 CLI/MCP adapter 不拥有 worker lifecycle。

### Work package 2：完成 daemon-supervised worker

- 建立 control 与 capability 两套独立 channel；
- `session.create` 创建或准备唯一 worker；
- daemon 执行 cell lease、capability issuance/revocation、timeout 和 result mapping；
- reset/close/crash/daemon shutdown 正确终止 worker及其后代；
- canonical cell/action event 完全由 daemon 负责。

### Work package 3：将 Python Execution Service 变成薄客户端

- 删除 adapter 进程内 `ManagedSession.worker`；
- 删除 adapter 进程内 authoritative `_sessions` 和 execution lock；
- `run_python` 只调用 daemon `python.run`；
- 不在 adapter 内生成 authoritative `cell_id`、generation 或 canonical event。

### Work package 4：完善 CLI session UX

- 实现 current/use/list/reset/close；
- 默认复用 current session；
- 增加显式 `--ephemeral`；
- 明确 JSON、stdout/stderr 和 exit code contract；
- current session 在 daemon 重启后安全失效并自动重建。

### Work package 5：实现 native CLI fast path

- `adh.exe` 直接解析 `adh python --code/--file/session`；
- Rust CLI 使用现有 named-pipe client 和 `adh-protocol` 调用 daemon；
- 不为每个 cell 启动 embedded Python CLI adapter；
- 保持 code/file、Unicode argv、JSON、exit code 和 timeout 行为一致。

### Work package 6：补齐跨进程与性能测试

- 增加真实多进程 CLI conformance；
- 增加 worker PID/generation/globals persistence 验证；
- 增加 reset、close、busy、timeout、crash、daemon restart 和 orphan cleanup；
- 增加 compact output 和 artifact consumption 测试；
- 记录 cold/warm CLI benchmark，防止性能回退。

### Work package 7：修复 MCP 注册与图片返回

- [x] 开发安装/status 明确报告 MCP 是否注册；
- [x] 增加 Codex MCP 配置和四工具 inventory probe；
- [x] `run_python` 将主 screenshot artifact 返回为 image content；
- [x] 添加图片格式转换、大小限制、失败 fallback 和生命周期测试；
- [x] 保证 text、structured content 和 image content 使用同一 snapshot/result；
- [x] 增加 `adh artifact get/export`，让 CLI host 按 daemon artifact id 稳定消费文件。

Stage 10 已于 2026-07-21 20:54:30 +08:00 通过 exit gate；P0-5、P0-7 与 P2-1 关闭。

### Work package 8：补齐应用发现

- [x] 同时交付 `list_apps` 与增强 `launch_app` resolver 的正式 API；
- [x] 覆盖 Start Menu、App Paths、AUMID、executable name、absolute path、显示名和歧义；
- [x] 返回 compact candidates 和可操作 recovery；
- [x] 禁止内部通过 shell 拼接或执行不受控命令。

### Work package 9：优化输出和 Agent 策略

- [x] Observation 整体 emit 增加 tree-first/default projection，默认省略 elements 并返回筛选提示；
- [x] 删除 `last_value/result_mode`，统一为显式 `emit(...)` 输出；
- [x] skill 禁止无目的 `emit(state)`，要求字段投影、候选过滤和列表限量；
- [x] 为 emitted 增加协议级字节预算、截断标记和去重；
- 文本输入示例强制传递已定位 element；
- 增加“答案充分后停止”规则；
- screenshot transport failure 不得重复同一路径尝试。

### Work package 10：同步用户与 Agent 文档

- 实现和测试完成后更新 CLI README、开发脚本说明和分发 skill；
- skill 只描述已交付命令，不维护第二套架构合同；
- 明确多步 workflow 的 session 建立、复用和关闭要求。

## 7. 必须新增的回归测试

### 7.1 跨 CLI 进程 globals persistence

连续启动三个独立 CLI 进程：

```powershell
adh python --code "value = 40"
adh python --code "value += 2"
adh python --code "value"
```

验收：

- 三次返回相同 `session_id`；
- 三次返回相同 `worker_generation`；
- daemon 报告相同 worker PID；
- 最后结果为 `42`。

### 7.2 Reset

```powershell
adh python session reset
adh python --code "'value' in globals()"
```

验收：session ID 不变、generation 增加、worker PID 改变、结果为 `false`。

### 7.3 Close

验收：close 后 worker 及后代退出，显式旧 ID 返回 `session_not_found`，current 指针被清除。

### 7.4 Busy

同一 session 的第二个并发 cell 立即返回 `session_busy`，不得等待或排队；不同 session 可以并行。

### 7.5 Timeout 与 crash

验收：

- timeout/crash 不自动重放 cell；
- 已完成 desktop action 正确报告 `partial_effects=true`；
- capability 被撤销；
- worker 后代被清理；
- generation 增加；
- 后续 cell 在 reset/recovery 后正常执行。

### 7.6 Ephemeral

`--ephemeral` 应创建独立 session，命令结束后关闭 session 和 worker，不影响 current session globals。

### 7.7 性能

至少记录：

- daemon 未启动时的首次调用；
- daemon 已启动、worker 未启动时的 cold session；
- persistent worker 上的 warm no-op cell；
- warm observe/action cell；
- 12 次独立 CLI 进程调用的总 wall time；
- cell `duration_ms` 与 CLI wall time 的差值。

### 7.8 MCP 注册与图片传递

验收：

- 完成 MCP 安装后，Codex 工具清单包含且只包含约定的四个 ADH 工具；
- skill 已安装但 MCP 未注册时，status 给出明确提示；
- `run_python` 返回 observation 时，模型侧实际收到可解码图片；
- image、compact JSON result、artifact reference 指向同一 snapshot；
- 图片失败时有结构化错误且文本 fallback 可继续工作。

### 7.9 Sandbox 与 pipe 权限

覆盖普通 Codex sandbox、升级 shell、MCP host 和当前交互用户 session，验证 daemon readiness 和 named pipe 连接不会在调用之间改变权限边界，也不会要求每个 cell 重复升级。

### 7.10 应用发现

使用 QQ 音乐或等价 fixture 验证显示名、executable name、Start Menu entry/AUMID 和绝对路径；解析失败时返回 compact candidates，不允许测试通过 PowerShell 猜路径完成。

### 7.11 QQ 音乐 UIA scrollbar 与快照一致性

**状态：已修复并关闭。** 原逐节点 live `FindAll(TreeScope_Children)` 会跨多个时刻读取动态 UIA tree，QQ 音乐对比中遗漏一个 scrollbar 和一个 pane。修复改用 CUIAutomation8 Raw View subtree cache；最多三轮比较结构 fingerprint，成功时返回稳定快照，持续变化时返回最后一轮完整快照并显式标记不稳定。新增 opt-in `ADH_RUN_QQMUSIC_INTEGRATION=1` live regression，要求当前可滚动 QQ 音乐主窗口保留 scrollbar、报告一致性字段并可创建 ElementRef。安装后的 CLI 实测返回 290 个节点、`scrollbar` index 235、`capture_attempts=2`、`structure_stable=true`。

### 7.12 Windows 动作补全

**状态：已修复并关闭。** Stage 9 capability inventory 已从 9 个 ready method 扩展为 15 个；Stage 12 又将 `list_apps` 转为 ready，当前共 16 个。`focus_window`、`double_click`、`perform_secondary`、`set_value`、`drag`、`verify` 与 `observe(include_actions=True)` 已接入 daemon-owned CLI 路径：secondary actions 从同一次 cached Raw View snapshot 披露并校验；`set_value` 只走 ValuePattern；double-click/drag 走受审计 foreground SendInput；`verify` 只观察一次。Rust workspace、Python 全量测试、完整 refresh 和记事本真实 CLI 闭环均已通过。

### 7.13 Bounded output、compact recovery 与 Windows app discovery

**状态：已修复并关闭（2026-07-22 21:50:37 +08:00）。** Stage 12 同时关闭 P1-2、P1-4 和 P1-5。协议增加 emitted 64 KiB UTF-8 budget、精确去重与显式截断元数据；driver 错误候选采用 8 项/160 字符 compact 上限且禁止同查询盲重试；Python capability bridge 保留完整 `ErrorInfo` 并移除预期 ADH 错误的重复 traceback；Windows 原生 inventory/resolver 交付 `list_apps`、Start Menu、App Paths、packaged AUMID、`SearchPathW` 和 canonical IDs，全链路不执行 shell。

关闭证据：Rust workspace 测试通过（daemon 30、protocol contract 8、bindings 29、driver 4），workspace clippy 在 `-D warnings` 下通过；Python 全量 78 passed、9 skipped，capability generation 无 drift，完整 refresh 5/5 通过。installed CLI 实测 QQ 音乐 display-name/canonical-id 启动复用、43 个 AUMID、app ambiguity/not-found compact recovery，以及 210,142 → 76 bytes emitted budget。refresh 的 Codex MCP 配置与 inventory 探针同时通过。

## 8. 完成标准

以下条件全部满足后，本问题才可关闭：

- 设计文档、implementation plan 和实现对 worker owner 的描述一致；
- daemon 真正监督并复用 `adh-python-worker.exe`；
- 独立 CLI 进程可以复用同一 session 的 Python globals；
- 默认 CLI 多步工作流不再产生每 cell 一个 session；
- 一次性行为有显式 `--ephemeral`；
- native CLI fast path 或等效方案消除 embedded Python adapter 的重复冷启动；
- 跨进程 session、故障清理和性能回归测试通过；
- 12 步工作流只创建一个 persistent session 和 worker；
- warm CLI 外围耗时达到约定预算；
- 常规 Agent 输出显著小于本次测试，并且 artifact 可被宿主稳定读取；
- Codex MCP 安装状态可验证，四个工具正确加载；
- MCP observation 的 screenshot 以 image content 实际进入模型；
- 普通 CLI/Codex sandbox 可以稳定连接同权限边界内的 daemon；
- 应用发现不再依赖 `Get-StartApps` 和安装路径猜测；
- Agent 指引覆盖 element-bound `type_text`、compact emit 和答案充分后停止；
- CLI README、开发文档和分发 skill 已同步。

## 9. 非目标

本问题不要求：

- 把 trusted Python 宣称为安全 sandbox；
- 增加 `adh click`、`adh observe` 等单动作 CLI；
- 让 CLI 调用 MCP server，或让 MCP 调用 CLI；
- 跨用户或跨 Windows Terminal Session 复用 worker；
- 在失败后自动重放包含桌面副作用的 cell；
- 用 session ID 文件代替 daemon authoritative session registry。

## 10. 后续决策点

实施前仍需在设计文档中明确：

1. 无 `--session` 的默认行为是否正式从 ephemeral 改为 daemon current session；
2. current session 是否只允许一个，还是支持名称/alias；
3. 显式 session 是否继续永久保留到 close/daemon shutdown；
4. native CLI fast path 是本次修复的必选 gate，还是在 daemon persistence 后单独交付；
5. **已决定：** 默认 `emitted` 预算为 64 KiB compact UTF-8 JSON，使用协议元数据报告截断；不提供绕过硬上限的 full 开关；
6. artifact reference 与 Codex 宿主之间的稳定读取合同。
7. MCP image content 使用原始 BMP、转换 PNG，还是由 artifact service 提供规范格式；
8. **已决定：** 同时交付 ready `list_apps` 与共享同一 native inventory 的 `launch_app` resolver；
9. CLI-first 安装是否默认注册 MCP，还是由显式开关启用；
10. Codex sandbox、MCP host 和 daemon 的支持权限矩阵。
