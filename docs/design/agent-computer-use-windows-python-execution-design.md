# ADH Windows Python Code-First 执行设计

日期：2026-07-10

本文定义 Windows 端面向 agent 的 Python code-first 执行模型。它回答五个问题：

- agent 为什么不再直接调用一串孤立的 `click` / `scroll` / `type_text` MCP tools；
- Python cell、共享 Python SDK、Rust daemon/driver 之间如何分层；
- 一段代码中的循环、条件和多个动作如何执行、返回和记录；
- trusted Python 的责任边界、超时、故障清理、资源和部分执行如何表达；
- 同一套 Python 语义层如何服务 Robot Framework library 和 RPA 生成器。

本文只改变 agent-facing 编排面，不改变 Windows 原生后端语言：UIA、HWND、WGC、PostMessage、SendInput、UIPI 和 DPI 映射仍由 Rust runtime 实现。

## 1. 核心决策

Windows 默认 code-first 入口改为两个对等 adapter：

```text
CLI: adh python ─────┐
                     ├─→ Python Execution Service
MCP: run_python ─────┘
  → Worker Manager
  → adhd.exe supervises persistent Python cell worker
  → prebound computer object
  → named pipe capability calls
  → adhd.exe policy/session/log
  → adh-windows-driver.exe
```

CLI/MCP 不再要求 agent 逐个调用下面这些孤立动作：

```text
observe / click / perform_secondary / type_text / press_key
set_value / scroll / drag / verify
```

它们只保留为 `computer` Python 对象的方法和 Robot Framework keywords，不再生成单动作 CLI 命令。变化的是 agent 的调用方式，不是动作语义和底层 action path。

MCP 工具面只有：

```text
start_session
run_python
reset_python
close_session
```

CLI 对应入口是 `adh python`，MCP 对应入口是 `start_session` / `run_python` / `reset_python` / `close_session`。它们调用同一个 `PythonExecutionService`，使用同一个 cell compiler、worker manager、固定 ADH runtime、budget、timeout 和 cell result schema。CLI 不通过 MCP，MCP 也不通过 CLI。

`reset_python` 是 MCP 的故障恢复和清空 globals 工具；CLI REPL 提供等价的 reset 命令。target management、observe 和 action 全部通过 cell 内的 `computer.*` 完成。

这样可以把多步操作压缩为一次 CLI cell 或 MCP tool call：

```python
window = computer.get_window(app="Settings")

for _ in range(8):
    computer.scroll(window, dy=720, at=(900, 650), delivery="auto")

state = computer.observe(window, include_tree=True)
state
```

这减少的是 agent 与执行入口之间的往返和模型决策开销。每个 `computer.*` 桌面动作仍逐个经过 daemon policy、dispatch、verification 和 event log；普通 Python 直接产生的 OS 副作用不在该承诺内。

## 2. 设计原则

### 2.1 Python 是编排层，不是 Windows driver

Python 负责：

- 变量、循环、条件和辅助函数；
- 调用稳定的 `Computer` SDK；
- 选择要返回给模型的 observation 和摘要；
- 为 Robot library 和 RPA generator 提供共享语义模型。

ADH 的 `computer` binding 不负责：

- 拦截普通 Python 对 UIAutomationClient、`user32.dll` 或其他 OS API 的直接调用；
- 保存 UIA native handle；
- 为绕过 `computer.*` 的普通 Python 副作用提供 daemon policy 或 action log；
- 直接写 session 的 canonical event log。

### 2.2 一次 cell，不等于一个原子事务

一段 Python 可以执行多个动作，但桌面状态不能回滚。若第 5 个动作失败，前 4 个动作已经发生。共享 execution service 的 `CellResult` 必须返回：

```text
cell status
completed_action_count
last_value
stdout/stderr summary
child event ids
partial_effects=true|false
has_side_effects=true|false
```

文档和 skill 不得把 Python cell 描述成 transaction。

### 2.3 Execution context 生命周期

Python execution context 参考 Jupyter kernel session，但不复用桌面 ADH session 的身份：

```text
context_id
  → Python worker + globals + cell queue + worker_generation

desktop_session_id
  → observations + snapshots + artifacts + action events
```

一个 context 在 `start_session` 时绑定一个 desktop session，生命周期内不得换绑。每个 context 只拥有一个 worker，同一 context 的 cells 按到达顺序串行执行；不同 context 才允许并行。持久性由 entry adapter 决定：

