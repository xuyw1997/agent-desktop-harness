# Agent Computer Use CLI 项目设计文档

日期：2026-07-03  
工作名：`agent-desktop-harness`，下文简称 ADH  
目标平台：macOS + Windows  
定位：给 agent 使用的 desktop computer use CLI / MCP / Robot Framework / RPA 生成平台

## 0. 背景与参考

这个项目要做的不是传统 RPA 工具，也不是单纯的 screenshot executor，而是一个面向 agent 的本地桌面自动化系统：

1. 提供常规 computer use 能力：截图、app/window 状态、键鼠、结构化 UI tree、文本输入、滚动、拖拽等。
2. 记录完整操作日志，日志不仅用于审计，也用于 agent 复盘、调试和自动生成 RPA 脚本。
3. 允许 agent 自定义函数，让 agent 在能力不足时补充 helper。
4. 能作为 Robot Framework library 使用。
5. 提供“王炸功能”：从已完成任务的轨迹日志中生成可复用 Robot Framework task，且支持灵活输入输出配置。
6. 支持 macOS + Windows，但不强制两个平台的工具完全一样；相反，允许充分发挥各平台能力。唯一硬要求是两个平台都支持自定义函数、Robot Framework 集成和 RPA 生成。
7. 提供真正可用的发布机制：用户可以通过 Homebrew / npm 等一行命令安装，并能用 `adh grant` 完成 macOS 首次授权引导。

本设计参考了以下本地调研与源码：

- `iFurySt/open-codex-computer-use`，本地 commit `8fada12`。关键启发：Codex-like CLI/MCP/plugin，默认关闭危险 global pointer fallback，状态里同时包含元素与截图。
- `AmrDab/clawdcursor`，本地 commit `ff51c5a`。关键启发：跨 OS PlatformAdapter、Windows PowerShell UIA bridge、macOS TCC/Swift helper。
- `trycua/cua`，本地 commit `73fe822`。关键启发：`get_window_state` 同时返回 tree + screenshot；action 时选择 `element_index` 或 `x,y`；`delivery_mode` 明确区分 background / foreground。
- Robot Framework 官方 User Guide 7.4.2。关键事实：Robot Framework 是 Python-based、extensible、keyword-driven，官方支持 RPA tasks；核心框架通过 libraries 与被测/被自动化系统交互；支持 Python library、dynamic library、remote library、listener、JSON output 等扩展点。

## 1. 产品定位

ADH 的一句话定位：

```text
一个让 agent 能一行安装、完成桌面授权、操作真实桌面、记录操作轨迹、补充自定义能力，并把成功经验沉淀成 Robot Framework RPA task 的跨平台 computer use CLI。
```

它面向三类使用场景：

1. **Agent 实时执行**
   - Agent 通过 CLI 或 MCP 操作用户桌面。
   - 适合 Codex、Claude Code、Cursor、OpenAI Agents SDK、LangGraph 等 agent runtime。

2. **开发/调试自动化流程**
   - 用户让 agent 完成一次任务。
   - 系统记录所有观察、动作、输入、输出、失败、重试和最终结果。
   - Agent 根据日志生成更稳定的 helper 和 Robot task。

3. **生产 RPA 运行**
   - 不再由大模型实时看图决策。
   - 直接运行生成的 `.robot` task、Python library 和参数配置。
   - 支持手动输入、环境变量、JSON/YAML 数据源和产物输出。

## 2. 设计原则

### 2.1 不做最小公分母跨平台 API

macOS 和 Windows 的差异很大：

- macOS 有 AX、TCC、ScreenCaptureKit、CGEvent/SkyLight、bundle id、Spaces。
- Windows 有 UIA/MSAA、HWND、PostMessage、SendInput、WGC、UWP/AUMID、UIAccess/UIPI。

如果强行做完全一致的工具表面，会拖低两个平台的能力。

ADH 采用：

```text
共享核心协议 + 平台专属能力 + 统一日志/回放/RPA 生成
```

共享的是：

