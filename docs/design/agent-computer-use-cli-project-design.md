# Agent Computer Use CLI 项目设计文档

日期：2026-07-03  
工作名：`agent-desktop-harness`，下文简称 ADH  
目标平台：macOS + Windows  
定位：给 agent 使用的 desktop computer use CLI / MCP / Robot Framework / RPA coding platform

## 0. 背景与参考

这个项目要做的不是传统 RPA 工具，也不是单纯的 screenshot executor，而是一个面向 agent 的本地桌面自动化系统：

1. 提供常规 computer use 能力：截图、app/window 状态、键鼠、结构化 UI tree、文本输入、滚动、拖拽等。
2. 记录完整操作日志，日志用于审计，也用于 agent 编写和调试 RPA 时复盘真实执行。
3. 能作为 Robot Framework library 使用。
4. 提供“王炸功能”：agent 像 coding agent 一样编写、运行、调试和打包可复用 Robot Framework task，ADH 提供固定 runner、校验器和完整失败证据。
5. 支持 macOS + Windows，但不强制两个平台的工具完全一样；相反，允许充分发挥各平台能力。唯一硬要求是两个平台都支持 Robot Framework 集成和 agent-authored RPA 开发闭环。
6. 提供真正可用的发布机制：用户可以通过 Homebrew / npm 等一行命令安装，并能用 `adh grant` 完成 macOS 首次授权引导。
7. Windows agent 默认通过一段 Python code 调用预置 `computer` 对象，而不是连续调用孤立动作工具；Python 负责控制流，Rust daemon/driver 仍负责可信执行。

本设计参考了以下本地调研与源码：

- `iFurySt/open-codex-computer-use`，本地 commit `8fada12`。关键启发：Codex-like CLI/MCP/plugin，默认关闭危险 global pointer fallback，状态里同时包含元素与截图。
- `AmrDab/clawdcursor`，本地 commit `ff51c5a`。关键启发：跨 OS PlatformAdapter、Windows PowerShell UIA bridge、macOS TCC/Swift host app。
- `trycua/cua`，本地 commit `73fe822`。关键启发：`get_window_state` 同时返回 tree + screenshot；action 时选择 `element_index` 或 `x,y`；`delivery_mode` 明确区分 background / foreground。
- Robot Framework 官方 User Guide 7.4.2。关键事实：Robot Framework 是 Python-based、extensible、keyword-driven，官方支持 RPA tasks；核心框架通过 libraries 与被测/被自动化系统交互；支持 Python library、dynamic library、remote library、listener、JSON output 等扩展点。

## 1. 产品定位

ADH 的一句话定位：

```text
一个让 agent 能一行安装、完成桌面授权、操作真实桌面，并像写代码一样开发和调试 Robot Framework RPA task 的跨平台 computer use CLI。
```

它面向三类使用场景：

1. **Agent 实时执行**
   - Agent 通过 CLI，或通过 MCP 的持久 Python cell 操作用户桌面。
   - MCP 中由 `computer.*` Python SDK 表达观察和动作，可在一次调用中使用变量、循环、条件和辅助函数。
   - 适合 Codex、Claude Code、Cursor、OpenAI Agents SDK、LangGraph 等 agent runtime。

2. **开发/调试自动化流程**
   - 用户让 agent 完成一次任务。
   - 系统记录所有观察、动作、输入、输出、失败、重试和最终结果。
   - Agent 根据真实应用状态、canonical events 和 artifacts 直接编写并调试 Robot task。

3. **生产 RPA 运行**
   - 不再由大模型实时看图决策。
   - 直接运行 agent 编写并通过回归验证的 `.robot` task、Python library 和参数配置。
   - 支持手动输入、环境变量、JSON/YAML 数据源和产物输出。

## 2. 设计原则

### 2.1 不做最小公分母跨平台 API

macOS 和 Windows 的差异很大：

- macOS 有 AX、TCC、ScreenCaptureKit、CGEvent/SkyLight、bundle id、Spaces。
- Windows 有 UIA/MSAA、HWND、PostMessage、SendInput、WGC、UWP/AUMID、UIAccess/UIPI。

如果强行做完全一致的工具表面，会拖低两个平台的能力。

ADH 采用：

```text
共享核心协议 + 平台专属能力 + 统一日志/回放/RPA authoring toolchain
```

共享的是：

- session
- observation/action/event log
- artifact format
- Robot Framework library
- agent-authored RPA toolchain
- safety model

不强制共享的是：

- macOS/Windows 具体工具数量
- 平台 action path
- 平台诊断字段
- 平台权限模型
- 平台启动和 capture 技术

### 2.2 统一任务语义，不统一底层 API

可以统一的语义：

```text
observe
act
verify
wait
extract
record
author_rpa
```

不应该统一的底层：

```text
AXUIElementPerformAction
IUIAutomationInvokePattern
PostMessage
SLEventPostToPid
ScreenCaptureKit
Windows Graphics Capture
```

上层事件可以统一成：

```json
{
  "action": "click",
  "target": {"kind": "element", "id": "e12"},
  "dispatch": {"mode": "background", "path": "uia.invoke"},
  "outcome": {"effect": "confirmed", "verified": true}
}
```

但 `dispatch.path` 应该允许平台自由表达：

```text
macos.ax.press
macos.skylight.pid_click
windows.uia.invoke
windows.win32.post_message
windows.send_input.foreground_mouse
```

### 2.3 日志是一等公民

日志不是 debug 附件，而是核心资产。

日志要同时服务：

- 人类审计
- agent 复盘
- 失败定位
- 轨迹可视化
- Agent 编写/调试 Robot task 的执行证据
- 回归测试
- 安全合规

所以每个操作必须记录：

- 前置观察
- 输入参数
- resolved target
- dispatch path
- 权限/焦点/坐标转换
- 截图和 UI tree 证据
- 返回结果
- action 后观察
- assertion/verify 结果
- agent 的决策理由

### 2.4 Agent 编写 RPA，不录制鼠标坐标

王炸功能的价值不在于把每一步坐标照抄成 Robot 关键字，而是让 agent 像写代码一样把业务目标实现为：

- 可参数化输入
- 可验证前置条件
- 稳定的 selectors / element queries
- fallback ladder
- 明确输出
- 错误恢复
- 可读 Robot task