```text
adh python --code / --file
  → 单次 execution context，结束后 worker 退出

adh python
  → REPL execution context，globals 在 REPL 生命周期内保留

MCP run_python
  → connection-scoped default context，或由 start_session 显式创建的 context
```

三种形态由同一个 `PythonExecutionService` 创建 context。允许下面的对象在持久 context 内跨 cell 存活：

```python
window
state
自定义纯 Python 变量和辅助函数
```

agent 生命周期方法：

- `start_session(desktop_session_id=None)`：创建 context 和 worker，返回独立 `context_id`；
- `reset_python(context_id)`：仅在 context idle 时保留绑定、重建 worker 并清空 globals；busy 时返回 `context_busy`；
- `close_session(context_id)`：仅在 context idle 时终止 worker/descendants 并释放 context；busy 时返回 `context_busy`；
- `run_python(context_id=None, ...)`：未给 context 时使用 connection default context，并按 start 语义惰性创建。

close/reset 都不删除 desktop session、event log 或 artifacts，也不回滚已经发生的桌面或普通 Python 副作用。

但 `WindowRef`、`Observation`、`ElementRef` 都只是可重验证的数据对象：

- action 前由 daemon rehydrate window；
- `ElementRef` 始终携带 `snapshot_id + element_index`；
- driver restart、窗口重建或 UI 改变后仍执行 stale check；
- native UIA handle 不进入 Python worker。

### 2.4 对等 adapter 与共享服务

```text
CLI adh python ─┐
                ├→ Python Execution Service → trusted worker + Computer binding
MCP run_python ─┘

Robot library ──────→ Computer SDK → daemon
```

CLI/MCP code cell 共享完整 execution contract。Robot 不需要 cell 控制流，直接复用 Computer SDK。三条入口共享 protocol DTO、daemon policy 和 event schema；没有任何 adapter 以另一个 adapter 的命令行或 wire protocol 作为内部 API。

## 3. Shared Code-First Python API

本节是设计概览。逐方法签名、完整 DTO、默认值、错误码、MCP schema 和 adapter 映射的规范性定义见 `../reference/computer-sdk-api.md`；发生冲突时以 API Reference 为准。

### 3.1 预置 globals

每个 worker cell 预置：

```python
computer: Computer
session: SessionInfo
emit: Callable[[object], None]
```

不要求 agent import `adh`。入口 skill 直接教 agent 使用 `computer`。

返回规则：

- cell 最后一个 expression 作为 `last_value` 序列化；
- `emit(value)` 可显式返回多个文本、JSON、image 或 artifact；
- `print()` 进入受长度限制的 stdout；
- 中间 observation 默认只写 session artifact，不把每张截图都塞回模型；
- 返回对象必须经过 DTO serializer，不允许泄露 native handle 或 Python object repr。

### 3.2 目标与观察

第一版稳定方法：

```python
computer.list_apps()
computer.list_windows(app=None)
computer.get_window(window=None, *, app=None, title_contains=None, pid=None)
computer.launch_app(app=None, *, bundle_id=None, aumid=None, args=None, wait_for_window=10.0)
computer.focus_window(window)
computer.observe(
    window,
    *,
    include_screenshot=True,
    include_tree=True,
    include_actions=False,
)
```

核心对象：

```python
WindowRef(app: str, id: str | int, title: str | None, pid: int | None)
Observation(session_id, snapshot_id, platform, window, screen, tree, elements, artifacts)
ElementRef(snapshot_id: str, element_index: int)
```

使用方式：

```python
apps = computer.list_apps()
window = computer.get_window(app="Notepad")
state = computer.observe(window)
editor = state.element(3)
```

`state.element(index)` 只构造带 snapshot 绑定的延迟验证 `ElementRef`，不要求 index 已出现在 compact observation，也不在 worker 中保存 native element。daemon 在动作执行时根据完整 snapshot store 统一验证元素存在性、作用域、stale 状态和 relocation。

### 3.3 动作与验证

第一版稳定方法：

```python
computer.click(window, *, element=None, at=None, delivery="auto", verify="auto")
computer.double_click(window, *, element=None, at=None, delivery="auto", verify="auto")
computer.perform_secondary(window, *, element, action, delivery="auto", verify="auto")
computer.type_text(window, text, *, element=None, delivery="auto", verify="auto")
computer.set_value(window, value, *, element, delivery="auto", verify="auto")
computer.press_key(window, key=None, *, keys=None, delivery="auto", verify="auto")
computer.scroll(window, *, dy=0, dx=0, element=None, at=None, delivery="auto")
computer.drag(window, *, start, end, delivery="auto", verify="auto")
computer.verify(window, condition)
```