- session
- observation/action/event log
- artifact format
- Robot Framework library
- custom helper runtime
- RPA generator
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
generate_rpa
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
windows.post_message.child_hwnd
windows.send_input.foreground
```

### 2.3 日志是一等公民

日志不是 debug 附件，而是核心资产。

日志要同时服务：

- 人类审计
- agent 复盘
- 失败定位
- 轨迹可视化
- Robot task 生成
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

### 2.4 agent 可以补能力，但不能无审计地改核心

推荐采用“受保护核心 + 可编辑 helper 工作区”的模式：

```text
core package: protected
agent workspace: editable
```

ADH 也允许 agent 写 helper，但必须有：

- helper manifest
- 版本记录
- 权限声明
- 自动测试/试运行
- 审计日志
- 可禁用/回滚
- RPA 生成时的依赖锁定

### 2.5 RPA 生成不是“录制鼠标坐标”

王炸功能的价值不在于把每一步坐标照抄成 Robot 关键字，而是把 agent 成功完成任务的过程抽象成：

- 可参数化输入
- 可验证前置条件
- 稳定的 selectors / element queries
- fallback ladder
- 明确输出
- 错误恢复
- 可读 Robot task

轨迹日志是原材料，生成器要做提炼。

## 3. 总体架构

```text
┌──────────────────────────────────────────────────────────────┐
│                         Agent / User                          │
│       Codex / Claude Code / Cursor / MCP / Shell / Robot       │
└──────────────────────────────┬───────────────────────────────┘
                               │
┌──────────────────────────────▼───────────────────────────────┐
│                         ADH CLI / MCP                         │
│  adh observe | adh act | adh run | adh helper | adh rpa ...    │
└──────────────────────────────┬───────────────────────────────┘
                               │
┌──────────────────────────────▼───────────────────────────────┐
│                        Session Daemon                         │
│  state cache / event log / artifacts / permissions / locks     │
└──────────────┬───────────────┬───────────────┬────────────────┘
               │               │               │
┌──────────────▼──────┐ ┌──────▼────────┐ ┌────▼────────────────┐
│ Platform Backend    │ │ Helper Runtime│ │ Robot/RPA Generator │
│ macOS / Windows     │ │ agent code    │ │ .robot + libraries  │
└──────────────┬──────┘ └──────┬────────┘ └────┬────────────────┘
               │               │               │
┌──────────────▼───────────────▼───────────────▼────────────────┐
│                         Log Store                              │
│ JSONL events / screenshots / trees / videos / generated files   │
└───────────────────────────────────────────────────────────────┘
```

确定进程模型：

```text
adh                    # cross-platform CLI / MCP frontend
ADH.app                # macOS signed app-agent, owns TCC permissions
adhd.exe               # Windows user-session daemon
adh-windows-driver.exe # Windows native driver
adh-helper-runner      # Python helper sandbox
adh-robot-lib          # Robot Framework Python library
```

### 3.1 macOS 总体架构

macOS 版本采用稳定签名的 `ADH.app` 作为唯一桌面权限主体。所有会触发 TCC 的能力都在 `ADH.app` 内执行；`adh` CLI、MCP server、Robot library、RPA generator 都通过本地 IPC 调用 `ADH.app`。

详细架构、`.app` 边界、macOS 工具表、action path、诊断字段、权限模型、启动和 capture 技术见：

```text
agent-computer-use-macos-platform-design.md
```

### 3.2 Windows 总体架构

Windows 版本采用用户会话 daemon + native driver 模型。`adh.exe` CLI、MCP server、Robot library、RPA generator 都通过 named pipe 调用 `adhd.exe`；`adhd.exe` 调度 `adh-windows-driver.exe` 执行 UIA、HWND、WGC、PostMessage、SendInput 等平台动作。

详细架构、进程边界、Windows 工具表、action path、诊断字段、权限模型、启动和 capture 技术见：

```text
agent-computer-use-windows-platform-design.md
```

## 4. 技术栈定稿

### 4.1 顶层 CLI / MCP / 生成器

顶层 CLI / MCP / generator 采用 Python + Typer：

- Robot Framework library 原生 Python 最方便。
- RPA 生成、日志分析、模板渲染、helper sandbox 都适合 Python。
- 可直接提供 `pipx install adh` / `uv tool install adh`。

技术栈：

```text
Python 3.12+
Typer
pydantic v2
sqlite
jinja2 for templates
robotframework
jsonschema
rich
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
adh dev observe --app TextEdit --json
adh dev screenshot --app TextEdit --out /tmp/adh-textedit.png
```

开发版和正式版使用不同 bundle id、display name、socket、logs、data directory。详细开发身份、Xcode/LLDB、日志、fixture/replay、smoke test 设计见：

```text
agent-computer-use-macos-platform-design.md
```

### 4.3 Windows backend

Windows backend 采用 C# Native AOT，产物为 `adh-windows-driver.exe`。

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
C# Native AOT backend
```

