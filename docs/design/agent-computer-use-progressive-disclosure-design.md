# ADH Python Code-First 渐进披露设计

状态：Windows alpha 设计定稿

适用范围：CLI、MCP、入口 skill、诊断 reference
规范性 API：`../reference/computer-sdk-api.md`

## 1. 目标

Agent 首先看到一个可组合的 Python `computer` 对象，而不是大量孤立动作。循环、条件、变量和异常处理在一个 cell 内完成，桌面动作仍逐个经过 daemon policy、dispatch、verification 和 canonical event log。

渐进披露分三层：

1. 入口层：`observe → act → observe/verify` 和 `state.element(index)`。
2. API reference：完整 `computer.*` 方法、DTO、错误和 artifact contract。
3. 平台诊断：action path、UIA/HWND/WGC、TCC、UIPI、capture 与安装身份。

平台 action path 是诊断信息，不是 public 调用参数。ADH 不提供 `path_hint`。

## 2. CLI 与 MCP 入口

CLI 是 Python code-first：

```bash
adh python
adh python --code 'emit(computer.list_apps())'
adh python --file workflows/invoice.py
adh dev run_python --file tests/smoke/scripts/S1-03.py
```

MCP 只公开：

```text
start_session
run_python
reset_python
close_session
```

CLI 和 MCP 是对等 adapter，共用 `PythonExecutionService`，不互相调用。CLI 不提供 `adh click`、`adh observe`、`adh screenshot` 等单动作命令；MCP 也不公开对应孤立 tools。开发诊断同样通过 `adh dev run_python` 或诊断脚本执行。

Robot Framework 不进入 cell worker，而是直接复用 Computer SDK，见 `../reference/robot-library-api.md`。

## 3. 默认 Agent 工作流

```python
window = computer.get_window(app="Notepad")
state = computer.observe(window, include_screenshot=True, include_tree=True)
editor = state.element(12)
computer.click(window, element=editor)
computer.type_text(window, "hello", element=editor)
emit(computer.observe(window))
```

批量操作使用普通 Python：

```python
for _ in range(8):
    computer.scroll(window, dy=720, at=(900, 650))
```

规则：

- `Observation.element(index)` 可为完整 snapshot 中的任意 index 创建延迟验证的 `ElementRef`，不要求 index 出现在 compact observation。
- 裸 `element_index` 不能直接传给 action。
- 动作失败抛 `ADHActionError`，未捕获时停止后续语句；agent 可用 `try/except` 明确继续。
- cell 失败或 timeout 可能已有 partial effects，重试前必须重新 observe。
- v1 不提供用户 cancellation；每个 session 最多一个 worker且不排队 cell，`close_session` 只关闭 idle session，busy 时返回 `session_busy`。

## 4. Observe 与 artifact 披露

`include_screenshot/include_tree/include_actions` 直接控制采集和落盘。未请求的内容不采集、不创建 artifact。

```python
state = computer.observe(
    window,
    include_screenshot=False,
    include_tree=True,
    include_actions=False,
)
```

只有显式 `emit(...)` 才控制哪些已采集内容返回给模型；cell 最后 expression 的值会被丢弃。整体 `emit(observation)` 使用 tree-first 投影：保留 snapshot/window identity、tree、计数和 artifact reference，省略 `elements`，并返回提示说明如何在同一 session 中筛选 `observation.elements` 后只 emit 命中的字段。显式 emit 过滤后的 element、字段字典或列表时正常返回。保存截图、搜索完整 tree、生成报告等操作使用 `ArtifactRef` 和普通 Python 文件 API，不新增 screenshot/tree CLI。

tree 中的 `element_index` 足以通过 `observation.element(index)` 创建 snapshot-scoped `ElementRef`，用于 click、type_text 和 element-targeted scroll；调用方无需先返回完整 element JSON。需要 bounds、states、value 或 secondary actions 时，必须先从同一 observation 的 `elements` 中按 index/role/name/value 筛选并只 emit 匹配项。tree 未携带 secondary action label/id 时，不能只凭 tree 调用 secondary action。