`element` 接受 `ElementRef`，不接受无 snapshot 的裸 index。为交互式简洁性允许：

```python
computer.click(window, element=state.element(12))
```

不允许：

```python
computer.click(window, element=12)
```

不存在额外的 snapshot 关键字参数。所有 element-targeted action 始终只接受 `ElementRef`，避免 persistent globals 让裸 index 看起来仍然有效。

secondary action 继续使用 observation 动态披露的 action label / action id，不设计静态全集：

```python
state = computer.observe(window, include_actions=True)
computer.perform_secondary(
    window,
    element=state.element(7),
    action="Expand",
)
```

### 3.4 典型批量操作

快速滚动：

```python
window = computer.get_window(app="Settings")
for _ in range(8):
    computer.scroll(window, dy=720, at=(900, 650))

computer.observe(window)
```

表单填写：

```python
window = computer.get_window(app="Invoice App")
state = computer.observe(window)

fields = {
    "Vendor": "Acme Inc",
    "Amount": "123.45",
    "Date": "2026-07-10",
}

for label, value in fields.items():
    element = state.find(role="text_field", name=label)
    computer.set_value(window, value, element=element)

computer.click(window, element=state.find(role="button", name="Submit"))

import time
deadline = time.monotonic() + 10.0
while True:
    current = computer.observe(window, include_screenshot=False, include_tree=True)
    if "Submitted" in (current.tree or ""):
        break
    if time.monotonic() >= deadline:
        raise TimeoutError("Submitted did not appear")
    time.sleep(0.25)
```

失败后观察并分支：

```python
from adh.sdk import ADHActionError

try:
    computer.click(window, element=state.element(12), verify="tree")
except ADHActionError as exc:
    state = computer.observe(window, include_actions=True)
    emit({"error": exc.info, "state": state})
```

动作成功只返回 `ActionResult(ok=True)`；失败抛 `ADHActionError`。未捕获异常自动终止后续 Python 语句，agent 只有显式 `try/except` 才会继续。详细 dispatch/fallback 信息保留在 child event log，不进入 v1 public `ActionResult`。

## 4. Frontend 与 Execution Service Contract

### 4.1 共享 `execute_cell`

CLI 和 MCP adapter 都把输入归一化成：

```python
CellRequest(
    code: str,
    context_id: str | None,
    timeout_ms: int,
    max_actions: int,
    result_mode: str,
    entry_adapter: Literal["cli", "mcp"],
)
```

并调用同一个：

```python
PythonExecutionService.execute_cell(request) -> CellResult
```

`CellResult` 是 transport-neutral DTO。CLI adapter 把它映射为 stdout/stderr/exit code，MCP adapter 把它映射为 `content` / `structuredContent`。service 层不得 import CLI parser 或 MCP server 类型。

### 4.2 CLI `adh python`

```bash
adh python
adh python --code "computer.list_apps()"
adh python --file workflow.py
adh python --desktop-session s_001 --file workflow.py
adh python session start --desktop-session s_001
adh python session close <context_id>
```

`--code` / `--file` 默认使用与 MCP 相同的 trusted worker。它们允许完整 Python，包括 import、文件、网络、subprocess 和 ctypes；是否成功由 agent host/OS 权限决定。REPL 的 reset 命令调用 `PythonExecutionService.reset_context()`。

### 4.3 MCP `run_python`

输入：

```json
{
  "code": "for _ in range(8):\n    computer.scroll(window, dy=720)",
  "timeout_ms": 30000,
  "max_actions": 100,
  "result_mode": "last_expression"
}
```

`timeout_ms` 和 `max_actions` 是请求上限，不是调用方绕过服务端限制的授权。服务端可降低它们。

多 cell agent workflow 应先调用 `start_session` 并把返回的 `context_id` 传给每次 `run_python`；简单单 context workflow 可以省略，由 MCP connection 惰性持有 default context。相同 context 上的并发调用进入 FIFO queue，不并行修改 globals。

返回：