### 4.4 P2: Optional CDP backend

CDP backend 明确标记为 P2，不进入第一阶段核心目标，也不属于 desktop core。

第一版先不关注 browser，不做 Web detector，不把 Electron/WebView2/CEF/Tauri 作为重点路径。原因是本项目当前最重要的闭环是：

```text
desktop AX/UIA execution
  + complete operation log
  + agent helper runtime
  + Robot Framework library
  + successful trajectory → reusable RPA task
```

P2 再考虑把 CDP 做成可选 plugin：

```text
adh-cdp-plugin
```

P2 plugin 可以提供 CDP websocket daemon、raw `cdp(method, params)`、`js(...)`、download/upload helpers。但它不应进入 desktop core，也不应影响 M0-M4 的交付优先级。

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
adh install mcp --client codex|claude|cursor
```

### 5.2 观察命令

```bash
adh apps list
adh windows list --app "Excel"
adh launch --app "TextEdit"
adh launch --bundle-id com.apple.TextEdit
adh launch --aumid Microsoft.WindowsCalculator_8wekyb3d8bbwe!App
adh focus --window-id 5678
adh observe --app "Excel"
adh observe --pid 1234 --window-id 5678
adh screenshot --pid 1234 --window-id 5678 --out shot.png
adh tree --pid 1234 --window-id 5678 --format markdown
adh inspect --element-token e_...
```

`adh apps list` / `adh windows list` / `adh launch` / `adh focus` 属于 target management。它们返回短摘要，帮助 agent 精确选择 app/window，避免把系统进程列表直接塞进模型上下文。

建议 `observe` 返回结构：

```json
{
  "session_id": "s_20260703_001",
  "snapshot_id": "snap_12",
  "platform": "windows",
  "target": {
    "pid": 1234,
    "window_id": 5678,
    "title": "Untitled - Notepad"
  },
  "screen": {
    "coordinate_space": "window_screenshot",
    "width": 1280,
    "height": 720,
    "scale": 1.5
  },
  "elements": [
    {
      "element_index": 12,
      "element_token": "snap_12:e12",
      "role": "button",
      "name": "Save",
      "value": null,
      "bounds": {"x": 100, "y": 200, "w": 80, "h": 30},
      "source": "uia",
      "platform": {
        "control_type": "ControlType.Button",
        "automation_id": "saveButton"
      }
    }
  ],
  "artifacts": {
    "screenshot": "artifacts/snap_12.png",
    "tree": "artifacts/snap_12.tree.json"
  }
}
```

### 5.3 动作命令

```bash
adh click --element-token snap_12:e12
adh click --pid 1234 --window-id 5678 --x 320 --y 210
adh type-text --element-token snap_12:e18 --text "hello"
adh press-key --pid 1234 --window-id 5678 --key Enter
adh hotkey --pid 1234 --window-id 5678 --keys ctrl+s
adh scroll --element-token snap_12:e20 --dy 500
adh drag --pid 1234 --window-id 5678 --from 10,20 --to 300,400
adh set-value --element-token snap_12:e18 --value "hello"
adh wait --query "name=Done role=button" --timeout 10s
```

动作通用参数：

```text
--delivery background|foreground|auto-denied
--verify auto|tree|screenshot|none
--allow-risk focus|cursor|destructive|external
--log-level info|debug|trace
--dry-run
```

注意：不建议默认提供 `auto`，因为它容易偷偷 foreground。可以提供 `auto-denied`，表示自动尝试 safe ladder，但遇到 foreground 必须停下返回升级建议。

### 5.4 helper 命令

```bash
adh helper list
adh helper init
adh helper run my_helper --json '{"foo": "bar"}'
adh helper add --name fill_invoice --file agent_helpers.py
adh helper test fill_invoice
adh helper approve fill_invoice
adh helper disable fill_invoice
adh helper diff fill_invoice
```

### 5.5 RPA 命令

```bash
adh rpa draft --session s_20260703_001 --out tasks/generated/invoice.robot
adh rpa refine tasks/generated/invoice.robot --with-session s_20260703_001
adh rpa validate tasks/generated/invoice.robot
adh rpa run tasks/generated/invoice.robot --vars input.json
adh rpa package tasks/generated/invoice.robot --out dist/invoice-task.zip
adh rpa explain tasks/generated/invoice.robot
```

## 6. MCP 设计

MCP server 暴露小而稳定的上层工具面，不和 CLI 一一对应。完整渐进式披露策略见：

```text
agent-computer-use-progressive-disclosure-design.md
```

MCP public tools 固定为：

```text
list_apps
launch_app
focus_window
observe
click
invoke
type_text
press_key
set_value
scroll
drag
wait
verify
```

`list_apps`、`launch_app`、`focus_window` 是目标管理工具，保留在 MCP 顶层。原因是系统命令如 `ps`、`pgrep`、`Get-Process`、`tasklist` 面向进程，不面向用户可见 app/window；Chrome、Electron、多进程 Office 等 app 会返回大量低信号进程，反而浪费模型上下文。ADH 的目标管理工具只返回 app/window 摘要，不返回完整 tree。

`observe` 包含 screenshot、tree、metadata、coordinate mapping 和 available action summary。MCP 不单独暴露 `screenshot`；CLI 保留 `adh screenshot` 用于调试、benchmark、报告产物和视觉回归。

MCP 返回应尽量结构化：

```json
{
  "content": [
    {"type": "text", "text": "..."},
    {"type": "image", "data": "..."}
  ],
  "structuredContent": {
    "event_id": "evt_123",
    "snapshot_id": "snap_12",
    "effect": "confirmed",
    "verified": true,
    "escalation": null
  }
}
```

MCP 工具的目标不是覆盖所有平台细节，而是给 agent 稳定入口。平台细节放在日志、`observe.actions`、`path_hint` 高级参数和 CLI expert/debug 命令中。入口 skill 只讲上层工具；高级用法放进 skill references。

平台细节记录在：

```json
"platform": {
  "os": "windows",
  "path": "windows.uia.invoke",
  "hwnd": 123456,
  "control_type": "ControlType.Button"
}
```

## 7. 日志系统设计

### 7.1 日志目录结构

```text
~/.adh/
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
      helpers/
        agent_helpers.py
        helper_manifest.json
      rpa/
        draft.robot
        variables.schema.json
        library.py
      report/
        index.html
