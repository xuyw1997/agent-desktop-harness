# ADH 工具面与 Skill 渐进式披露设计

日期：2026-07-06

本文定义 ADH 面向 agent、CLI、skill 的能力披露策略。最终原则：

```text
MCP 面向执行，保持小而稳。
CLI 面向能力，保持完整。
Skill 面向学习，渐进披露。
日志面向复盘，完整记录真实 action_path。
```

元素索引、snapshot、selector 与日志联动的详细设计见：

```text
agent-computer-use-element-index-system-design.md
```

## 1. 设计目标

ADH 底层有大量平台能力：

- macOS: AX、ScreenCaptureKit、CGEvent、LaunchServices、TCC。
- Windows: UIA、HWND、WGC、PrintWindow、PostMessage、SendInput、UIPI。

这些能力不能全部平铺成 MCP tools。MCP tools 太多会让模型选择成本升高，也会把平台细节暴露给普通任务。ADH 采用三层披露：

```text
Layer 1: Public MCP tools
  10 个左右，跨平台，高层语义，默认给模型使用。

Layer 2: CLI expert/debug commands
  完整能力，给开发者、人类用户、高级 agent、CI 和调试使用。

Layer 3: Internal action paths
  不作为 MCP tool 暴露，作为 driver 调度、日志、RPA 生成和诊断字段存在。
```

## 2. MCP Public Tool Surface

MCP server 暴露一组小而稳定的上层工具：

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

### 2.1 工具职责

| MCP tool | 职责 | 说明 |
|---|---|---|
| `list_apps` | 列出可操作 app/window 摘要 | 不返回完整 tree |
| `launch_app` | 启动 app 并等待可观察窗口 | 比 `open` / `start` 多返回 app/window target |
| `focus_window` | 激活指定窗口 | 用于多窗口精确定位和 action 前置准备 |
| `observe` | 获取 app/window 当前状态 | 包含 screenshot、tree、metadata、坐标映射 |
| `click` | 点击元素或坐标 | driver 自动选择 action path |
| `invoke` | 调用默认动作或二级动作 | 对应 AXPress、UIA Invoke、菜单项等 |
| `type_text` | 输入文本 | 可走 set value 或键盘输入 |
| `press_key` | 按键或快捷键 | 包含 Enter、Escape、Ctrl+S、Cmd+S |
| `set_value` | 设置控件值 | 对可编辑控件做结构化赋值 |
| `scroll` | 滚动元素或区域 | 支持 dx/dy 和 direction |
| `drag` | 拖拽 | 用于 slider、drag/drop、选区 |
| `wait` | 等待状态出现或消失 | 等待元素、文本、窗口、截图变化 |
| `verify` | 验证当前状态 | 返回 pass/fail 和证据 |

### 2.2 为什么保留 app/window 目标管理工具

系统原生命令可以启动 app 或查看进程：

```text
macOS: open, ps, pgrep, osascript
Windows: start, Start-Process, Get-Process, tasklist
```

但这些命令给的是 shell / process 视角，不是 agent 需要的 app/window 视角。Chrome、Electron、多进程 Office、UWP/packaged app 都可能让 `ps` / `Get-Process` 产生大量低信号结果，占用模型上下文，而且无法稳定表达“我要操作哪一个用户可见窗口”。

ADH 因此保留：

```text
list_apps
launch_app
focus_window
```

这三个工具只返回高信号 target 摘要，例如 app id、window_id、title、bounds、frontmost、pid/process id，不返回完整 accessibility tree。它们的职责是帮助 agent 精确选择目标窗口，而不是替代 shell 做通用进程管理。

### 2.3 为什么 MCP 不单独暴露 screenshot

MCP 中 `observe` 覆盖 screenshot 能力：

```text
observe = screenshot + tree + metadata + coordinate mapping + available action summary
```

agent 做桌面任务时需要图像和结构化状态保持一致。如果把 `screenshot` 和 `observe` 拆成两个 MCP tools，模型容易多调用一次，还可能拿到不同时间点的状态。

MCP `observe` 支持轻重参数：

```json
{
  "app": "TextEdit",
  "include_screenshot": true,
  "include_tree": true,
  "include_actions": true
}
```

轻量刷新：