```json
{
  "content": [
    {"type": "text", "text": "8 actions completed"}
  ],
  "structuredContent": {
    "adh_version": "0.1.0",
    "runtime_id": "adh-python-cp312-win-x64-0.1.0",
    "entry_adapter": "mcp",
    "context_id": "ctx_01",
    "worker_generation": 1,
    "cell_id": "cell_0042",
    "desktop_session_id": "s_001",
    "status": "ok",
    "completed_action_count": 8,
    "has_side_effects": true,
    "partial_effects": false,
    "last_value": null,
    "emitted": [],
    "child_event_ids": ["evt_101", "evt_102"],
    "artifacts": [],
    "stdout": "",
    "stderr": "",
    "stdout_truncated": false,
    "stderr_truncated": false,
    "error": null,
    "duration_ms": 842
  }
}
```

`has_side_effects=true` 表示 cell 已执行桌面动作。`partial_effects=true` 只表示 cell 在失败或超时前已经完成至少一个动作；成功完成全部动作时为 `false`。出现 partial effects 后，agent 必须先 observe，不能盲目重跑整个 cell。

### 4.4 MCP session lifecycle

`start_session` 创建类似 Jupyter kernel 的 persistent context，返回 `context_id`、`desktop_session_id` 和初始 `worker_generation`。

`reset_python`：

- 只在 context idle 时终止当前 worker；running/queued 时返回 `context_busy`；
- 清空 globals 和 stdout；
- 启动新的 trusted worker；
- 不清空 ADH session、event log 或桌面副作用；
- 返回新的 `worker_generation`。

worker 崩溃、超时或违反资源限制后必须自动 reset。旧 `WindowRef` / `Observation` 不跨 generation 自动恢复；agent 应重新获取 window 并 observe。

`close_session` 只关闭 idle context，并终止其 worker 与后代进程。context 存在 running 或 queued cell 时返回 `context_busy`，不得终止或丢弃它们；v1 不提供用户 cancellation。关闭后的显式 `context_id` 不会自动复活；再次执行必须先 `start_session`。timeout、worker crash 和 MCP host 进程退出仍可触发内部强制 cleanup，但不构成用户可调用的 cancel contract。

## 5. Runtime 与进程隔离

Windows 增加共享 execution service 和一个逻辑 worker 进程：

```text
CLI Adapter ─┐
             ├→ PythonExecutionService → WorkerManager
MCP Adapter ─┘                  ↓ daemon client
                            adhd.exe
                              ├─ supervises adh-python-worker.exe
                              │       └─ private capability calls → adhd.exe
                              └─ supervises adh-windows-driver.exe
```

`adh-python-worker.exe` 是产品打包名。开发期允许由同一 embedded Python distribution 以内部入口启动，但 release artifact 必须把它作为可检查、可签名、可单独终止的进程身份。

Python 侧 `WorkerManager` 是 daemon worker protocol 的 client/orchestrator；真正创建 Job Object/process group、进程和 `computer.*` capability 的是 `adhd.exe`。worker 使用当前用户 token。CLI/MCP 共用 Python execution orchestration，同时不会把 Windows 进程生命周期逻辑复制到两个 frontend。

Robot 不启动 cell worker：

```text
Robot keyword adapter → Computer SDK → adhd.exe
```

worker contract：

- 正式渠道使用 ADH 自带的 pinned CPython 3.12 runtime，不依赖用户 PATH。
- 默认执行完整 trusted Python，不做 AST allowlist。
- 允许 import、open、eval/exec、subprocess、socket、ctypes、注册表和工作区外文件访问。
- agent host/OS sandbox 决定这些操作能否成功。
- Job Object 只用于 timeout、crash/host-exit cleanup 和 idle close，不是安全 sandbox。
- `computer.*` capability 退出时由 daemon 撤销；普通 Python OS 能力不属于该 capability。

Rust daemon 仍是 `computer.*` 的可信执行边界，但不是任意 Python 的安全边界。普通 Python 可以绕过 SDK 直接产生桌面或系统副作用；这些副作用不会自动进入 action log。

## 6. Trusted Python 能力与运行限制

worker 提供完整 Python 3.12 语言、标准库和 ADH release 锁定的第三方包。执行环境固定为 ADH 自带 runtime；不接受 venv、interpreter、site-packages 或 `PYTHONPATH` overlay，详见 `agent-computer-use-python-runtime-packaging-design.md`。

ADH 仍提供操作性限制，用于产品稳定性而非权限控制：

每个 cell 默认限制：