Agent 负责语义提炼和源码修改；canonical events、UI tree 和 screenshots 是调试证据，ADH validator/runner 提供确定性反馈但不生成业务代码。

### 2.5 Agent 以 Python 编排，平台动作仍逐步受控

Windows 默认不要求 CLI/MCP 平铺调用 `click`、`scroll`、`type_text` 等孤立动作。Agent 提交 trusted Python cell，在预置的 `computer` 对象上组合动作：

```python
window = computer.get_window(app="Settings")
for _ in range(8):
    computer.scroll(window, dy=720)
computer.observe(window)
```

这样减少 agent ↔ MCP 往返，并让循环、条件、变量天然可表达。它不意味着把任意 Python 放进 daemon，也不意味着一次 cell 是原子事务。每个 `computer.*` 调用仍单独经过 target validation、allow/deny policy、dispatch、verification 和 event log。

Windows code-first 详细 contract 见：

```text
agent-computer-use-windows-python-execution-design.md
```

## 3. 总体架构

```text
┌──────────────────────────────────────────────────────────────┐
│                         Agent / User                          │
│       Codex / Claude Code / Cursor / MCP / Shell / Robot       │
└──────────────────────────────┬───────────────────────────────┘
                               │
┌──────────────────────────────▼───────────────────────────────┐
│                    Equal Entry Adapters                       │
│ CLI: adh python               │ MCP: session/run/reset/close    │
│ Robot: ADHLibrary             │ no adapter calls another       │
└───────────────┬───────────────┴───────────────┬───────────────┘
                │ code cells                    │ semantic calls
┌───────────────▼────────────────────┐           │
│       Python Execution Service     │           │
│ trusted worker / runtime / session │           │
│ timeout / result serialization     │           │
└───────────────┬────────────────────┘           │
                └───────────────┬────────────────┘
                                ▼
┌──────────────────────────────────────────────────────────────┐
│                  Shared Computer SDK                         │
│ WindowRef / Observation / ElementRef / ActionResult            │
└──────────────────────────────┬───────────────────────────────┘
                               │
┌──────────────────────────────▼───────────────────────────────┐
│                        Session Daemon                         │
│  state cache / event log / artifacts / permissions / locks     │
└──────────────┬───────────────┬───────────────┬────────────────┘
               │               │               │
┌──────────────▼──────┐ ┌──────▼────────┐ ┌────▼────────────────┐
│ Platform Backend    │ │ Agent RPA Coding Toolchain            │
│ macOS / Windows     │ │ validate/run/package + Robot library   │
└──────────────┬──────┘ └──────────────────────┬────────────────┘
               │                               │
┌──────────────▼───────────────────────────────▼────────────────┐
│                         Log Store                              │
│ JSONL events / screenshots / trees / videos / generated files   │
└───────────────────────────────────────────────────────────────┘
```

确定进程模型：

```text
adh                    # cross-platform CLI adapter
adh mcp                # MCP adapter, same package and execution service
ADH.app                # macOS signed app-agent, owns TCC permissions
adh-python-worker.exe  # Windows trusted agent-code worker
adhd.exe               # Windows user-session daemon
adh-windows-driver.exe # Windows native driver
adh-robot-lib          # Robot Framework Python library
```

### 3.1 macOS 总体架构

macOS 版本采用稳定签名的 `ADH.app` 作为唯一桌面权限主体。所有会触发 TCC 的能力都在 `ADH.app` 内执行；`adh` CLI、MCP server、Robot library 和 RPA runner 都通过本地 IPC 调用 `ADH.app`。

详细架构、`.app` 边界、macOS 工具表、action path、诊断字段、权限模型、启动和 capture 技术见：

```text
agent-computer-use-macos-platform-design.md
```

### 3.2 Windows 总体架构

Windows 版本采用对等入口 adapter + 共享 Python Execution Service + 用户会话 daemon + native driver 模型。CLI 的 `adh python` 和 MCP 的 `run_python` 都调用同一个 execution service，并使用同一个 trusted、可终止的 `adh-python-worker.exe`；两者不互相启动、调用或解析对方。worker 是生命周期/故障隔离边界，不是 Python 安全沙箱。Robot library 直接复用 `adh.sdk.Computer`，不进入 cell worker。所有 `computer.*` 路径最终通过 named pipe 进入 `adhd.exe`，由 daemon 统一执行 policy、session 和日志，再调度 `adh-windows-driver.exe` 执行 UIA、HWND、WGC、PostMessage、SendInput 等平台动作。CLI 不公开 `click`、`observe` 等单动作子命令。

Windows 平台能力总览、runtime 分层、dispatch contract、dev/release 落地分别见：

```text
agent-computer-use-windows-platform-design.md
agent-computer-use-windows-python-execution-design.md
agent-computer-use-python-runtime-packaging-design.md
agent-computer-use-windows-runtime-design.md
agent-computer-use-windows-dispatch-design.md
agent-computer-use-windows-dev-release-design.md
```

### 3.3 仓库结构

ADH 仓库按“共享控制面 + 平台原生能力 + 生成/发布工具”分层。macOS 和 Windows 可以复用协议、日志、session、MCP、Robot/RPA，但不能把平台 driver 逻辑混在同一层。

本文件只维护概念层目录，不复制 crate/file 级布局：

```text
agent-desktop-harness/
  pyproject.toml
  bin/
    adh                         # Python CLI launcher

  adh/                          # shared control plane
    cli/                        # code-first CLI and diagnostics
    core/                       # platform-neutral DTO/policy
    session/                    # events, snapshots, artifacts
    sdk/                        # canonical Computer SDK
    python_runtime/             # trusted cell execution service
    mcp/                        # MCP adapter
    robot/                      # direct Computer SDK keyword adapter
    rpa/                        # neutral scaffold, validator, runner/package tools
    platforms/                  # thin platform IPC selection

  native/
    macos/                      # Swift ADH.app backend
    windows/                    # Rust daemon/driver/protocol workspace

  tests/
    unit/
    contract/
    smoke/
      cases.yaml                # canonical machine-readable registry

  scripts/
    dev/
    release/

  packaging/
    python-runtime.lock.json
    python-base-requirements.lock
    homebrew/
    npm/
    windows/

  docs/
    design/
```

