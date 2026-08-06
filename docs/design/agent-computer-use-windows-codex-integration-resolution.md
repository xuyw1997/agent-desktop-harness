# ADH Windows Codex 集成问题与收口结果

状态：Stage 8、10、11、12 已关闭

本文保留真实 Codex 桌面测试暴露问题的结论，不再保留已经删除的 CLI 命令和
第二 runtime 操作手册。现行合同以以下文档为准：

- `agent-computer-use-windows-python-execution-design.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-single-runtime-design.md`
- `agent-computer-use-windows-implementation-plan.md`

## 1. 原始问题

真实 QQ 音乐任务暴露过以下系统问题：

- 每个 shell cell 启动新 adapter/worker，globals 无法跨进程保持；
- agent host 未加载四个 ADH MCP tools，只能走 shell fallback；
- CLI 启动成本和宽 observation 输出占据主要执行时间；
- screenshot/artifact 只能通过内部路径间接读取；
- sandbox 内命名管道访问被拒绝时，恢复建议会误导 agent 启动第二个 daemon；
- app discovery 和 selector 结果过宽，导致重复观察和模型侧筛选。

## 2. 已落地决策

### 2.1 四个统一 execution 入口

CLI 与 MCP 使用相同名称：

```text
start_session
run_python
reset_python
close_session
```

Windows CLI 由 Rust native fast path 解析这些命令并直接请求 daemon protocol；
用户代码只在固定 bundled runtime 的 daemon-owned worker 内运行。不存在 REPL、
ephemeral、current/list/use 或嵌套 session command。

### 2.2 Persistent session

daemon 是 session、worker、globals、execution lease、generation、timeout 和 cell
event 的唯一事实源。独立 CLI 进程通过 `--session-id` attach 同一 session，或者
复用 daemon-owned current session。MCP 使用 connection-default session。

同一 session 最多运行一个 cell；busy 时立即返回 `session_busy`。reset 更换
worker 并清空 globals；timeout/crash 终止 worker process tree、增加 generation，
随后 session 可以恢复。

### 2.3 MCP 与 artifact transport

agent 安装通过 `adh install agent --client <client> --scope <scope>` 原子安装
skill、写入 MCP 配置并探测六工具 inventory。MCP `run_python` 返回 compact text
content，并可附加一个 PNG screenshot image content。CLI 通过 `adh artifact
get/export` 使用 opaque artifact id，不猜内部路径。

### 2.4 Sandbox recovery

Codex 已加载 host-managed ADH MCP 时优先使用 MCP。shell sandbox 返回
`sandbox_ipc_denied` 或 Windows `os error 5` 时，不启动第二个 daemon，不修改
pipe ACL；改用已注册 MCP，或在必须验证 native CLI 时按原命令在沙箱外执行。

### 2.5 输出与性能

`emit` 使用 compact projection、去重、32 KiB budget 和 truncation metadata；超限完整值由 daemon 注册为 JSON Artifact，MCP 只返回有界预览、大小和 ArtifactRef。
agent 在一个 cell 内完成确定性筛选、循环、等待和短动作序列，只在需要新模型
判断、用户确认或 UI 证据变旧时结束 cell。warm CLI 和多进程 session gate 位于
`tests/integration/windows/test_stage8_cli_sessions.py`。

## 3. 当前验证

- 三个独立 CLI 进程复用同一 worker pid/generation 和 globals；
- reset、timeout recovery、busy-no-queue、close 均有集成 gate；
- MCP inventory 精确为七个 tools：四个 session/Python tools 加 `init_rpa`、`validate_rpa`、`run_rpa`；
- screenshot image content 与 artifact export 有 Windows 集成 gate；
- smoke S0/S1 通过 `scripts/windows/smoke.cmd` 使用产品 bundled runtime；
- Windows 只有一套正式 install root、manifest 和 pipe identity。

## 4. 后续测试原则

新的 Codex 集成问题必须记录：agent host tool inventory、entry adapter、session id、
worker generation、cell/action event id、输出字节数、artifact id、实际 action path
和 wall-time 分解。不得用单个成功截图替代跨进程 session、policy、cleanup 或
artifact transport 的合同证据。