```

### 7.2 event schema

每一行 JSONL 是一个事件：

```json
{
  "event_id": "evt_000042",
  "session_id": "s_20260703_001",
  "ts": "2026-07-03T10:20:33.123Z",
  "kind": "action",
  "actor": "agent",
  "tool": "click",
  "input": {
    "target": {"element_token": "snap_12:e12"},
    "delivery": "background"
  },
  "resolved": {
    "target_kind": "element",
    "snapshot_id": "snap_12",
    "bounds": {"x": 100, "y": 200, "w": 80, "h": 30}
  },
  "dispatch": {
    "platform": "windows",
    "path": "windows.uia.invoke",
    "background_safe": true,
    "foreground_changed": false,
    "cursor_moved": false
  },
  "outcome": {
    "ok": true,
    "effect": "confirmed",
    "verified": true,
    "escalation": null
  },
  "artifacts": {
    "before_snapshot": "snap_12",
    "after_snapshot": "snap_13"
  },
  "duration_ms": 184
}
```

### 7.3 事件类型

```text
session.start
session.end
permission.check
observe
action
wait
assertion
helper.write
helper.run
helper.test
helper.approve
robot.generate
robot.validate
robot.run
artifact
error
escalation
user_approval
```

### 7.4 dispatch path vocabulary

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
windows.uia.scroll_item
windows.post_message.child_hwnd
windows.synthetic_touch
windows.synthetic_pen
windows.send_input.foreground
windows.wgc.capture
windows.print_window
windows.cdp.p2
```

### 7.5 安全审计字段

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
- 哪一步需要用户授权？

## 8. Agent 自定义函数系统

### 8.1 目标

当 agent 发现内置工具不足时，可以自己写函数。

例子：

- 某个企业 ERP 的登录后导航。
- 某个 app 的表格导出。
- 某个窗口的特殊控件解析。
- 某个 workflow 的稳定 selector。
- 某个文件格式的读取/转换。

### 8.2 目录结构

```text
~/.adh/agent-workspace/
  agent_helpers.py
  helpers/
    excel_export.py
    sap_login.py
  domain-skills/
    sap/
      invoice-entry.md
      helpers.py
    feishu/
      approval-flow.md
  tests/
    test_excel_export.py
  manifest.json
```

### 8.3 helper manifest