`native/windows`、Windows protocol registry 和 Python runtime 的 crate/file 级布局，以 `agent-computer-use-windows-runtime-design.md` 为唯一事实源；Python worker 的 execution contract 以 `agent-computer-use-windows-python-execution-design.md` 为事实源。本文件只描述模块职责。

边界规则：

- `adh/platforms/*` 只做平台选择和 IPC client，不直接调用 AX、ScreenCaptureKit、UIA、SendInput 等敏感 API。
- `adh/sdk` 定义 CLI、MCP execution service、Robot 和 worker bindings 共享的语义方法与 DTO；`adh/python_runtime` 为 CLI/MCP 提供同一个 trusted cell execution service。普通 Python 可直接使用 OS 能力；只有 `computer.*` 路径进入 ADH 桌面 policy/log。
- `adh/core`、`adh/session`、`adh/mcp`、`adh/rpa`、`adh/robot` 必须平台无关，所有平台差异通过 protocol DTO、action path 和 artifact 字段表达。
- `native/macos` 和 `native/windows` 可以完全不同，不追求相同目录名或相同 class 命名，只需要遵守共享 IPC protocol 和 event schema。
- smoke case 放在共享 Python 层，但 case 内的平台差异通过 fixture/capability profile 表达，不把 macOS/Windows 判断散落在 CLI 命令里。
- release scaffold、签名、公证、安装脚本放在 `scripts/` 和 `packaging/`，不进入 runtime package 的 import path。

MVP 允许短期存在 `adh/native/macos/adh_macos_smoke.swift` 这样的单文件验证程序，但它只能作为 M0 smoke 代码。进入 M1 时必须迁移到 `native/macos/Sources/*`，并把 TCC-sensitive API 移出 Python 子进程，放回 `ADH Dev.app` / `ADH.app`。

## 4. 技术栈定稿

### 4.1 顶层 CLI / MCP / RPA toolchain

顶层 CLI / MCP / RPA validator/runner 采用 Python + Typer：

- Robot Framework library 原生 Python 最方便。
- RPA validation、Robot runner、日志分析和 deterministic package 都适合 Python。
- `pipx install agent-desktop-harness` / `uv tool install agent-desktop-harness` 只作为 non-hermetic SDK/开发工具渠道；未 stage ADH embedded runtime 时不启用 agent execution。
- Windows ZIP/npm/MSI 与 macOS ADH.app/DMG/Cask 正式渠道打包 pinned `python-build-standalone` CPython runtime。
- 第一条产品版本线固定 `>=3.12,<3.13`；具体 patch version 由每个 release manifest 锁定。

技术栈：

```text
Python >=3.12,<3.13
Typer
pydantic v2
sqlite
jinja2 for templates
robotframework
jsonschema
rich
```

Python runtime 来源、trusted 执行边界、固定 package environment、跨渠道目录、SBOM 和更新策略见：

```text
agent-computer-use-python-runtime-packaging-design.md
```

### 4.2 macOS backend

macOS backend 采用 Swift，编译进 `ADH.app`。

macOS backend 需要：

- AX tree walk
- AX actions
- AX set value
- ScreenCaptureKit / CGWindow capture
- CGEvent.postToPid
- SkyLight route for advanced targeted input
- TCC permission check
- bundle id launch
- frontmost / cursor / Space monitor

确定实现：

```text
Swift ADH.app backend + Python CLI wrapper
```

### 4.2.1 macOS 开发实践

macOS 开发环境使用同一个 `adh` CLI，不创建第二个 CLI。开发模式由 `adh dev ...` 子命令选择，连接独立的 `ADH Dev.app`：

```bash
adh dev build-macos
adh dev install-macos
adh dev grant
adh dev doctor
adh dev run_python --code 'window = computer.get_window(app="TextEdit"); emit(computer.observe(window))'
adh dev run_python --file tests/smoke/scripts/macos_textedit.py
```

开发版和正式版使用不同 bundle id、display name 和 socket，但共享平台数据根目录约定；开发/正式身份通过 manifest 和 session metadata 区分。详细开发身份、Xcode/LLDB、日志、fixture/replay、smoke test 设计见：

```text
agent-computer-use-macos-platform-design.md
```

### 4.3 Windows backend

Windows backend 采用 Rust，产物为 `adhd.exe` 和 `adh-windows-driver.exe`。Rust workspace 位于 `native/windows`，通过 `windows` crate 调用 Win32、COM、UIA、WGC、DWM 和 token APIs。

`adh-python-worker.exe` 不属于 Windows backend；它是 Python control plane 的 trusted 执行产物。它可以使用完整 Python/OS 能力；通过 `computer.*` 发出的桌面动作走 daemon capability pipe。若普通 Python 直接调用 `ctypes`/subprocess 等绕过 SDK，ADH 不承诺 action log、policy 或 RPA 证据完整。

Windows backend 需要：

- UIA/MSAA tree
- UIA patterns
- HWND/window enumeration
- DWM/PrintWindow/WGC capture
- PostMessage background input
- SendInput foreground input
- UWP/AUMID launch
- UIAccess/UIPI diagnostics
- DPI and multi-monitor coordinate mapping
- P2 CDP backend, outside desktop core

确定实现：

```text
Rust workspace backend
  crates/adh-protocol
  crates/adh-daemon
  crates/adh-windows-driver
  crates/adh-windows-bindings
```

### 4.4 P2: Optional CDP backend

CDP backend 明确标记为 P2，不进入第一阶段核心目标，也不属于 desktop core。

第一版先不关注 browser，不做 Web detector，不把 Electron/WebView2/CEF/Tauri 作为重点路径。原因是本项目当前最重要的闭环是：

```text
desktop AX/UIA execution
  + complete operation log
  + Robot Framework library
  + agent-authored and tested reusable RPA task
```

P2 再考虑把 CDP 做成可选 plugin：

```text
adh-cdp-plugin
```

P2 plugin 可以提供 CDP websocket daemon、raw `cdp(method, params)`、`js(...)`、download/upload 能力。但它不应进入 desktop core，也不应影响 M0-M4 的交付优先级。

## 5. CLI 设计

### 5.1 基础命令

