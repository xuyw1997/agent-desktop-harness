# ADH Python Code-First 渐进披露设计

状态：Windows alpha 现行设计

## 1. 唯一执行模型

ADH 只向 agent 披露 Python code-first 的 `computer` 对象，不公开孤立的
click、observe、type 或 screenshot 命令。循环、条件、重试、数据清洗和批量
处理留在同一个 Python cell 中；每个 `computer.*` 调用仍通过 daemon policy、
平台 dispatch、verification 和 canonical event log。

CLI 与 MCP 是共享 `PythonExecutionService` 的对等 adapter。两边的执行名称
完全一致：

```text
start_session
run_python
reset_python
close_session
```

CLI 示例：

```powershell
adh start_session
adh run_python --code "emit(computer.list_apps())"
adh run_python --file workflows/invoice.py
adh reset_python
adh close_session
```

CLI 不调用 MCP，MCP 也不启动 CLI。未指定 session id 时，顺序工作流复用
daemon 维护的默认 session；隔离或并行任务才显式传递 session id。没有 REPL、
ephemeral 或嵌套 `python session` 命令面。

## 2. Agent 工作循环

1. 用稳定 app/window identity 选择目标。
2. observe 获取当前 screenshot/tree 证据。
3. 用语义 selector 或当前 snapshot 的 `state.element(index)` 解析目标。
4. 执行短而连贯的动作序列。
5. UI 可能变化时重新 observe，再继续或验证。

只有显式 `emit(...)` 的值返回给 agent。大 observation 应先在 cell 内筛选，
只 emit 下一步决策所需的紧凑字段。cell 失败、timeout 或
`partial_effects=true` 后，不盲目重跑；先判断 UI 是否可能变化，再复用现有
证据或重新 observe。

## 3. Skill 披露层级

入口 `skills/adh/SKILL.md` 只教授基本循环、六个 MCP tool、CLI fallback 和
host confirmation 边界。需要时再读取：

- `references/api.md`：Computer SDK、selector、结果和 CLI/MCP 会话合同；
- `references/action-path-diagnostics.md`：动作、selector、partial effects；
- `references/platform-diagnostics.md`：安装、Doctor、session、capture；
- `references/rpa-authoring.md`：agent 自己编写、运行和调试 Robot 源码。

底层 UIA、HWND、WGC、SendInput 等 action path 只作为诊断证据，不是 public
调用参数，agent 不能覆盖 driver 的自动选择。

## 4. 单一产品环境

Windows 只有一套正式 runtime identity：

```text
%LOCALAPPDATA%\Programs\ADH\payload
\\.\pipe\adh-session-<sid>-<terminal-session>
runtime-manifest.json
```

仓库开发、refresh、smoke、benchmark 和 repl 是 `scripts/windows` 下的脚本，
不是产品 CLI namespace，也不会创建第二套 daemon、pipe、manifest 或安装根。

## 5. RPA

ADH 不从录制 session 或事件日志生成业务源码。agent 像 coding agent 一样：
探索真实应用、直接写 Robot/Python helper、validate、run、查看日志和 artifact、
修改并重跑，最后 package。Robot 源码不得保存 snapshot id、element index、
秘密或其他瞬时状态。

## 6. 数据与审计边界

`run_python` 提供 trusted/full Python；普通文件、网络、import 或 subprocess
行为由 agent host、OS 和企业 policy 管理。只有 `computer.*` 桌面动作进入 ADH
policy 和 canonical desktop action log，agent 不得用其他自动化路径绕过它。