```json
{
  "helpers": [
    {
      "name": "fill_invoice_form",
      "module": "helpers.invoice",
      "function": "fill_invoice_form",
      "description": "Fill invoice form in internal ERP.",
      "input_schema": {
        "type": "object",
        "properties": {
          "vendor": {"type": "string"},
          "amount": {"type": "number"},
          "date": {"type": "string"}
        },
        "required": ["vendor", "amount"]
      },
      "permissions": ["desktop.read", "desktop.write", "clipboard"],
      "platforms": ["windows"],
      "status": "approved",
      "created_from_session": "s_20260703_001"
    }
  ]
}
```

### 8.4 运行模式

ADH 支持可编辑 helper，但 desktop 场景风险更高，所以不建议默认直接 `exec` 任意代码到核心进程。

推荐三档：

1. **dev mode**
   - agent 可以编辑并运行 helper。
   - 每次运行都有日志。
   - 适合本地开发。

2. **approved mode**
   - helper 必须通过 manifest 审批。
   - 只能调用声明的权限。
   - 适合日常自动化。

3. **locked mode**
   - 只运行已签名/已打包 helper。
   - 适合生产 RPA。

### 8.5 Helper API

helper 不直接碰平台底层，而是拿到一个 `ctx`：

```python
def fill_invoice_form(ctx, vendor: str, amount: float, date: str | None = None):
    win = ctx.windows.find(title_contains="Invoice")
    snap = ctx.observe(win)
    ctx.set_value(snap.find(role="input", name="Vendor"), vendor)
    ctx.set_value(snap.find(role="input", name="Amount"), str(amount))
    ctx.click(snap.find(role="button", name="Submit"))
    ctx.verify.text_visible("Submitted")
    return {"status": "submitted"}
```

`ctx` 提供：

```text
ctx.observe(...)
ctx.click(...)
ctx.type_text(...)
ctx.set_value(...)
ctx.wait(...)
ctx.verify(...)
ctx.log(...)
ctx.artifact(...)
ctx.platform.windows.*
ctx.platform.macos.*
```

### 8.6 平台专属 helper

不限制平台差异，helper 可以写：

```python
def open_windows_calculator(ctx):
    ctx.platform.windows.launch_aumid("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")
```

macOS：

```python
def open_macos_numbers(ctx):
    ctx.platform.macos.launch_bundle("com.apple.iWork.Numbers")
```

关键是日志和 RPA 生成器要能理解这些调用。

### 8.7 安全约束

helper 写入和执行必须有事件：

```text
helper.write
helper.run
helper.import
helper.permission_denied
helper.approve
helper.rollback
```

helper 不应该默认允许：

- 任意网络访问
- 任意文件删除
- 读取密码管理器
- 静默发送邮件/付款/提交
- 修改系统设置

第一版可以通过策略文件控制：

```yaml
allow:
  filesystem:
    read:
      - ~/Downloads
      - ~/Documents/adh-work
    write:
      - ~/Documents/adh-work
  desktop:
    read: true
    write: true
  network:
    allowlist:
      - internal.company.com
deny:
  apps:
    - "1Password"
    - "Keychain Access"
```

## 9. Robot Framework 集成

### 9.1 集成方式

Robot Framework 支持通过 libraries 与外部系统交互。ADH 提供一个 Python library：

```text
adh_robot/ComputerUseLibrary.py
```

Robot 使用：

```robot
*** Settings ***
Library    ADHLibrary    session_name=invoice

*** Tasks ***
Submit Invoice
    Start ADH Session
    Open App    Excel
    Observe Window    title_contains=Invoice
    Click Element    name=New Invoice    role=button
    Set Field Value    name=Vendor    value=${VENDOR}
    Set Field Value    name=Amount    value=${AMOUNT}
    Click Element    name=Submit    role=button
    Verify Text Visible    Submitted
    Stop ADH Session
```

### 9.2 Robot 关键字分层

底层关键字：

```text
Start ADH Session
Stop ADH Session
List Apps
List Windows
Observe Window
Click Element
Click Point
Type Text
Set Field Value
Press Key
Hotkey
Scroll
Drag
Wait For Element
Verify Text Visible
Capture Screenshot
Run Helper
```

平台关键字：

```text
Windows Launch AUMID
Windows Inspect HWND
Windows Invoke UIA Pattern
MacOS Launch Bundle
MacOS Check TCC
MacOS Perform AX Action
```

高阶生成关键字：

```text
Open Target App
Fill Form From Mapping
Click By Stable Selector
Export File And Wait
Read Table
Save Artifact
```

### 9.3 Robot library 实现方式

推荐 Robot library 不直接实现 UIA/AX，而是调用 ADH daemon：