```bash
adh doctor
adh doctor --json
adh grant                 # macOS: interactive permission onboarding
adh grant --status --json # macOS: inspect TCC/runtime permission state
adh serve
adh stop
adh status
adh version
adh list-tools
adh describe <tool>
adh install agent --client codex|claude
adh install mcp --client codex|claude
adh mcp status --client codex
adh artifact get <artifact-id>
adh artifact export <artifact-id> --output <path> [--force]
adh python                              # persistent trusted REPL
adh python --file workflow.py
adh python --code "computer.list_windows()"
adh python --session s_001 --file workflow.py
```

`adh python` 是 CLI 的核心 code-first trusted Python 入口，不只是开发/debug 命令：

- 无参数时启动持久 REPL，globals 在 REPL 生命周期内保留。
- `--code` 执行一个 trusted cell，执行完退出。
- `--file` 按同一 trusted cell contract 执行文件。
- import、文件、网络、subprocess、ctypes 等能力由 agent host/OS 权限决定，ADH 不做 Python sandbox。
- `--session` 连接已有统一 ADH session；该 session 最多一个 worker，Python globals、desktop state、event 和 artifact 共用同一个 `session_id`。
- CLI adapter 调用 `PythonExecutionService.execute_cell()`；不得启动 MCP server 或走 `tools/call`。

所有 `adh python`、MCP 和发布版 Robot/RPA execution 都只使用 ADH 自带的固定 Python/runtime environment。开发者可以在 host Python 中 import `adh.sdk` 做 SDK 单元测试，但该环境不能作为 agent execution worker，也不能广告 `run_python` capability。

### 5.2 桌面能力只通过 Python API 暴露

CLI 不提供 `adh observe`、`adh click`、`adh type-text`、`adh scroll`、`adh screenshot`、`adh apps list` 等单动作命令，也不为开发模式维护第二套 `adh dev <action>` 命令。观察、目标选择、截图和动作统一通过 `adh python` 中的 `computer.*` API 组合：

```bash
adh python --code 'windows = computer.list_windows(); emit(windows)'
adh python --file workflows/invoice.py
adh dev run_python --file tests/smoke/scripts/S1-03.py
```

```python
window = computer.get_window(app="Notepad")
state = computer.observe(window, include_screenshot=True, include_tree=True)
editor = state.element(12)
computer.click(window, element=editor)
computer.type_text(window, "hello", element=editor)
emit(computer.observe(window))
```

正式与开发 CLI 都进入同一个 `PythonExecutionService`。`adh dev run_python` 只改变开发 runtime/daemon identity 和诊断级别，不改变 Computer SDK contract。开发者若要查看 dispatch 细节，应读取 canonical event log 或运行 Python 诊断脚本，不新增动作子命令。

public 坐标统一为当前窗口截图的实际图像像素、窗口左上角为原点；DPI logical/physical screen coordinates 只作为 metadata 和 driver 内部转换信息。`Observation`、`ElementRef`、`ActionResult` 的唯一 DTO 定义见 `docs/reference/computer-sdk-api.md`。

### 5.3 非桌面运维与诊断命令

`doctor`、安装、daemon lifecycle、session/artifact 查询、smoke registry runner 和 RPA 命令仍可作为 CLI 子命令，因为它们不是孤立的桌面动作。任何实际桌面操作必须来自 Python cell 或 Robot keyword。

### 5.4 RPA 命令

```bash
adh rpa init --out tasks/invoice --name submit_invoice
# Agent edits tasks/invoice/task.robot and supporting files.
adh rpa validate tasks/invoice
adh rpa run tasks/invoice/task.robot --vars input.json
adh rpa package tasks/invoice --out dist/invoice-task.zip
```

## 6. MCP 设计

MCP server 采用 Python code-first 工具面，不和 CLI 一一对应。完整渐进式披露和 Windows worker contract 见：

```text
agent-computer-use-progressive-disclosure-design.md
agent-computer-use-windows-python-execution-design.md
```

MCP public tools 固定为：

```text
start_session
run_python
reset_python
close_session
```

MCP adapter 把 `run_python` 映射到和 `adh python` 完全相同的 `PythonExecutionService.execute_cell()`。`start_session` 创建统一 `session_id`，`close_session` 显式释放；每个 session 最多一个 worker，同一 session 同时只接受一个 cell，busy 时返回 `session_busy`，不排队。worker 预置 `computer`、`session` 和 `emit`，不要求 import。MCP 不启动 CLI subprocess，CLI 也不连接 MCP server。

```python
window = computer.get_window(app="Notepad")
state = computer.observe(window)
computer.click(window, element=state.element(3))
computer.type_text(window, "hello", element=state.element(3))
computer.observe(window)
```

`reset_python` 只重建指定 idle session 的 worker、清空 globals，不回滚桌面副作用，也不清空 event log。`close_session` 只关闭 idle session；若仍有 running cell，返回 `session_busy`。v1 不提供用户 cancellation。普通任务不应频繁 reset。

CLI 与 MCP 的等价关系：

```text
adh python --code <code>     ≈ MCP run_python(code=<code>)
adh python REPL reset        ≈ MCP reset_python()
adh python session start     ≈ MCP start_session()
adh python session close     ≈ MCP close_session()
```

等价只表示它们共享 execution contract，不表示输出 transport 相同：CLI 使用 stdout/stderr/exit code，MCP 只使用 compact content blocks。两种 adapter 在 transport 层完成各自序列化。

MCP 默认不广告孤立的 `list_apps` / `observe` / `click` / `scroll` 等工具。若迁移期保留 legacy profile，它必须非默认、标记 deprecated，且入口 skill 不教授。

`computer.observe` 按 `include_screenshot/include_tree/include_actions` 实际采集 screenshot、tree、metadata、coordinate mapping 和 secondary actions；未请求的数据不采集、不落盘。中间 observation 默认不返回模型，只有显式 `emit(...)` 决定哪些已采集内容进入模型上下文；最后 expression 的值被丢弃。

MCP 返回应尽量结构化：

```json
{
  "content": [
    {"type": "text", "text": "{\"status\":\"ok\",\"emitted\":[{\"type\":\"json\",\"value\":{\"snapshot_id\":\"snap_12\"}}],\"completed_action_count\":3}"},
    {"type": "image", "data": "...", "mimeType": "image/png",
     "_meta": {"adh/artifactId": "artifact_12", "adh/snapshotId": "snap_12"}}
  ]
}
```

