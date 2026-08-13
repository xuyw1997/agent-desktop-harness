# ADH Robot Framework Library API Reference

状态：规范性

版本：随 `adh_version` 整体发布

实现：`adh.robot.ADHLibrary`

## 1. Runtime and architecture

Robot task 必须由 ADH 自带的固定 Python/Robot runner 执行：

```bash
adh rpa run tasks/invoice.robot --vars input.json
adh rpa validate tasks/invoice.robot --task "Single Invoice Smoke" --include-tag smoke
adh rpa run tasks/invoice.robot --task "Single Invoice Smoke" --include-tag smoke --exclude-tag slow
```

Agent host 已加载 ADH MCP 时应使用同一实现对应的 `init_rpa`、
`validate_rpa` 和 `run_rpa` 工具；CLI 仅作为 CLI-only host 的入口。

`validate_rpa` 和 `run_rpa` 均支持可选的 `task`、`include_tags`、
`exclude_tags`。CLI 对应 `--task`、可重复的 `--include-tag`（别名
`--include`）和可重复的 `--exclude-tag`（别名 `--exclude`）。task 和 tag
表达式会同时传给 Robot dry-run 与正式运行；不得使用一组筛选条件验证、再用另一组条件执行。
结构化结果和 `adh-rpa-run.json` 的 `selection` 字段记录规范化后的有效筛选条件。
其中 `path` 选择 Robot 文件或 suite 目录，`task` 选择该范围内的一个 Robot task，
二者不等价。

### Source health validation

`validate_rpa` 在 Robot dry-run 前扫描 RPA workspace 中的 `.robot`、`.py`、`.yaml`、`.yml` 和 `.json` 源文件。阻断性结果写入 `issues`，非阻断性结果写入 `warnings`，完整 path/line/message 写入 `diagnostics.source_health.findings`。扫描排除显式 output_dir 和常见生成目录，不把 `fixture_type=adh.observation`、`actionable=false` 的 Observation fixture 当成跨运行引用。

阻断性检查包括 `invalid_source_utf8`、`unicode_replacement_character`、`possible_encoding_corruption`、`ephemeral_element_reference`、`untraceable_observed_point`、`invalid_key_chord` 和 `invalid_robot_expression_quoting`。常量形式的 `Press Key` / `Press Global Key` chord 必须只使用受支持 token；由于 `+` 是分隔符，按加号或减号必须写作 `PLUS` / `MINUS`。动态变量形式的 chord 不由静态检查猜测。高置信度的双重单引号表达式（例如 `''${status}'' == ''PASS''`）在运行前被拒绝，并给出源文件、行号和 Robot 变量表达式语义，但 validator 不改写 Agent 源码。

`possible_encoding_corruption` 检查非注释源码中的连续 `???`；`ephemeral_element_reference` 只针对持久化 literal/assignment，正常读取当前对象的 `item.element_index` 不报错。Python helper 继续执行编译检查；对 `time`、`json` 等常见模块作为限定名使用但没有 import 的高置信度情况，返回非阻断性的 `possible_undefined_python_name` warning。无法可靠区分 Robot 动态暴露或运行时绑定时不报告。

`Click Observed Point` 的 observation 必须来自当前 `Observe Window` 或当前 user keyword 的 Observation 参数，坐标必须来自该 Observation 的 `Get Element Bounds/Center`。Agent 编写的纯计算坐标 helper 必须在产生坐标的 Robot statement 上添加 `# adh: pure-coordinate-helper`；该标记只声明数据来源，不允许 literal 坐标，也不绕过运行时 Observation guard。

明显未消费的 `Find Element`、`Find Descendant`、`Get Element` 或 `Wait For Element` 结果产生 `unused_ui_selector` warning，但 validator 仍返回 `ok=true`，正式运行继续执行，并把 warnings 写入运行结果和 `adh-rpa-run.json.validation_warnings`。