```text
wall clock: 30s
desktop actions: 100
observations: 20
stdout: 64 KiB
returned JSON/text: 1 MiB before artifact spill
screenshots returned to model: 4
```

timeout、输出和 screenshot 限制可由 adapter/config 调整。`desktop actions` 与 `observations` 只统计 `computer.*` 调用，不能约束普通 Python 循环、文件、网络或子进程副作用。

## 7. Policy、超时与故障清理

代码只经过 syntax compile、last-expression/source-span instrumentation；不做安全 allowlist。每个 `computer.*` 调用再经过 action-level policy：

```text
cell compile / instrumentation
  → start worker execution
  → resolve capability call
  → target validation
  → risk classification
  → allow/deny policy check
  → dispatch
  → verification
  → child event log
```

policy 在动作 dispatch 前直接返回 allow 或 deny，不暂停 cell、不等待批准。deny 或 foreground guard failure 让当前 capability call 抛出标准 `ADHActionError`；异常未捕获时立即终止后续 Python 语句，调用方可用 `try/except` 显式恢复。

v1 不提供用户 cancellation。cell timeout、worker crash 或宿主进程退出时，Job Object 负责终止 worker 及后代进程并释放输入状态；这些属于内部故障清理。

## 8. 日志与可观测性

新增事件类型：

```text
python.cell.start
python.cell.end
python.cell.error
python.worker.reset
```

每个 action 事件增加：

```json
{
  "actor": "agent_python",
  "entry_adapter": "cli",
  "execution_mode": "python_cell",
  "cell_id": "cell_0042",
  "source_span": {"start_line": 2, "end_line": 2},
  "control_context": [
    {"kind": "for", "loop_id": "loop_1", "iteration": 3, "bound": 8}
  ],
  "semantic_action": "scroll",
  "action_path": "windows.send_input.foreground_wheel"
}
```

cell source 可能包含业务数据或秘密。默认日志只记录：

- `source_hash`；
- redacted normalized AST summary；
- source span 到 child event 的映射；
- 完整 source 作为受 retention/redaction policy 管理的私有 artifact，可由配置关闭。

action event 仍是 RPA 生成的事实来源。cell source 用于恢复控制流意图，不代替真实 dispatch 和 verification 证据。

## 9. Robot Framework 集成

### 9.1 共享 Python SDK

共享包结构：

```text
adh/sdk/
  computer.py       # transport-neutral semantic client
  models.py         # WindowRef/Observation/ElementRef/ActionResult
  conditions.py
  protocol.py

adh/python_runtime/
  execution_service.py
  worker_manager.py
  bindings.py       # prebound computer/session/emit
  cell_compiler.py  # syntax + result/control-flow instrumentation
  environment.py    # resolve and verify the single embedded ADH runtime
  serializer.py
  worker.py

adh/robot/
  ADHLibrary.py     # Robot keyword adapter over adh.sdk.Computer
  listener.py
```

CLI/MCP 的 code-first adapter 共用 `execution_service.py` 和 `worker_manager.py`。worker bindings 与 Robot library 共用 DTO 和语义 method，但 Robot 不需要 cell execution。Robot library 直接通过 Computer SDK 连接 daemon，不通过 agent cell worker；精确 keyword contract 见 `../reference/robot-library-api.md`。

### 9.2 从 Python cell 轨迹生成 Robot

RPA generator 先读取 child action events，再读取 `control_context`：

```text
相同 source span + 有界连续 iteration + 相同 selector strategy
  → 候选 Robot FOR block

条件分支只有实际走过一支
  → 生成 IF 时必须有可重算 condition
  → 否则只生成实际动作并标注需要人工泛化

坐标重复滚动
  → 优先生成 Scroll Until / Wait Until 等高阶 keyword
  → 无稳定条件时才保留有界 FOR
```

示例 Python：

```python
for _ in range(8):
    computer.scroll(window, dy=720)
```

不一定机械生成八个 Robot `Scroll`。若后续 observation 表明目标是找到 `Privacy`，生成器应优先输出：

```robot
Scroll Until Element Is Visible    name=Privacy    max_scrolls=8    dy=720
```

因此 Python code-first 提供控制流线索，完整 action log 提供执行证据，Robot generator 负责语义提炼。

## 10. 开发与发布要求

Windows dev runtime 增加：

```text
%LOCALAPPDATA%\ADH Dev\adh-python-worker.exe
%LOCALAPPDATA%\ADH Dev\python-runtime\...
```