MCP transport 每次最多内联最后一个非 redacted screenshot，且不把 base64 复制到 JSON text content。CLI transport 不内联图片；调用宿主使用 daemon-issued artifact id 通过 `adh artifact get/export` 消费同一文件。`export` 在 CLI host 进程内原子复制、默认拒绝覆盖并返回 SHA-256，禁止把 artifact id 当作路径或直接猜测 data-root 布局。

Python code-first 默认提供 trusted Python，普通 Python 权限由 agent host/OS 决定；只有 `computer.*` 桌面动作进入 ADH 的 policy、dispatch、verification 和 event log。v1 policy 只允许或拒绝，不提供 ADH approval 流程。平台 dispatch 路径由 driver 自动选择并写入 canonical event log，不暴露 `path_hint`；`Observation.actions` 只包含 canonical `SecondaryAction(id, label)`。

平台细节记录在：

```json
{
  "platform": {
    "os": "windows",
    "path": "windows.uia.invoke",
    "hwnd": 123456,
    "control_type": "ControlType.Button"
  }
}
```

## 7. 日志系统设计

### 7.1 日志目录结构

```text
<ADH_DATA_ROOT>/
  sessions/
    2026-07-03T10-20-33Z_invoice_task/
      manifest.json
      events.jsonl
      timeline.md
      artifacts/
        snap_0001.png
        snap_0001.tree.json
        snap_0001.tree.md
        evt_0004.before.png
        evt_0004.after.png
      rpa/
        draft.robot
        variables.schema.json
        library.py
      report/
        index.html
```

### 7.2 canonical event schema

event envelope、action child event、Python cell event、policy denial、timeout、Robot event 和 artifact reference 的规范定义集中在 `docs/reference/event-log-api.md`。本设计不再复制字段级 schema。

事件 schema 不维护独立版本；每条 event 携带 `adh_version` 与 `runtime_id`，并随 ADH 整体发布。Agent 和 RPA diagnostics 只能把该 reference 定义的 canonical event 作为执行证据，不能解析 CLI 文本、私有 debug log 或旧的临时 event 结构来判断动作是否发生。

Python cell source 可能包含业务数据或秘密。默认事件只保存 source hash、redacted AST summary 和 source-span 映射；完整 source 若保存，必须进入受 retention/redaction policy 管理的私有 artifact。Agent 调试 RPA 时以 child action event 为执行事实，source/control context 只提供定位与解释线索。

### 7.3 dispatch path vocabulary

macOS 示例：

```text
macos.ax.press
macos.ax.set_value
macos.cg_event.post_to_pid
macos.skylight.post_to_pid
macos.screencapturekit.window
macos.foreground_assist
macos.hid.global
macos.cdp.p2
```

Windows 示例：

```text
windows.uia.invoke
windows.uia.value_pattern
windows.uia.scroll_pattern
windows.win32.post_message
windows.win32.synthetic_pointer
windows.send_input.foreground_mouse
windows.send_input.foreground_keyboard
windows.send_input.foreground_wheel
windows.wgc.window
windows.wgc.display
windows.print_window
windows.cdp.p2
```

### 7.4 安全审计字段

每个 action 必须记录：

```json
{
  "safety": {
    "foreground_before": "...",
    "foreground_after": "...",
    "foreground_changed": false,
    "cursor_before": {"x": 10, "y": 10},
    "cursor_after": {"x": 10, "y": 10},
    "cursor_moved": false,
    "used_global_input": false,
    "used_clipboard": true,
    "restored_clipboard": true,
    "sensitive_field": false,
    "risk": "normal"
  }
}
```

这个设计能支持后续回答：

- 哪一步抢了焦点？
- 哪一步移动了真实鼠标？
- 哪一步用了 clipboard？
- 哪一步可能触达密码字段？
- 哪一步被 policy 或 OS permission 拒绝？

## 8. Robot Framework 集成

Robot library 直接复用 `adh.sdk.Computer`，不经过 Python cell worker：

```text
ADH fixed Robot runner → ADHLibrary → Computer SDK → daemon → platform backend
```

`adh rpa run` 必须调用 ADH 自带的固定 Python/Robot environment，不使用 PATH 上的 `robot`。Computer SDK 动作异常映射为 Robot keyword failure；task 可用 Robot 原生 TRY/EXCEPT 显式恢复。

```bash
adh rpa run tasks/invoice.robot --vars input.json
```

关键字、参数、返回值、错误和 session contract 的唯一规范见 `docs/reference/robot-library-api.md`；Robot listener 的 event contract 见 `docs/reference/event-log-api.md`。本设计不复制 keyword inventory。

## 9. Agent-authored RPA 设计

RPA 源码由 agent 像 coding agent 一样直接编写、运行、调试和维护。ADH 不从 session log 自动生成业务流程代码，也不自动推断变量、循环、分支或恢复策略。规范性设计见 `agent-computer-use-rpa-authoring-design.md`。

### 9.1 开发循环

```text
agent 探索真实 app/web
  → agent 创建并编辑 Robot/Python source
  → adh rpa validate
  → adh rpa run
  → Robot report + canonical events + artifacts
  → agent 阅读失败证据、观察当前状态并修改源码
  → rerun/regression
  → adh rpa package
```

canonical event log、screenshots 和 UI tree 是 agent 的调试与审计证据，不是 generator 的输入语言。Agent 必须以真实 action events、selector resolution、verification 和 `partial_effects` 判断失败状态；不得从 CLI 文本或 private driver trace 推断执行事实。

### 9.2 Workspace 与输出

```text
tasks/invoice/
  task.robot
  resources.robot
  variables.schema.json
  defaults.yaml
  library.py
  README.md
  testdata/
    happy-path.json
```

Agent 可以直接创建 workspace，也可以使用不含业务步骤的空白 scaffold：

```bash
adh rpa init --out tasks/invoice --name submit_invoice
```

`init` 不读取 session，不生成 click/type，不声称理解业务。`resources.robot` 和 `library.py` 只有在 task 确实需要共享 keyword 或数据处理逻辑时才创建。

### 9.3 Agent 编写规则

Agent 负责：

- 业务 task、keyword 和文档命名；
- 参数、variables schema 和输入输出；
- `FOR`、`IF`、`TRY/EXCEPT`、等待、断言、bounded retry 和幂等策略；
- stable selector、目标歧义处理和 coordinate contract；
- happy path、业务校验失败和 partial-effects recovery 测试；
- consequential step 的 host confirmation boundary。