runner 从 `adh.exe` sibling install root 解析 embedded runtime，并验证 `adh_version + runtime_id`。不接受 `--python`、`--venv`、workspace overlay、user site 或外部 `PYTHONPATH`。

Robot library 直接复用 `adh.sdk.Computer` 并连接 daemon，不经过 Python Execution Service，也不创建 agent cell worker：

```text
Robot runner → ADHLibrary → Computer SDK → daemon → platform driver
```

Robot output 根目录由 `output_dir` 指定；每次运行实际写入 `<output_dir>/YYYY/MM/DD/YYYYMMDDTHHMMSS.mmmZ-<run_id>/`。未显式指定时 MCP/CLI 使用当前工作目录下的 `out` 作为根目录。实际运行目录通过返回值的 `output_dir` 给出，调用方提供的根目录通过 `output_base` 给出。同一根目录连续运行不会覆盖先前的事件、Robot 报告、截图或失败证据。

## 2. Library lifecycle

Library scope 为 `SUITE`。初始化参数：

```robot
Library    adh.robot.ADHLibrary    session_name=invoice    artifact_policy=on_failure
```

| Argument | Type | Default |
|---|---|---|
| `session_name` | string/null | Robot suite name |
| `artifact_policy` | `always/on_failure/explicit` | `on_failure` |
| `default_timeout` | duration | `30s` |

`Start ADH Session` 创建 desktop session；重复调用返回当前 session。`Stop ADH Session` flush event/artifact 并释放 session。suite teardown 在未显式 stop 时执行幂等 cleanup，但不回滚桌面副作用。

## 3. Reference types

Robot variables可持有 canonical `WindowRef`、`Observation`、`ElementRef`、`ArtifactRef`。`ElementRef` 必须由 observation 创建：

```robot
${state}=      Observe Window    ${window}
${editor}=     Get Element       ${state}    12
Click Element  ${window}         ${editor}
```

裸 element index 不能传给 action。snapshot eviction 后 keyword 失败码为 `missing_snapshot`，调用者必须重新 observe。

## 4. Keywords

### Session and target

| Keyword | Arguments | Returns |
|---|---|---|
| `Start ADH Session` | `name=None` | session id |
| `Stop ADH Session` | none | none |
| `List Apps` | none | AppRef[] |
| `List Windows` | `app=None` | WindowRef[] |
| `Get Window` | `window=None, app=None, title_contains=None, pid=None, exclude_windows=None, timeout=0s, interval=200ms` | WindowRef |
| `Open App` | `app, args=None, wait_for_window=10s` | LaunchResult |
| `Focus Window` | `window` | none |

`Get Window` 默认为即时查询。对于点击或快捷键异步创建的原生打开/保存对话框，先用
`List Windows` 保存动作前的窗口清单，再把它作为 `exclude_windows` 传入，并设置有界的
`timeout` 与 `interval`。Library 在内部轮询轻量窗口清单；调用方不需要编写循环或固定
`Sleep`。返回后仍需 `Focus Window`、`Observe Window`，并验证文件名输入框等对话框内容标记。

```robotframework
${before}=    List Windows
Press Key    ${window}    CTRL+O
${dialog}=    Get Window
...    app=${window.app}
...    title_contains=打开
...    exclude_windows=${before}
...    timeout=10s
...    interval=200ms
Focus Window    ${dialog}
${dialog_state}=    Observe Window    ${dialog}    include_screenshot=${FALSE}    include_tree=${TRUE}
${filename}=    Find Element    ${dialog_state}    role=textbox    name=文件名(N):    exact=${TRUE}
```

`WindowRef` 的 `bounds`、`dpi`、`visible`、`minimized`、`maximized` 是可选的返回时状态快照。窗口状态变化后再次调用 `Get Window` 刷新。`bounds` 是 screen-space metadata，不能替代 observation 中的窗口相对动作坐标。