```text
Robot keyword
  ↓
Python ADHLibrary
  ↓
adhd local IPC / HTTP / stdio
  ↓
platform backend
```

好处：

- Robot 运行和 agent 实时运行共用同一套日志。
- RPA 生成器产出的 `.robot` 与 CLI/MCP 行为一致。
- 平台 backend 不必加载到 Robot 进程中。

### 9.4 Remote library 可选

如果要让非 Python Robot 环境使用，可以再提供 Robot Remote Library server：

```bash
adh robot-remote --port 8270
```

但 MVP 先做 Python library 足够。

### 9.5 Listener 集成

提供 Robot listener，把 Robot 自身执行事件写回 ADH session：

```bash
robot --listener ADHListener:session_id=... tasks/invoice.robot
```

记录：

- keyword start/end
- keyword args
- failure screenshot
- ADH event id 对应关系
- output.xml/log.html/report.html 路径

## 10. RPA 生成器设计

### 10.1 输入

RPA generator 输入是一个或多个成功 session：

```bash
adh rpa draft --session s_001 --session s_002 --out tasks/invoice.robot
```

输入材料：

- `events.jsonl`
- screenshots
- UI tree snapshots
- helper code
- agent messages / reasoning summaries
- user inputs
- final artifacts
- failure/retry history

### 10.2 输出

```text
tasks/invoice.robot
tasks/invoice.variables.schema.json
tasks/invoice.defaults.yaml
tasks/invoice_library.py
tasks/README.md
tasks/testdata/sample-input.json
```

Robot task 示例：

```robot
*** Settings ***
Library    ADHLibrary
Variables  invoice.defaults.yaml

*** Tasks ***
Submit Invoice
    [Documentation]    Generated from ADH session s_20260703_001.
    Start ADH Session    name=submit_invoice
    Open Target Application    ${APP_NAME}
    Wait For Window    title_contains=${WINDOW_TITLE}
    Fill Invoice Fields    vendor=${VENDOR}    amount=${AMOUNT}    date=${DATE}
    Submit Invoice
    ${receipt}=    Wait For Receipt
    Save Output    receipt=${receipt}
    Stop ADH Session
```

### 10.3 生成流程

```text
1. Load session logs
2. Segment into phases
3. Identify stable actions
4. Collapse noisy retries
5. Infer variables
6. Infer assertions
7. Select target strategy
8. Emit Robot task
9. Emit helper library
10. Validate by dry-run / replay
11. Ask agent to refine if validation fails
```

### 10.4 从日志到 Robot 的抽象规则

原始日志：

```text
observe
click element_index=12 name="New"
observe
set_value element_index=18 name="Vendor" value="Acme Inc"
set_value element_index=19 name="Amount" value="123.45"
click element_index=25 name="Submit"
observe text "Submitted"
```

生成：

```robot
Click Element    name=New    role=button
Set Field Value    name=Vendor    value=${VENDOR}
Set Field Value    name=Amount    value=${AMOUNT}
Click Element    name=Submit    role=button
Verify Text Visible    Submitted
```

不要生成：

```robot
Click Point    341    221
Click Point    400    355
Type Text      Acme Inc
```

除非日志显示这个目标没有结构化 tree，只能走 px。

### 10.5 变量推断

生成器应把以下内容参数化：

- 用户输入的业务数据
- 文件路径
- 日期
- 金额
- 账号/租户/环境名
- 输出目录
- app name / window title
- URL

变量 schema：

```json
{
  "type": "object",
  "properties": {
    "VENDOR": {"type": "string"},
    "AMOUNT": {"type": "number"},
    "DATE": {"type": "string", "format": "date"},
    "OUTPUT_DIR": {"type": "string"}
  },
  "required": ["VENDOR", "AMOUNT"]
}
```

### 10.6 输出配置

任务必须支持：

```text
--vars input.json
--output-dir ./out
--artifact-dir ./artifacts
--env dev|staging|prod
```

Robot 层：

```robot
*** Variables ***
${OUTPUT_DIR}    ./out
${ARTIFACT_DIR}  ./artifacts
```

Python library 层：

```python
ctx.outputs.set("receipt", receipt_id)
ctx.artifacts.save_file("receipt_pdf", path)
```

### 10.7 验证生成质量

生成器输出后应自动运行：

```bash
adh rpa validate tasks/invoice.robot
```

验证包括：