```json
{
  "app": "TextEdit",
  "include_screenshot": false,
  "include_tree": true,
  "include_actions": false
}
```

CLI 保留 `adh screenshot`，用于保存图片、视觉回归、benchmark、报告产物和 capture 调试。

### 2.4 MCP 不暴露的能力

以下能力不作为 public MCP tools：

```text
macos.ax.press
macos.cg_event.mouse
macos.screencapturekit.window
windows.uia.invoke
windows.send_input.mouse
windows.wgc.window
windows.print_window
driver.status
permission.repair
rpa.generate
helper.write
```

这些能力通过 CLI、reference 文档、日志字段或内部 action path 暴露。

## 3. 高级 path_hint 机制

MCP 高层工具支持高级参数 `path_hint`，但入口 skill 不讲这个参数。只有 reference 文档解释。

示例：

```json
{
  "tool": "click",
  "target": {"element_index": 3},
  "path_hint": "windows.uia.invoke"
}
```

```json
{
  "tool": "set_value",
  "target": {"element_index": 8},
  "value": "hello",
  "path_hint": "macos.ax.set_value"
}
```

`path_hint` 不是命令，driver 保留最终裁决权：

```text
path_hint 合法且 target 支持
  → 使用该 path

path_hint 合法但当前 target 不支持
  → 拒绝或降级，并解释原因

path_hint 风险超过当前 policy
  → 拒绝，并返回 required_approval 或 next_action

未传 path_hint
  → driver 自动选择最佳 path
```

每次执行后都记录真实 `action_path`：

```json
{
  "tool": "click",
  "path_hint": "windows.uia.invoke",
  "action_path": "windows.uia.invoke",
  "verified": true
}
```

如果 hint 被拒绝：

```json
{
  "tool": "click",
  "path_hint": "windows.uia.invoke",
  "action_path": null,
  "status": "rejected",
  "reason": "target_does_not_support_invoke_pattern",
  "available_paths": ["windows.send_input.mouse"]
}
```

## 4. available actions 披露

`observe` 默认返回文本 tree line 和 screenshot。元素级 action summary 不进入默认入口 skill；入口 skill 只告诉模型“先 observe，再使用 tree line 里的 element_index 调用 click/type/set_value”。高级 reference 才解释 action summary。

元素示例：

```json
{
  "element_index": 3,
  "role": "button",
  "name": "OK",
  "bounds": {"x": 100, "y": 200, "w": 80, "h": 30},
  "actions": [
    {
      "semantic": "click",
      "path": "windows.uia.invoke",
      "confidence": 0.95,
      "foreground_required": false,
      "risk": "low"
    },
    {
      "semantic": "click",
      "path": "windows.send_input.mouse",
      "confidence": 0.70,
      "foreground_required": true,
      "risk": "moves_pointer"
    }
  ]
}
```

普通 agent 不需要解析 `actions`。高级 agent 可以用 `actions` 选择 `path_hint`。

## 5. CLI 完整能力

CLI 暴露完整能力，但按命令组组织：

```text
adh observe
adh click
adh type-text
adh press-key
adh set-value
adh scroll
adh drag
adh wait
adh verify

adh screenshot
adh inspect
adh describe-actions
adh doctor
adh grant
adh install mcp

adh dev ...
adh rpa ...
adh helper ...
adh driver ...
```

CLI expert/debug 命令：

```bash
adh inspect --element-token snap_12:e3 --show-actions
adh describe-actions --element-token snap_12:e3
adh click --element-token snap_12:e3 --path-hint windows.uia.invoke
adh screenshot --app TextEdit --out shot.png
adh doctor --platform-details
adh driver status --json
adh dev replay fixtures/textedit.jsonl
```

CLI 可以披露底层 action path，因为 CLI 面向开发者、CI、高级 agent 和调试，不是默认 MCP 工具面。

## 6. Skill 渐进式披露

ADH skill 采用入口短文档 + references 深文档的结构。

```text
skills/adh/SKILL.md
skills/adh/references/basic-workflows.md
skills/adh/references/advanced-action-paths.md
skills/adh/references/platform-diagnostics.md
skills/adh/references/rpa-generation.md
skills/adh/references/development-practice.md
```

### 6.1 SKILL.md 入口内容