Library 不提供 `Open Web Page`，也不选择默认浏览器或替 agent 组装启动参数。
网页流程由 agent 使用基础动作显式组合：`List Apps` 选择 canonical `AppRef`，
`List Windows` 保存启动前清单，`Open App` 传入应用参数和 URL，再次
`List Windows` 唯一确认目标，随后 `Focus Window` 和 `Observe Window` 验证
目标内容。探索、调试和最终 RPA 必须复用同一执行环境契约。

### Observe and element

| Keyword | Arguments | Returns |
|---|---|---|
| `Observe Window` | `window, include_screenshot=True, include_tree=True, include_actions=False` | Observation |
| `Get Element` | `observation, index` | ElementRef |
| `Get Element Details` | `observation, element` | 当前 Observation 中该元素的详情与有界祖先摘要 |
| `Find Element` | `observation, role/name/value/automation_id/class_name/ancestor selectors` | ElementRef |
| `Find Descendant` | `observation, ancestor, role/name/value/automation_id/class_name/state selectors` | ElementRef |
| `Get Element Bounds` | `observation, element` | Rect |
| `Get Element Center` | `observation, element` | Point |
| `Wait For Element` | `window, role/name/value/automation_id/class_name/ancestor selectors, timeout=None, interval=400ms` | ElementRef |
| `Capture Screenshot` | `window` | ArtifactRef |
| `Save Artifact` | `artifact, destination` | destination path |
| `Export Observation Fixture` | `observation, destination` | fixture manifest path |

`Find Element`、`Find Descendant` 和 `Wait For Element` 的 `enabled/visible` 筛选读取
`ElementSummary.states`。其中 `visible` 仅表示 Windows UIA provider 返回
`IsOffscreen=false`，不是截图内可见、完整包含或坐标安全的证明。坐标 fallback 必须使用
同一个新 Observation 的 `Get Element Bounds/Center`，不能用 `visible` 代替几何校验。

selector 匹配多个元素时，`ambiguous_selector.details.candidates` 返回最多 8 个紧凑候选，包含 automation/class identity、结构化父级、bounds、states 和有界祖先摘要。Robot 可用这些字段补充 selector；只有需要查看单个已捕获元素的完整 summary 时才调用 `Get Element Details`。`ElementRef` 本身只有 `snapshot_id` 和 `element_index`，不得直接访问 `.name`、`.role` 等 `ElementSummary` 字段，validator 会将高置信度误用报告为 `invalid_element_ref_attribute`。

`Export Observation Fixture` 只允许在 fixed RPA runner 中使用，destination 必须位于 `ADH_RPA_OUTPUT_DIR` 内；相对路径以该目录为基准。它复制当前 Observation 已有的 tree/screenshot artifact 并生成版本化 `observation.fixture.json`，不会重新观察窗口或重新采集 UI。fixture 是纯计算测试输入，其中的历史 snapshot、element index、`ElementRef` 和坐标不能用于桌面动作。

### Actions

| Keyword | Arguments | Returns |
|---|---|---|
| `Click Element` | `window, element, delivery=auto, verify=auto` | none |
| `Click Observed Point` | `window, observation, x, y, max_age=5s, delivery=auto, verify=none` | none |
| `Hover Element` | `window, element, delivery=auto, verify=auto` | none |
| `Hover Point` | `window, x, y, delivery=auto, verify=auto` | none |
| `Hover Observed Point` | `window, observation, x, y, max_age=5s, delivery=auto, verify=none` | none |
| `Type Text` | `window, text, element=None, delivery=auto, verify=auto` | none |
| `Set Field Value` | `window, value, element, delivery=auto, verify=auto` | none |
| `Press Key` | `window, key, delivery=auto` | none |
| `Hotkey` | `window, *keys, delivery=auto` | none |

`verify` 的类型、默认值和语义与 `computer-sdk-api.md` 完全一致。API 不接受 `path_hint`。