release package 增加同等 artifact，并要求：

- runtime 来自 pinned `python-build-standalone`，Python ABI 固定为 cp312；
- worker 与 shared embedded runtime 版本固定；
- worker exe 签名且 publisher 与其他 ADH binaries 一致；
- trusted Python import/file/subprocess/socket 与固定 base package set 有 smoke；
- Job Object timeout/crash/host-exit descendant cleanup 有 smoke，但不宣称限制 Python 权限；
- npm/global shim 的 cwd 和 PATH 不改变 base runtime identity；
- `doctor --json` 输出 runtime manifest、generation、trust model 和 capability pipe 状态。

建议诊断字段：

```json
{
  "adh_version": "0.1.0",
  "runtime_id": "adh-python-cp312-win-x64-0.1.0",
  "python_runtime": {
    "mode": "embedded",
    "provider": "python-build-standalone",
    "version": "3.12.x",
    "abi": "cp312",
    "manifest_valid": true,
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
  }
}
```

## 11. 迁移顺序

Windows first usable 按以下顺序加入 code-first：

1. 先稳定 `adh.sdk.Computer` DTO 和 named pipe client。
2. 用 Python cell contract tests 证明 SDK 不丢 action path / policy 字段；不实现单动作 CLI。
3. Robot `ADHLibrary` 直接复用同一个 SDK adapter，contract 见 `docs/reference/robot-library-api.md`。
4. 按 `agent-computer-use-python-runtime-packaging-design.md` 打包 pinned CPython 3.12 base runtime。
5. 定义 transport-neutral `CellRequest` / `CellResult` 和 `PythonExecutionService`。
6. 实现单次、无持久 globals 的 trusted worker，同时打通 `adh python --code` 与 MCP `run_python` → `computer.observe`。
7. 加入独立 `context_id`、串行 cell queue、持久 globals、last expression、`emit`、CLI REPL reset，以及 MCP `start_session` / `reset_python` / `close_session`。
8. 加入完整 import/file/network/subprocess、固定 environment identity、timeout、故障清理和 partial-effect response smoke。
9. 加入 source span / control context instrumentation，以及 `entry_adapter` 日志字段。
10. CLI 把 CellResult 映射为 stdout/stderr/exit code；MCP 映射为 content/structuredContent，并做 contract parity test。
11. MCP 默认只广告 `start_session` / `run_python` / `reset_python` / `close_session`；CLI 把 `adh python` 作为主要入口。
12. 删除 legacy/single-action CLI 与 MCP action tools；诊断统一通过 `adh dev run_python` 或诊断脚本。
13. RPA generator 使用 `computer.*` child action events + control context 生成 Robot 候选控制流。

完成第 1 到第 8 步，并通过 CLI/MCP parity 与 trusted runtime smoke 后，才算 Python code-first 的 Windows M2 最小闭环。控制流 instrumentation 和 RPA 抽象进入 M4 RPA generator alpha。

## 12. 明确不做

M0-M4 不做：

- 在 daemon 或 driver 进程内 `exec` agent Python；
- 在正式 ZIP/npm 包中回退到用户系统 Python；
- 把 worker 或 AST instrumentation 宣称为 Python 安全边界；
- 由 ADH 自己阻止普通 Python 的 import、文件、网络、进程或注册表操作；
- 把一个 cell 当作可回滚事务；
- 根据 Python 源码直接生成 RPA 而忽略真实 action log；
- 让 Robot Framework 通过 agent cell worker 执行；
- 提供用户 cancellation 或等待 approval 的 cell 状态；
- 为追求单次调用效率而跳过逐动作 policy 或 event log。

## 13. 最终定稿

Windows 版本的 agent-facing contract 定稿为：

```text
Python code-first CLI + MCP
  + equal entry adapters
  + shared Python Execution Service
  + pinned python-build-standalone CPython 3.12
  + persistent trusted worker
  + host-enforced safety model
  + prebound Computer SDK
  + Rust daemon/driver as computer.* trusted execution boundary
  + per-action policy and logs
  + shared SDK for Robot Framework
  + control-flow-aware RPA generation
```

Python 带来的核心价值是把多个动作和控制流压缩进一次 CLI cell 或 MCP tool call，并让实时探索、Robot library 与 RPA 生成共享同一语义层；CLI 与 MCP 不互相复用，而是对等复用 execution service。它不替代 Rust Windows backend，也不降低安全和审计边界。