Windows tree 采集使用 CUIAutomation8 Raw View cache，不做 scrollbar、空 pane、offscreen 或空名称节点过滤。一次 cache capture 形成一棵内部一致的完整候选树；driver 最多执行三次 capture，并比较 `parent_index + role + automation_id + class_name` 拓扑。连续两次拓扑一致时返回 `structure_stable=true`；持续结构变化时返回最后一轮完整 capture、`structure_stable=false` 和实际 `capture_attempts`，不得跨轮拼接。播放进度、name/value、bounds、enabled/visible 等属性变化不触发结构重试。未请求 tree 时 `structure_stable=null`、`capture_attempts=0`。

public point 与 bounds 坐标统一为当前窗口截图实际像素、窗口左上角为原点；logical/physical screen coordinates 只进入 metadata 和内部转换。

## 5. Secondary actions 与 dispatch

`include_actions=True` 只返回 canonical `SecondaryAction(id, label)`。它表示元素公开的语义动作，不暴露平台 dispatch path、risk 或 confidence。

```json
{
  "element_index": 3,
  "role": "button",
  "name": "OK",
  "actions": [
    {"id": "expand", "label": "Expand"},
    {"id": "collapse", "label": "Collapse"}
  ]
}
```

driver 自动选择 action path。agent 若需要解释失败或 fallback，应读取 canonical event log 或平台诊断；不能覆盖 driver 选择。

## 6. Skill 结构

```text
skills/adh/SKILL.md
skills/adh/references/basic-workflows.md
skills/adh/references/action-path-diagnostics.md
skills/adh/references/platform-diagnostics.md
skills/adh/references/rpa-authoring.md
skills/adh/references/development-practice.md
```

入口 `SKILL.md` 只教授：

- CLI `adh python` 与 MCP session/run/reset/close；
- 预置 `computer`、`session`、`emit`；
- `observe → state.element(index) → act → observe/verify`；
- Python 循环、条件和 `try/except`；
- trusted Python 边界；
- 先读取 `adh doctor --json`：macOS 权限问题可使用 `adh grant`，Windows 严格执行 `next_action`，不得调用 `grant`。

入口不讲 UIA、AX、WGC、ScreenCaptureKit、driver internal、底层 action path 列表，也不出现 `path_hint`。

`action-path-diagnostics.md` 解释 action path vocabulary、automatic fallback、rejection/fallback reason 和 event log 读取方法，但不提供覆盖 driver 的调用参数。

`development-practice.md` 只使用 `adh dev run_python`、registry-driven smoke 和 replay/diagnostic scripts，不维护第二套动作 CLI。

## 7. 失败升级策略

```text
首次失败
  → 新 cell 重新 observe
  → 检查 stale/target/policy/foreground 错误

重复失败
  → 读取 action child event 与 platform details
  → 运行 adh dev run_python 诊断脚本

环境失败
  → 读取 DoctorReport.next_action
  → 按平台执行修复或重启建议
```

失败升级只增加诊断信息，不增加绕过 policy 的能力。

## 8. Policy 与 trusted Python 边界

Python cell 是 trusted/full runtime。普通 `open`、socket、subprocess、ctypes 等由 agent host/OS 约束，不走 `computer.*` policy，也不保证进入 ADH action log。

每个 `computer.*` 调用执行：

```text
target resolution
permission check
risk classification
allow/deny policy
automatic path selection
dispatch
verification
event log
```

v1 不提供 approval waiting。policy 直接允许或拒绝；拒绝抛标准异常。

## 9. 日志与 RPA

事件格式以 `../reference/event-log-api.md` 为唯一事实源。action child event 同时记录 semantic action、resolved target、attempted/rejected/final path、verification、partial effects 和 artifact references。

event schema 不维护独立版本；事件携带 `adh_version` 与 `runtime_id`。Agent 调试 RPA 和 RPA diagnostics 只能把 canonical event schema 作为执行证据，不解析 CLI 输出或私有 debug log。ADH 不从 event 自动生成业务 source。

## 10. 数据根目录

文档统一使用 `<ADH_DATA_ROOT>`：

- macOS/Linux：`~/.adh`
- Windows：`%LOCALAPPDATA%\ADH`

dev/release 共用同一数据根目录，身份差异记录在 session/manifest 中。cache、temp、session artifacts 和 Robot output 都写入该根目录。

## 11. 结论

ADH 的 agent surface 固定为 Python code-first：CLI 和 MCP 共用 execution service，Robot 直接复用 Computer SDK；桌面动作不再以孤立 CLI/MCP tools 暴露。平台能力通过自动 dispatch 与渐进诊断披露，既保留效率，也避免第二套 API 和 contract 漂移。