可复用 source 不得包含 `element_index`、`snapshot_id`、一次性 element token、依赖当前排列的 nth item/Tab 次数或未标注的屏幕绝对坐标。运行时由 selector resolver 将 agent 编写的稳定 selector 解析为当前 observation 的 `ElementRef`。

Robot 负责业务编排；agent 编写的 Python helper 可以处理 Excel/CSV/PDF、纯计算和数据转换，但所有桌面副作用必须经过 `ADHLibrary`/Computer SDK。

### 9.4 工具链职责

ADH 只提供确定性的 coding harness：

```text
adh rpa init       # optional neutral scaffold
adh rpa validate   # parse/lint/schema/security checks; never rewrites source
adh rpa run        # fixed Robot runner
adh rpa package    # deterministic reviewed-source package
```

不提供 `adh rpa draft --session`、`adh rpa refine` 或自动 `explain`。Agent 通过正常文件编辑和 validate/run 调试循环完成这些工作。

validator 至少检查：

- Robot syntax、keyword signature、library/resource imports；
- variables schema；
- no persistent `element_index` / `snapshot_id`；
- no unannotated absolute coordinate；
- secret 不在 source/defaults/test output；
- required permissions 和 consequential action declaration；
- output/artifact path scope；
- fixed ADH/Robot runtime identity。

validator 只报告和拒绝问题，不替 agent 改写业务代码。

### 9.5 调试证据

一次 RPA failure 必须给 agent：

- Robot source location 和 keyword；
- stable ADH error code/recovery；
- Robot keyword → child action event chain；
- completed actions 与 `partial_effects`；
- failure observation/tree/screenshot；
- actual action path、fallback、verification 和 cleanup result。

Agent 根据这些证据观察当前真实状态、修改源码并运行相关 case。RPA task 不是事务，存在 partial effects 时不得从头盲目重跑。

### 9.6 真实网页

真实网页 RPA 同样由 agent 编写。网页内容需要 visible browser + DOM/accessibility semantic backend；浏览器 chrome 和 Windows file dialog 仍走 desktop backend。若 M4 宣称支持“本地文件 → 真实网页表单”，DOM/CDP capability 必须进入对应 RPA milestone，而不能只是无关的 P2 convenience plugin。

## 10. 双平台策略

### 10.1 共享层必须稳定

两个平台都必须支持：

```text
session
event log
artifact store
Robot library
agent-authored RPA toolchain
doctor
permissions report
```

两个平台不必支持同一批 action path。

### 10.2 macOS backend 设计

macOS 端采用 `ADH.app` 作为稳定权限主体，CLI 只做入口和 IPC client。AX、ScreenCaptureKit、定向输入、开发调试 practice、授权诊断和总体架构图见：

```text
agent-computer-use-macos-platform-design.md
```

### 10.3 Windows backend 设计

Windows 端采用 Python code-first agent frontend + native driver/UIA backend。worker、CLI 和 Robot adapters 共享 SDK/DTO，并通过 daemon 共享 session、snapshot、artifact 和日志协议。UIA、HWND、WGC、SendInput、总体架构图和平台限制见平台总览；Python cell、runtime 源码分层、background-first dispatch、silent-drop、dev/release gate 分别见 Windows 专属分层文档：

```text
agent-computer-use-windows-platform-design.md
agent-computer-use-windows-python-execution-design.md
agent-computer-use-windows-runtime-design.md
agent-computer-use-windows-dispatch-design.md
agent-computer-use-windows-dev-release-design.md
```

### 10.4 平台能力如何暴露给 agent

CLI 与 MCP 是对等 agent 入口：CLI 通过 `adh python`，MCP 通过 `start_session` / `run_python` / `reset_python` / `close_session`，共同复用 Python Execution Service；稳定桌面语义作为预置 `computer` 对象的方法披露。CLI 不保留单动作 convenience/debug 命令。skill 先教 code-first 基本循环，再渐进披露高级平台能力。具体方法语义、observe 截断和 artifact 搜索机制见：

```text
agent-computer-use-progressive-disclosure-design.md
agent-computer-use-element-index-system-design.md
```

## 11. 权限与安全

### 11.1 风险等级

```text
read_only
local_write
desktop_write
external_effect
credential_sensitive
destructive
foreground_takeover
global_input
```

默认策略：

- read-only 不询问。
- desktop_write 按会话授权。
- external_effect 必须询问。
- credential_sensitive 默认拒绝。
- foreground_takeover 必须经过 policy gate，并记录 fallback reason、foreground_before/after 和最终 action_path。
- global_input 必须经过 policy gate，并记录输入目标、前台状态和真实 action_path。

### 11.2 敏感目标 denylist

默认 denylist：

```text
password managers
keychain / credential manager
banking apps
security prompts
system permission dialogs
MFA prompts
agent host security/modal dialogs
```

### 11.3 Clipboard 策略

输入中文/长文本常需要 clipboard fallback。必须记录：

- clipboard before hash
- write value redacted/hashed
- paste action
- restore success

敏感文本不写明文日志。

## 12. 运行模式

### 12.1 Auto Mode

默认。

目标：

- 优先使用不改变用户前台状态的 background / semantic / HWND path。
- background 不可用、疑似 no-op 或验证失败时，自动升级到 foreground rung。
- foreground swap 必须验证成功，失败则 abort，不发送输入。
- 每个动作都把真实 `action_path`、fallback 过程和 foreground 状态写入 event log；v1 public result 不直接返回这些字段。

这不是无痕 background contract。Windows 实践中覆盖率优先，允许 foreground fallback，但必须可审计、可解释、可复盘。

### 12.2 Background-only Mode

该模式是完整 dispatch contract 的后续能力；Windows first-usable alpha 将 `delivery="background"` 标记为 unavailable，不把本节作为 M2 ready 条件。

显式请求：

```text
--delivery background
```

目标：

- 不改变用户前台 app。
- 不移动真实 cursor。
- 不 raise 目标窗口。

失败时返回 `background_unavailable` 和 `fallback_available=foreground`，不自动 fallback。

### 12.3 Foreground Mode

用户或 agent 显式允许。

目标：

- 最大化覆盖率。
- 可以激活窗口、移动鼠标、SendInput/HID。

必须带 session risk marker。