入口 skill 只讲：

- 什么时候使用 ADH。
- MCP 稳定上层工具面。
- 标准循环：`observe → act → verify`。
- 优先使用 `element_index`。
- 缺权限时运行 `adh grant`。
- 不讲 AX/UIA/WGC/ScreenCaptureKit。
- 不讲 `path_hint`。
- 不讲 driver internal operation。

入口 skill 示例结构：

```text
# ADH Skill

Use ADH to operate desktop apps through the stable public tool surface.

Core loop:
1. observe
2. choose an element_index
3. click/type_text/set_value/scroll/drag
4. verify

Tools:
- list_apps
- launch_app
- focus_window
- observe
- click
- invoke
- type_text
- press_key
- set_value
- scroll
- drag
- wait
- verify

For advanced action paths and platform diagnostics, read references/advanced-action-paths.md and references/platform-diagnostics.md.
```

### 6.2 basic-workflows.md

包含普通任务：

- 打开 app。
- 观察 app。
- 点击按钮。
- 输入文本。
- 保存文件。
- 等待加载。
- 验证任务完成。
- 处理权限缺失。
- `observe` 截断后，用 `rg` / `grep` / `awk` / `Select-String` 搜索 full tree artifact。

不包含平台底层 API。

### 6.3 advanced-action-paths.md

包含：

- 什么是 `action_path`。
- 什么是 `path_hint`。
- `observe.actions` 如何阅读。
- macOS action path 列表。
- Windows action path 列表。
- 何时使用 path hint。
- 何时不要覆盖 driver 自动选择。

### 6.4 platform-diagnostics.md

包含：

- macOS TCC、bundle id、签名、公证、stable app path。
- Windows integrity level、UIPI、UIAccess、named pipe ACL、WGC。
- `adh doctor --platform-details`。
- `adh grant --repair`。
- `adh driver status --json`。

### 6.5 rpa-generation.md

包含：

- 从 session log 生成 Robot task。
- 上层语义与底层 action path 如何同时进入 RPA。
- 如何把不稳定坐标路径替换成 selector。
- 如何标记平台专属步骤。

### 6.6 development-practice.md

包含：

- macOS `ADH Dev.app`。
- `adh dev ...` 工作流。
- fixture / replay。
- app-agent integration test。
- real desktop smoke test。

## 7. Agent 使用策略

默认策略：

```text
普通任务
  → 只用 MCP 稳定上层工具面

任务失败一次
  → observe include_actions=true
  → 重试上层工具

任务失败两次
  → 查看 available actions
  → 使用 path_hint

任务失败三次
  → 运行 CLI diagnostics
  → 读取 platform-diagnostics reference
```

这让模型渐进地获得更多能力，而不是一开始就被平台细节淹没。

## 8. 安全策略

MCP 高层工具执行前统一经过 policy：

```text
target resolution
permission check
risk classification
path selection
approval check
dispatch
verification
event log
```

`path_hint` 不能绕过 policy。即使 agent 指定底层路径，driver 仍然执行：

- target 是否匹配当前 observe。
- path 是否支持该 target。
- 是否需要 foreground。
- 是否会移动真实鼠标。
- 是否跨权限边界。
- 是否需要用户确认。

## 9. 日志策略

日志同时记录上层语义和底层路径：

```json
{
  "tool": "click",
  "semantic_action": "click",
  "target": {"snapshot_id": "snap_12", "element_index": "3"},
  "path_hint": null,
  "action_path": "macos.ax.press",
  "policy": {
    "risk": "low",
    "approval_required": false
  },
  "result": {
    "status": "ok",
    "verified": true
  }
}
```

RPA 生成优先使用 `semantic_action`，并把 `action_path` 作为稳定性和平台专属注释：

```text
Click Element    selector=role:button name:OK
# observed action_path: windows.uia.invoke
```

## 10. 结论

ADH 不把平台底层能力全部暴露成 MCP tools。ADH 采用：

```text
small MCP tool surface
  + complete CLI
  + skill progressive disclosure
  + internal action paths
  + full logs
```

这样同时获得：

- agent 默认稳定性
- 高级调试能力
- 平台能力上限
- 安全边界
- RPA 生成需要的底层证据