`Hotkey` 的多个参数组成同一个 chord，例如 `Hotkey    ${window}    CTRL    V`。
要组合加号键，使用命名 token `PLUS`，例如
`Hotkey    ${window}    CTRL    PLUS`；不得写成含空 token 的 `CTRL++`。
需要依次输入多个 token 时使用 `Press Key` 或对应 SDK 的 `keys=[...]`，不要用
`Hotkey` 表达顺序输入。

`Click Observed Point` 只用于瞬态控件在第一次 `stale_element` 后的坐标 fallback。`${observation}` 必须由当前运行刚刚截取，坐标必须从该观察的窗口截图边界、明确声明的目标相对几何规则或 agent 编写的纯计算 helper 重新计算。Robot 本身不会理解截图；不得把探索阶段的绝对坐标写入 task。关键字执行前检查观察年龄、窗口几何/DPI、显示器拓扑、前台窗口和截图边界，失败时以 `stale_observation` 终止且不点击。点击后必须验证独立业务后置条件。

`Hover Element` 和 `Hover Point` 只移动鼠标指针，不按下或释放按钮。`Hover Observed Point` 使用与 `Click Observed Point` 相同的 Observation 新鲜度和几何 guard。hover 后必须重新观察并验证 tooltip、菜单或预览等预期状态；指针移动完成本身不是业务后置条件。

### Assertions

| Keyword | Arguments | Returns |
|---|---|---|
| `Window Title Should Contain` | `window, text, timeout=None, interval=400ms` | WindowRef |
| `Text Should Be Visible` | `observation_or_window, text, timeout=None, interval=400ms` | Observation |

等待使用 Robot 的 polling/wait keywords 或普通 library helper，不提供 `computer.wait_until` action。

## 5. Error mapping

Computer SDK 动作失败抛 `ADHActionError`。Robot adapter 将其映射为 keyword failure，message 必须包含稳定 `code`、人类可读 message 和 recovery；不得返回 `ActionResult(ok=False)` 后继续执行。

```text
ADHActionError(code="stale_element", recovery="observe")
  → Robot keyword FAIL: [stale_element] ...; recovery=observe
```

Robot 原生 `Run Keyword And Ignore Error` / `TRY/EXCEPT` 可由 task 作者显式继续。v1 不提供 ADH approval waiting 或用户 cancellation。

### Failure evidence

`Observe Window` 成功后，Library 会保留当前 session/window 的最后一次 Observation。
任意 ADH action、Robot BuiltIn、Python helper 或第三方 keyword 失败时，listener 都会为
当前 task 写入一个去重的 `robot.failure.evidence` canonical event。event payload 记录
task、keyword、source、line、keyword stack 以及 session/window/snapshot identity；
`observation.json`、`tree.txt` 和截图只作为该 event 的 ArtifactRef。证据采集失败记录在
同一个 event payload 或 `robot.evidence.error` 中，不会替换原始 Robot 错误。实现不再生成
并行的 `failure.json` 或 `adh-rpa-evidence.json`。

## 6. Coordinates and dispatch

point/bounds 坐标为当前窗口截图实际像素，窗口左上角为原点。logical/physical screen coordinates 仅为 metadata/internal conversion。

action path 由 driver 自动选择并写入 event log；Robot keyword 不暴露平台 path override。

## 7. Events

Robot listener 按 `event-log-api.md` 写 `robot.run.*`、`robot.task.*`、`robot.keyword.*` 和 `action.*`。所有事件共享本次运行的 `execution_id`；`adh-rpa-events.jsonl` 是该 canonical contract 的 portable per-run stream。Agent 使用 `run_rpa` 返回的 `diagnostics.event_excerpt` 调试自己编写的 RPA source，并只打开其中引用的 Artifact；ADH 不从该 event chain 自动生成业务代码。

## 8. Conformance

测试至少覆盖：固定 runner identity、session lifecycle、每个 keyword 的参数/返回值、ElementRef binding、action exception→keyword failure、Robot TRY recovery、coordinate contract、event parent-child、artifact output root，以及 CLI/MCP/Robot 共享 Computer SDK 语义 parity。