### 12.4 Isolated Mode

长期最强模式。

方式：

- macOS 第二用户 / virtual display / Screen Sharing。
或者：
- Windows VM / RDP session / sandbox desktop。

在 isolated mode 中，agent 可以使用更通用的 HID 路径，因为不干扰主用户。

## 13. 配置文件

`adh.yaml`：

```yaml
session:
  default_mode: auto
  artifact_retention_days: 30
  active_snapshot_ttl_minutes: 30
  max_active_snapshots: 128

safety:
  deny_apps:
    - 1Password
    - Keychain Access
    - Credential Manager

python_execution:
  enabled: true
  trust_model: host_enforced
  default_timeout_ms: 30000
  persist_globals: true
  full_python: true
  environment_switching: false
  full_source_artifact: redacted

robot:
  default_output_dir: <ADH_DATA_ROOT>/robot-output
  library_mode: daemon

install:
  preferred_macos_channel: homebrew_cask
  stable_app_locations:
    - /Applications/ADH.app
    - ~/Applications/ADH.app

platform:
  macos:
    prefer_ax: true
    allow_global_hid: false
  windows:
    prefer_uia: true
    allow_sendinput_foreground: true
```

## 14. 发布与安装机制

发布机制的目标是让用户可以一行安装，并且安装后的权限主体稳定、可升级、可诊断。

详细发布渠道、release gate、Homebrew/npm/curl 取舍、签名公证、CI workflow、MCP/skill 安装和修复流程见：

```text
agent-computer-use-release-permission-playbook.md
../adh-release-scaffold/
../adh-release-scaffold/docs/macos-tcc-repair-runbook.md
```

主文档只保留第一版用户路径：

```bash
brew install --cask adh-dev/tap/adh
adh grant
adh doctor

npm install -g @adhq/adh
adh grant
adh doctor
```

`curl | sh` 只作为官网 convenience installer，不作为主要可信分发路径。发布包必须保证 macOS 授权主体稳定，Windows 原生二进制可独立运行，MCP server 与 CLI 共享同一套版本。

## 15. macOS 一键授权机制

macOS 的授权不能被 CLI 静默绕过。所谓“一键授权”应该定义为：

```text
一条命令启动签名 app → 触发系统授权 → 打开正确设置页 → 持续检测 → 完成后验证
```

核心命令：

```bash
adh grant
adh grant --status --json
adh grant --open accessibility
adh grant --open screen-recording
adh grant --reset-help
```

详细权限项、授权主体、onboarding UI、diagnostics JSON、失败恢复和 TCC runbook 见：

```text
agent-computer-use-macos-platform-design.md
agent-computer-use-release-permission-playbook.md
../adh-release-scaffold/docs/macos-tcc-repair-runbook.md
```

主设计结论：正式版授权主体固定为 `ADH.app`；dev build 使用独立 bundle id；`adh doctor --json` 与 `adh grant --status --json` 复用同一套权限诊断。

## 16. 项目目录建议

```text
agent-desktop-harness/
  pyproject.toml
  adh/                    # shared control plane and adapters
  native/
    macos/                 # native macOS implementation
    windows/               # native Windows implementation
  packaging/               # runtime locks and channel packaging
  tests/
    unit/
    contract/
    smoke/cases.yaml
  docs/design/
  docs/reference/
```

本节只定义概念层布局。`native/windows` 与 Python runtime 的具体文件树不得在这里维护；其唯一事实源是 `agent-computer-use-windows-runtime-design.md`。

## 17. MVP 范围

### M0: 设计验证

- CLI skeleton
- session log JSONL
- local artifact store
- `adh doctor`
- `adh grant --status --json` mock + schema
- `adh rpa init` 创建不含业务动作的空白 workspace，agent 可编写并通过 validator

### M1: macOS first usable

- signed dev `ADH.app` with stable dev bundle id
- CLI shim forwards desktop work to `ADH.app` agent
- `adh grant` onboarding for Accessibility + Screen Recording
- `adh doctor` reuses the same permission diagnostics
- list apps/windows
- get app/window state：AX tree + screenshot
- element_index / element_token
- AX click
- AX set value
- type_text via pid or AX
- click x/y with safe fallback
- Robot library basic keywords

### M2: Windows first usable

规范性阶段依赖、backlog ID、代码/测试映射与 exit gate 见 `agent-computer-use-windows-implementation-plan.md`；本节只定义 milestone scope，不维护第二套实施顺序。

- trusted persistent Python worker
- pinned python-build-standalone CPython 3.12 runtime
- shared Python Execution Service
- CLI `adh python` + MCP `start_session` / `run_python` / `reset_python` / `close_session`
- `adhd.exe` authoritative unified session/worker registry；Execution Service 仅作为 CLI/MCP 共用 facade，同一 session 不排队 cell
- 当前 Windows Computer API：`connect`、`list_apps`、`list_windows`、`get_window`、`launch_app`、`focus_window`、`observe`、`click`、`double_click`、`perform_secondary`、`type_text`、`set_value`、`press_key`、`scroll`、`drag`、`verify`
- UIA tree + requested screenshot/tree artifacts
- UIA semantic action + foreground SendInput fallback
- foreground SendInput auto fallback with auditable action path
- DPI/window coordinate mapping
- `list_apps`、Start Menu/App Paths/packaged-app native resolver 与 `observe(include_actions=True)` ready；`delivery=background` 与显式 `verify=tree|screenshot` 仍 unavailable
- PostMessage、Robot library 与 agent-authored RPA toolchain 不进入 M2 critical path

### M3: Packaging alpha

- GitHub Release draft artifacts
- npm staging package with local smoke test
- Homebrew Cask draft with sha256 validation
- macOS signing/notarization dry run
- `adh install agent --client codex|claude` 原子安装共享 skill 与所选 host 的 MCP 配置
- `adh install mcp --client codex|claude` 保留为仅配置 MCP 的兼容命令
- Windows alpha 只支持停止全部 ADH-owned processes 后完整 uninstall + reinstall，不包含 updater、原位 upgrade orchestration 或自动 rollback

### M4: Agent-authored RPA alpha