- Robot syntax parse
- variables schema valid
- helper imports valid
- no stale element_index hardcoded
- no absolute screenshot coordinate unless annotated
- required permissions declared
- dry-run passes
- optional replay against app if用户允许

## 11. 双平台策略

### 11.1 共享层必须稳定

两个平台都必须支持：

```text
session
event log
artifact store
helper runtime
Robot library
RPA generator
doctor
permissions report
```

两个平台不必支持同一批 action path。

### 11.2 macOS backend 设计

macOS 端采用 `ADH.app` 作为稳定权限主体，CLI 只做入口和 IPC client。AX、ScreenCaptureKit、定向输入、开发调试 practice、授权诊断和总体架构图见：

```text
agent-computer-use-macos-platform-design.md
```

### 11.3 Windows backend 设计

Windows 端采用 native driver + UIA backend，CLI/MCP 共享同一套 session、snapshot、artifact 和日志协议。UIA、HWND、WGC、SendInput、总体架构图和平台限制见：

```text
agent-computer-use-windows-platform-design.md
```

### 11.4 平台能力如何暴露给 agent

MCP 只暴露 10 个左右上层工具；CLI 通过 skill 做渐进式披露，高级平台能力放到 reference 文档。具体工具语义、P0/P1/P2 分层、observe 截断和 artifact 搜索机制见：

```text
agent-computer-use-progressive-disclosure-design.md
agent-computer-use-element-index-system-design.md
```

## 12. 权限与安全

### 12.1 风险等级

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
- foreground_takeover 必须显式授权。
- global_input 必须显式授权。

### 12.2 敏感目标 denylist

默认 denylist：

```text
password managers
keychain / credential manager
banking apps
security prompts
system permission dialogs
MFA prompts
agent host approval dialogs
```

### 12.3 Clipboard 策略

输入中文/长文本常需要 clipboard fallback。必须记录：

- clipboard before hash
- write value redacted/hashed
- paste action
- restore success

敏感文本不写明文日志。

## 13. 运行模式

### 13.1 Background Mode

默认。

目标：

- 不改变用户前台 app。
- 不移动真实 cursor。
- 不 raise 目标窗口。

失败时返回 escalation，不偷偷 fallback。

### 13.2 Foreground Mode

用户或 agent 显式允许。

目标：

- 最大化覆盖率。
- 可以激活窗口、移动鼠标、SendInput/HID。

必须带 session risk marker。

### 13.3 Isolated Mode

长期最强模式。

方式：

- macOS 第二用户 / virtual display / Screen Sharing。
或者：
- Windows VM / RDP session / sandbox desktop。

在 isolated mode 中，agent 可以使用更通用的 HID 路径，因为不干扰主用户。

## 14. 配置文件

`adh.yaml`：

```yaml
session:
  default_mode: background
  artifact_retention_days: 30

safety:
  require_approval_for:
    - foreground_takeover
    - global_input
    - external_effect
  deny_apps:
    - 1Password
    - Keychain Access
    - Credential Manager

helpers:
  mode: approved
  workspace: ~/.adh/agent-workspace
  allow_network: false

robot:
  default_output_dir: ./robot-output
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
    allow_sendinput_foreground: false
```

## 15. 发布与安装机制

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

## 16. macOS 一键授权机制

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

## 17. 项目目录建议

```text
adh/
  pyproject.toml
  package.json
  src/adh/
    cli/
    daemon/
    mcp/
    logstore/
    helpers/
    robot/
    rpa/
    schemas/
    platform/
      base.py
      macos_client.py
      windows_client.py
  native/
    macos-driver/
    macos-app/
    windows-driver/
  packaging/
    homebrew/
      Casks/adh.rb
    npm/
      build-packages.mjs
      postinstall.mjs
    macos/
      entitlements.plist
      export-options.plist
      notarize.sh
    windows/
      sign.ps1
  scripts/
    release/
    e2e/
  skills/
    adh/SKILL.md
  robot/
    ADHLibrary.py
    ADHListener.py
  templates/
    robot_task.robot.j2
    helper_library.py.j2
  tests/
    unit/
    integration/
    fixtures/
  docs/
```

## 18. MVP 范围

### M0: 设计验证

- CLI skeleton
- session log JSONL
- local artifact store
- `adh doctor`
- `adh grant --status --json` mock + schema
- `adh rpa draft` 从手写 mock events 生成 Robot task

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
- helper runtime dev mode

### M2: Windows first usable

