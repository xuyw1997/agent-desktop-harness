# ADH Windows Python Execution 设计

状态：Windows alpha 现行合同

## 1. 目标

CLI 和 MCP 提供同一套 trusted Python execution，并复用同一个 daemon-owned
session、worker、globals、timeout、serializer、Computer SDK 和 event contract。
CLI 不通过 MCP，MCP 不通过 CLI。

## 2. 对外命令

CLI execution command 名与 MCP tool 名精确一致：

| 生命周期 | CLI | MCP |
|---|---|---|
| start | `adh start_session` | `start_session({})` |
| run | `adh run_python --code/--file` | `run_python({code,...})` |
| reset | `adh reset_python` | `reset_python({...})` |
| close | `adh close_session` | `close_session({...})` |

CLI 的 session 参数写作 `--session-id`。CLI 没有 REPL、ephemeral、current、
list、use 或嵌套 `python session` 命令。

## 3. Session 与 worker

`adhd.exe` 是 session registry、worker lifecycle 和 top-level execution lease
的唯一 owner。每个 session 最多一个 `adh-python-worker.exe`，并保存该 session
的 Python globals。独立 CLI 进程只 attach daemon session，不在 adapter 内另建
worker。

未传 session id 时，CLI 复用 daemon-owned current session；不存在时创建并设为
current。MCP 复用 connection-default session；不存在时惰性创建。隔离或并行任务
显式 `start_session`，然后把返回 id 传给 run/reset/close。

同一 session 同时只运行一个顶层 cell，不排队；busy 时立即返回
`session_busy`。当前 cell 的 `computer.*` child call 通过 capability/correlation
重入 daemon。reset 终止旧 worker、增加 generation 并清空 globals；close 只关闭
idle session。

## 4. Cell 合同

worker 预置：

```python
computer: Computer
session: SessionInfo
emit: Callable[[object], None]
```

只有 `emit` 的 JSON-compatible 值返回。最后一个表达式不会隐式返回。结果至少
包含 `status` 和 `emitted`；stdout/stderr、timeout、partial effects、action counts
和 artifact metadata 只在相关时出现。CLI 映射为 JSON stdout 与退出码；MCP
映射为 text content，并最多附加一个 screenshot image content，不重复
`structuredContent`。

## 5. Timeout、crash 与恢复

timeout 返回稳定状态并使用退出码 124。daemon 终止 worker process tree、撤销
cell capability、增加 worker generation，并让同一 session 可再次运行。worker
crash、daemon restart 和 stale session 返回结构化错误；ADH 不回滚已经完成的
普通 Python 或桌面副作用。

失败或 `partial_effects=true` 后，agent 不重跑整个 cell。UI 可能变化时先重新
observe，再只执行未完成部分。

## 6. Trusted Python 边界

worker 提供 full Python，不宣称是安全沙箱。文件、网络、subprocess、ctypes、
import 和工作区外访问由 agent host、OS 和企业 policy 控制。ADH 只审计通过
`computer.*` 发生的桌面动作；不得用其他自动化路径绕过 ADH policy 和日志。

## 7. Windows native fast path

`adh.exe` 原生解析四个 execution command，并直接请求 daemon protocol，避免
为每个 cell 启动 embedded adapter Python。用户代码仍只在随产品固定 runtime
启动的 worker 中执行。其他 Python-backed 命令（MCP adapter、artifact、RPA）
通过同一 payload 的 embedded Python 运行。

## 8. 验收

- 三个独立 CLI 进程对同一 session 复用 worker pid/generation 和 globals；
- reset 更换 worker 并清空 globals；
- timeout 后 session 可恢复；
- busy cell 不排队；
- CLI 四个 session/Python 命令与 MCP 中的同名工具完全一致；MCP 另外提供复用 `adh rpa init/validate/run` 实现的 `init_rpa`、`validate_rpa` 和 `run_rpa`。
- CLI/MCP 的 session、cell、result 和 event schema 一致。