- Robot keyword parity、fixed runner 和 listener
- neutral RPA workspace scaffold
- agent 直接编写 Robot/Python、variables schema 与 testdata
- deterministic validation，不重写 agent source
- canonical Robot keyword/action event chain 与 failure evidence
- agent 根据失败证据修改代码并 rerun/regression
- deterministic package
- 若宣称真实网页 RPA ready，则纳入 visible Edge DOM/CDP semantic backend 和真实网页 conformance

### M5: Production hardening

- permission policy
- sensitive field redaction
- HTML timeline report
- release checklist and rollback docs
- Windows silent-drop matrix
- macOS SkyLight path
- isolated mode experiments

### P2: Optional CDP plugin

P2 再考虑，不进入 MVP/M4：

- CDP plugin
- WebView2 / CEF / Electron detection
- DOM selector actions
- download/upload capabilities
- network/storage capabilities

## 18. 关键风险

### 风险 1：平台后端过早追求完全统一

应对：共享日志/Robot/RPA，不共享底层 action path。

### 风险 2：Agent 把探索步骤机械抄成脆弱 RPA

应对：skill、validator 和 review gate 要求 agent 编写 semantic selector、等待和断言；禁止持久 `element_index`、`snapshot_id`、Tab 次数和未标注绝对坐标。画布等几何目标必须声明相对坐标 contract 与 verification。

### 风险 3：日志太大

应对：JSONL 分层；大 artifact 外置；截图去重；tree 压缩；retention policy。

### 风险 4：Robot task 不稳定

应对：生成后自动 validate + rerun；引入 wait/assertion；避免 stale element_index；将 element_token 只用于实时 session，不写死进 RPA。

### 风险 5：foreground/global input 不可审计

应对：允许 Windows 自动 foreground fallback，但必须由 policy gate 控制；每步记录 foreground_before/after、cursor、attempted_paths、rejected_paths、最终 action_path 和 fallback reason。前台切换失败时必须 abort，不能继续 SendInput。

### 风险 6：macOS 授权身份漂移

应对：所有敏感调用都由签名 `ADH.app` agent 执行；CLI 只做代理；npm/Homebrew/DMG 都收口到同一 bundle id；`doctor` 和 `grant` 共用同一权限诊断。

### 风险 7：发布渠道产物不一致

应对：单一版本源；tag release 同时产出 GitHub/npm/Homebrew；release gate 验证 package version、checksum、codesign、notarization、npm staging、cask sha256。

### 风险 8：Trusted Python 的副作用超出 ADH 审计范围

决策：`adh python` 与 MCP `run_python` 默认提供完整 trusted Python；文件、网络、subprocess、ctypes 等能力由 agent host/OS sandbox 决定。ADH 只审计通过 `computer.*` 发出的桌面动作，不能把普通 Python 副作用伪装成已审计。worker 保持独立，并可在 timeout/crash/host-exit 时终止，但不宣称是安全沙箱。

### 风险 9：Python cell 中途失败后盲目重试

应对：cell response 明确返回 `completed_action_count`、标准 `error`、child events 和 `partial_effects`；入口 skill 要求中途失败后先 observe，不把 cell 当成可回滚事务。动作失败默认抛异常并终止后续语句，只有 agent 显式 `try/except ADHActionError` 才继续。

## 19. 推荐的第一版命令体验

实时 agent：

```bash
brew install --cask adh-dev/tap/adh
adh grant
adh doctor
adh serve
adh python --code "window = computer.get_window(app='TextEdit'); computer.observe(window)"
adh sessions current
adh report open
```

Agent 开发 RPA：

```bash
adh rpa init --out tasks/fill_form --name fill_form
# Agent edits tasks/fill_form/task.robot.
adh rpa validate tasks/fill_form
adh rpa run tasks/fill_form/task.robot --vars examples/input.json
```

Robot：

```bash
adh rpa run tasks/fill_form/task.robot --output-dir out
```

发布：

```bash
npm install -g @adhq/adh
adh install agent --client codex --scope user
adh grant # macOS only; Windows follows doctor.next_action
adh doctor --json
```

## 20. 最终建议

这个项目的核心差异化不应该是“又一个 computer use CLI”，而应该是：

```text
Computer use execution
  + Python code-first agent orchestration
  + one-line install
  + guided macOS permission onboarding
  + complete operation log
  + Robot Framework library
  + agent-authored, debugged and reusable RPA task
```

技术上最重要的三条线：

1. **平台能力充分开放**
   - macOS 就用 AX/ScreenCaptureKit/CGEvent/SkyLight/bundle/TCC。
   - Windows 就用 UIA/HWND/PostMessage/WGC/SendInput/AUMID/UIAccess。
   - 不为跨平台一致性牺牲能力。

2. **共享资产必须统一**
   - session event schema
   - artifact store
   - Robot library
   - RPA authoring/validation/runner toolchain
   - safety policy
   - install/release channel identity
   - macOS permission diagnostics
   - Python `Computer` SDK and DTOs

3. **Agent 像写代码一样开发 RPA 是王炸闭环**
   - agent 第一次用大模型和 Python cell 探索。
   - agent 直接编写 Robot/Python source、schema 和测试。
   - ADH 提供 validate/run、完整执行证据和可重复调试环境。
   - agent 根据失败证据修改代码并回归，直到 task 通过。
   - 后续运行不再依赖大模型实时决策，成本更低、可审计、可维护。

如果只做实时操作，它会被 ClawdCursor、CUA、Open Computer Use 包围；如果把日志和 Robot task 生成闭环做好，它会变成“agent 自动化开发环境”，这才是最有价值的方向。

补充一点：如果发布和 macOS 授权体验做不好，用户第一步就会卡住。第一版应把 `brew install --cask ...` / `npm install -g ...` / `adh grant` / `adh doctor` 当成核心产品路径，而不是发版后的文档附录。

## 21. 参考链接

- Open Computer Use: https://github.com/iFurySt/open-codex-computer-use
- ClawdCursor: https://github.com/AmrDab/clawdcursor
- CUA: https://github.com/trycua/cua
- Robot Framework User Guide: https://robotframework.org/robotframework/latest/RobotFrameworkUserGuide.html
- 本地补充调研：
  - `../clawdcursor-windows-macos-diff.md`
  - `../cua-windows-macos-diff.md`
  - `../computer-use-harness/summary-comparison.md`
  - `agent-computer-use-release-permission-playbook.md`
  - `../adh-release-scaffold/`
  - `../computer-use-harness/open-codex-computer-use.md`