- list windows
- UIA tree + screenshot
- UIA Invoke/ValuePattern
- PostMessage basic click/type
- foreground SendInput explicit mode
- DPI/window coordinate mapping
- Robot library parity at shared layer

### M3: Packaging alpha

- GitHub Release draft artifacts
- npm staging package with local smoke test
- Homebrew Cask draft with sha256 validation
- macOS signing/notarization dry run
- `adh install mcp --client codex|claude|cursor`

### M4: RPA generator alpha

- session segmentation
- variable inference
- Robot task generation
- helper extraction
- validation
- rerun generated task

### M5: Production hardening

- helper approval workflow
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
- download/upload helpers
- network/storage helpers

## 19. 关键风险

### 风险 1：平台后端过早追求完全统一

应对：共享日志/Robot/helper，不共享底层 action path。

### 风险 2：自定义 helper 变成任意代码执行黑洞

应对：dev/approved/locked 三模式；manifest；权限声明；审计；测试。

### 风险 3：RPA 生成器只会录制坐标

应对：生成器必须优先使用 semantic selector；坐标只能在 tree 缺失时保留，并附带 screenshot evidence。

### 风险 4：日志太大

应对：JSONL 分层；大 artifact 外置；截图去重；tree 压缩；retention policy。

### 风险 5：Robot task 不稳定

应对：生成后自动 validate + rerun；引入 wait/assertion；避免 stale element_index；将 element_token 只用于实时 session，不写死进 RPA。

### 风险 6：foreground/global input 偷偷发生

应对：contract monitor；每步记录 frontmost/cursor；默认禁止自动 foreground。

### 风险 7：macOS 授权身份漂移

应对：所有敏感调用都由签名 `ADH.app` agent 执行；CLI 只做代理；npm/Homebrew/DMG 都收口到同一 bundle id；`doctor` 和 `grant` 共用同一权限诊断。

### 风险 8：发布渠道产物不一致

应对：单一版本源；tag release 同时产出 GitHub/npm/Homebrew；release gate 验证 package version、checksum、codesign、notarization、npm staging、cask sha256。

## 20. 推荐的第一版命令体验

实时 agent：

```bash
brew install --cask adh-dev/tap/adh
adh grant
adh doctor
adh serve
adh observe --app "TextEdit"
adh click --element-token snap_1:e3
adh type-text --text "hello"
adh sessions current
adh report open
```

写 helper：

```bash
adh helper init
adh helper run fill_form --json input.json
adh helper test fill_form
adh helper approve fill_form
```

生成 RPA：

```bash
adh rpa draft --session latest --out tasks/fill_form.robot
adh rpa validate tasks/fill_form.robot
adh rpa run tasks/fill_form.robot --vars examples/input.json
```

Robot：

```bash
robot --outputdir out tasks/fill_form.robot
```

发布：

```bash
npm install -g @adhq/adh
adh install mcp --client codex
adh grant
adh doctor --json
```

## 21. 最终建议

这个项目的核心差异化不应该是“又一个 computer use CLI”，而应该是：

```text
Computer use execution
  + one-line install
  + guided macOS permission onboarding
  + complete operation log
  + agent-extensible helper workspace
  + Robot Framework library
  + successful trajectory → reusable RPA task
```

技术上最重要的三条线：

1. **平台能力充分开放**
   - macOS 就用 AX/ScreenCaptureKit/CGEvent/SkyLight/bundle/TCC。
   - Windows 就用 UIA/HWND/PostMessage/WGC/SendInput/AUMID/UIAccess。
   - 不为跨平台一致性牺牲能力。

2. **共享资产必须统一**
   - session event schema
   - helper manifest
   - artifact store
   - Robot library
   - RPA generator
   - safety policy
   - install/release channel identity
   - macOS permission diagnostics

3. **从日志到 RPA 是王炸闭环**
   - agent 第一次用大模型探索。
   - 系统完整记录。
   - agent/生成器把探索结果固化成 Robot task。
   - 后续运行不再依赖大模型实时决策，成本更低、可审计、可维护。

如果只做实时操作，它会被 ClawdCursor、CUA、Open Computer Use 包围；如果把日志、自定义 helper 和 Robot task 生成闭环做好，它会变成“agent 自动化开发环境”，这才是最有价值的方向。

补充一点：如果发布和 macOS 授权体验做不好，用户第一步就会卡住。第一版应把 `brew install --cask ...` / `npm install -g ...` / `adh grant` / `adh doctor` 当成核心产品路径，而不是发版后的文档附录。

## 22. 参考链接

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
