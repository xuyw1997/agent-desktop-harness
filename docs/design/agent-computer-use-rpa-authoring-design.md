# ADH Agent-Authored RPA 设计

状态：规范性设计，实施中

日期：2026-07-29

最近修改：2026-08-04（统一主流程与 RPA 的失败证据合同）

本文定义 ADH 的 RPA 开发模型。核心决策是：**RPA 代码由 agent 像 coding agent 一样编写、运行、调试和维护；ADH 不从操作日志自动生成业务流程代码。**

## 1. 产品决策

ADH 的 RPA 能力不是 recorder、低代码流程设计器，也不是把 session 轨迹自动翻译成 Robot Framework 的 generator。ADH 提供的是一个面向 agent 的 RPA coding harness：

```text
agent 探索真实应用
  → agent 编写 Robot/Python 源码
  → ADH 静态校验
  → ADH 固定 runner 执行
  → canonical event log + referenced artifacts
  → agent 阅读失败证据并修改源码
  → 重复 validate/run，直到通过
  → 交付源码与验证结果
```

这与普通 coding agent 的职责划分一致：agent 是代码作者和调试者；工具链负责脚手架、编译/解析、执行、诊断和测试。

明确不做：

- 不提供 `session → Robot task` 自动生成器。
- 不从 action log 自动推断业务变量、循环、分支或恢复策略。
- 不用模型不可见的私有启发式静默改写 agent 源码。
- 不把坐标录制、Tab 次数或一次性的元素索引包装成“生成 RPA”。
- 不把 agent 第一次成功操作视为天然正确、可复用的生产流程。

## 2. 职责边界

### 2.1 Agent 负责

- 理解用户目标、输入、输出和业务约束。
- 探索真实 app/web UI，识别稳定语义目标。
- 创建和编辑 `.robot`、resource、Python helper、变量 schema 与测试数据。
- 决定任务分段、变量、`FOR`、`IF`、`TRY/EXCEPT`、等待、断言、重试和幂等策略。
- 运行 validate/test/run，阅读 Robot output、canonical events、截图和 tree artifacts。
- 根据真实失败状态修改代码，而不是盲目重放整个流程。
- 对 consequential steps 应用 host confirmation policy，并确保批准范围不被代码扩大。
- 在交付前解释输入、输出、副作用、权限、恢复边界和已验证环境。

### 2.2 ADH 工具链负责

- 可选的空白 RPA workspace scaffold；scaffold 不包含推断出的业务步骤。
- 固定版本 Robot runtime、`ADHLibrary` 和 Computer SDK。
- Robot/Python 语法解析、schema 校验、library import 校验和静态安全规则。
- 禁止持久化 `element_index`、`snapshot_id` 和未标注的绝对坐标。
- 执行 session、policy、desktop action dispatch、canonical event、artifact 和 Robot listener。
- 结构化失败诊断、partial-effects evidence、output/report root，以及 MCP/CLI 共用的 validate/run 实现。
- 对同一 task、variables 和 runtime identity 提供可重复执行入口。

### 2.3 Event log 负责什么

canonical event log 是 agent 的调试和审计证据，不是自动代码生成器的输入语言。Agent 可以读取成功或失败 session 来回答：

- 实际执行了哪个 action path；
- selector 最终解析到哪个窗口/元素；
- 哪一步产生 partial effects；
- UI 在失败前后发生了什么；
- 哪些输入已被 redacted；
- retry 是否重复了已经完成的副作用。

Agent 不得从 CLI 文本、private driver trace 或不受版本约束的临时日志推断执行事实。

## 3. RPA Workspace

建议布局：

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
    validation-error.json
```

只有确有需要时才创建 `resources.robot` 或 `library.py`。简单 task 应保持为一个可读的 `.robot` 文件。

workspace 可以由 agent 直接创建，也可以使用无业务语义的 scaffold：

```powershell
adh rpa init --out tasks/invoice --name submit_invoice
```

`init` 只创建目录、空 task、schema/README 和 testdata 占位；它不得读取 session，不得生成 click/type 步骤，也不得声称理解用户业务。

## 4. Agent 开发循环

### 4.1 探索

Agent 先通过 CLI/MCP 的 Python code-first surface 操作目标应用。探索目的不是录制，而是获得编写可靠代码所需的证据：

- app/window identity；
- UI tree、accessible name、role、automation id、ancestor/region；
- 页面或窗口状态转换；
- 成功、校验失败、弹窗、超时和重复提交状态；
- 哪些动作会造成外部或不可逆副作用。

### 4.2 编写

Agent 根据探索结果直接编写 Robot：

```robot
*** Settings ***
Library    ADHLibrary

*** Tasks ***
Submit Invoices
    Start ADH Session    name=submit_invoices
    ${window}=    Open App    app=${APP_NAME}
    FOR    ${invoice}    IN    @{INVOICES}
        Submit One Invoice    ${window}    ${invoice}
    END
    Stop ADH Session
```

业务数据处理、文件解析和复杂纯计算可以放在 agent 编写的 Python helper 中；桌面副作用必须通过 `ADHLibrary`/Computer SDK，不能用 `ctypes`、另一套 UI automation library 或 raw input 绕过 policy/event。

### 4.3 校验

```powershell
adh rpa validate tasks/invoice --vars testdata/happy-path.json
```

validator 至少检查：

- Robot syntax parse；
- variables JSON Schema；
- library/resource imports；
- keyword signature；
- 无持久 `element_index` / `snapshot_id`；
- 无未标注绝对 screenshot/screen coordinate；
- secret 不在 defaults、源码和测试输出中；
- required permissions 与 consequential action declaration；
- output/artifact path 不逃逸 workspace 或授权目录；
- 固定 ADH/Robot runtime identity；
- 可选 dry-run/static target resolution。

validator 只报告和拒绝问题，不替 agent 重写业务代码。

### 4.4 运行和调试

```powershell
adh rpa run tasks/invoice/task.robot --vars input.json --output-root . --output-dir out
```

失败时工具链必须返回：

- Robot keyword 与 source location；
- stable ADH error code 和 recovery；
- keyword/action parent-child event ids；
- completed actions 和 `partial_effects`；
- failure observation、tree 和 screenshot artifacts；
- actual action path、fallback 和 verification；
- cleanup result。

Agent 随后读取源码和证据，观察当前真实状态，修改代码，再运行相关 case。Agent 不得假定 Robot task 是事务，也不得在存在 partial effects 时从第一步盲目重跑。

当前实现（2026-08-04）已经落地以下合同：CLI `adh rpa init` 与 MCP `init_rpa` 复用同一 neutral scaffold 实现；Robot dry-run 负责 syntax、library/resource import 和 keyword signature 校验；输入 JSON 按 workspace 的 Draft 2020-12 `variables.schema.json` 校验；`output_dir` 作为输出根目录且必须位于显式 `output_root`（默认当前目录）内，每次运行在根目录下创建 UTC 日期与时间命名的独立运行目录，`Save Artifact` 只能写入该次运行的 `ADH_RPA_OUTPUT_DIR`。主流程和 RPA 使用同一个 diagnostics 结构和 canonical event envelope。全局 canonical event 按 UTC 日期分区，RPA 的 `adh-rpa-events.jsonl` 是该次 `execution_id` 的 portable event stream；`adh-rpa-run.json` 只是从事件生成的方便摘要，不是第二个事实来源。completed actions、`partial_effects`、failure Observation、cleanup 和 artifact 引用都从事件链解析，不再生成 `adh-rpa-evidence.json`。

### 4.4 统一失败证据合同

主流程 `run_python` 和 RPA `run_rpa` 的失败返回统一包含：

```json
{
  "status": "error",
  "error": {},
  "partial_effects": true,
  "diagnostics": {
    "execution_id": "...",
    "session_id": "...",
    "cell_id": "...",
    "failure_event_id": "...",
    "event_excerpt": [],
    "artifacts": [],
    "log_ref": {}
  }
}
```

`event_excerpt` 是围绕失败事件选择的有界因果切片，只包含失败事件、父链、已经完成且可能产生副作用的动作、最近一次 Observation、cleanup 和相关 Artifact。投影原样复制 canonical event，不改写字段、不总结原因，也不生成业务/UI 恢复建议。MCP 不把全量 JSONL 内联到模型上下文。主流程通过 `session_id + cell_id` 定位全局 daemon event log；RPA 通过 `execution_id/run_id` 定位运行目录内使用相同 schema 的 portable log。

证据分为四类，优先级固定：

1. MCP 返回中的错误摘要用于决定是否进入诊断，但不单独充当执行事实。
2. canonical event log 是唯一执行事实来源。
3. Observation、Tree、截图、stdout/stderr、Robot `output.xml` 和 crash dump 是事件引用的 Artifact。
4. Doctor、driver/worker stdout/stderr 和 crash evidence 只用于 runtime、driver、worker、installation 或 crash 类错误。

失败时 Agent 先阅读 `diagnostics.event_excerpt`，再按事件引用打开必要 Artifact。如果 bounded excerpt 不足以判断，Agent 继续读取 `diagnostics.log_ref` 指向的 canonical JSONL，并按 execution/cell/event identity 过滤。只有事实指向 runtime、driver、worker、installation 或 crash 层时，才展开相应基础设施日志。是否重新 Observation、采用何种交互路径以及如何修改 RPA source，均由 Agent 根据事实和当前真实状态决定。

2026-08-05 诊断边界收敛：ADH 只提供事实记录、因果关联、有界投影、ArtifactRef 和原始日志定位。不得加入针对当前评测案例的几何方向推断、重复失败结论、UI 恢复策略或失败时强制截图；已经由动作或 Observation 产生的证据必须通过 canonical event 引用。

RPA 失败不再写 `failure.json`。task、keyword、source、line、keyword stack、session/window/snapshot identity 和证据采集错误写入 `robot.failure.evidence` 事件；`observation.json`、`tree.txt` 和截图继续作为该事件引用的 Artifact。`adh-rpa-evidence.json` 已删除，避免它与事件链、`adh-rpa-run.json` 产生重复或漂移。

本轮按产品决策不扩展 secret detection/redaction；已有的源码 secret 启发式检查保持不变，完整的输入、日志、tree、screenshot redaction 仍是后续 gate，不能宣称已经完成。

### 4.5 回归和交付

```powershell
adh rpa run tasks/invoice/task.robot --vars testdata/happy-path.json
adh rpa run tasks/invoice/task.robot --vars testdata/validation-error.json
```

Agent 直接交付通过 validate 和回归的显式 source、schema、resources 与允许的 testdata。ADH 当前不提供源码 ZIP 包装命令；普通归档由 agent 或外部发布流程完成。

## 5. Selector 规则

可复用 RPA source 必须写稳定 selector，而不是探索时的 snapshot 引用：

```text
role + accessible name
role + automation id
label → associated field
ancestor/region + role + name
near text + control type
```

禁止写入：

```text
element_index
snapshot_id
一次性 element token
未解释的屏幕绝对坐标
依赖当前排列的 nth item / Tab N 次
```

运行时 selector resolver 生成当前 observation 的 `ElementRef`。匹配多个候选时必须失败并给 agent compact candidates，不能“选最像的继续”。

画布、图片编辑器等本质几何目标可以使用窗口/画布相对坐标，但 agent 必须写明 coordinate contract、基准区域、DPI/resize 假设和验证策略，validator 才能允许。

## 6. Robot 与 Python 的分工

- Robot 负责业务流程、可读 keyword、循环、分支、恢复、断言和报告。
- Python helper 负责 Excel/CSV/PDF 解析、纯计算、数据转换和不适合 Robot 表达的局部逻辑。
- `ADHLibrary` 负责真实桌面动作；Python helper 不得成为第二套 desktop driver。
- Agent 可以抽取 domain keyword，但必须保留可追踪的 Robot keyword → Computer action event 链。

## 7. 真实网页 RPA

“本地文件 → 真实网页表单”仍由 agent 编写 RPA 源码，不由 session 自动生成。Stage 13 的最小网页 smoke 先复用 Windows 已有的 accessibility/UIA 语义能力：

```text
visible Edge
  → Windows accessibility observation
  → agent-authored semantic selector
  → ADH desktop action path
  → canonical ADH event
```

该 smoke 只证明 agent-authored source、固定 runner、语义 selector、等待、输入、点击和结果验证形成闭环，不宣称通用 DOM automation 已完成。浏览器 chrome、下载/上传文件对话框继续走 desktop backend；DOM/CDP、稳定表单字段 schema、下载和批量数据处理作为 RPA Challenge Input Forms 的后续能力。

### 7.1 Stage 13 最小 Web Smoke

Canonical case id：`RPA-WEB-SMOKE-01`。

输入合同：

```yaml
base_url: https://www.baidu.com/
query: ADH RPA smoke test
page_timeout_seconds: 15
```

Agent 从 neutral scaffold 编写 task source，完成以下流程：

1. 打开或复用可见浏览器并导航到 `base_url`；
2. 等待搜索输入框和提交按钮进入可操作状态；
3. 使用 role、accessible name、associated label 或稳定 form name 定位输入框；
4. 输入参数化 `query`，点击语义名称为“百度一下”的按钮；
5. 等待结果页 title/query state 和结果区域进入 ready 状态；
6. 断言结果页对应当前 `query`，输出 final observation 和运行报告。

页面等待必须有 deadline、250–500 ms 轮询间隔和明确 ready 条件。等待期间不采集
screenshot；只在页面 ready、最终成功或超时诊断时截图。`window appeared`、元素
总数和 action 返回成功都不能单独作为页面 ready 的证据。

该 case 禁止坐标、Tab 次数、nth item、`snapshot_id`、`element_index` 和 transient
DOM id。关键词必须来自 variables，不能硬编码在 Robot keyword 中。Task cleanup
不能关闭或改动用户原有的其他浏览器窗口。

验收要求：同一份 agent-authored source 在 clean VM 可重复完成导航、输入、提交和
结果验证；失败报告能区分浏览器启动、页面 timeout、selector 和结果断言失败。

RPA Challenge Input Forms 不属于本 smoke 的扩展步骤，单独由
`agent-computer-use-rpa-challenge-input-forms-design.md` 定义和验收。

### 7.2 动作触发的原生对话框等待

更新时间：2026-08-13 21:05（Asia/Shanghai）。

点击上传控件或发送打开快捷键返回成功，只表示输入动作已经派发，不表示 Windows 原生“打开”或“保存”对话框已经完成创建并可被顶层窗口枚举发现。因此，Robot RPA 必须在动作前使用 `List Windows` 保存窗口清单，动作后复用 `Get Window` 的 `exclude_windows`、`timeout` 和 `interval` 参数等待一个新匹配窗口。轮询由 `ADHLibrary`/Computer SDK 内化；agent-authored RPA 不应再用固定 `Sleep` 或手写 `Wait Until Keyword Succeeds` 包裹窗口查找。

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
${state}=    Observe Window    ${dialog}    include_screenshot=${FALSE}    include_tree=${TRUE}
${filename}=    Find Element    ${state}    role=textbox    name=文件名(N):    exact=${TRUE}
```

排除动作前窗口 id 可防止上一次失败遗留的同名对话框误满足等待。等待仍保持 exact-one 语义：多个未排除匹配立即报告歧义，期限内没有匹配则报告超时。获取窗口后必须 focus + observe 并验证对话框内容标记，不能把窗口标题单独视为可操作证据。工作流还必须先判断业务状态是否允许或需要创建新对话框；如果页面已达到上传上限等状态，不应触发动作后继续等待一个本就不会出现的窗口。

## 8. CLI Surface

RPA CLI 只提供工具链能力：

```text
adh rpa init       # optional neutral scaffold
adh rpa validate   # static validation; never rewrites source
adh rpa run        # fixed Robot runner
```

Host-managed MCP 提供同一能力：`init_rpa`、`validate_rpa` 和 `run_rpa`。不提供
RPA `package` 工具；当前没有可直接执行的 RPA archive contract。

不提供：

```text
adh rpa draft --session ...
adh rpa refine ...
adh rpa explain ...
```

Agent 通过正常文件编辑、validate/run 和证据驱动调试完成这些工作，不需要把 agent 本身包装成一个 CLI 子命令。

## 9. 实施阶段

### A1：Authoring foundation

- `adh.robot.ADHLibrary` keyword parity；
- fixed Robot runner 与 listener；
- neutral workspace scaffold；
- validator；
- Robot/action event parent-child conformance。

### A2：Agent debugging loop

- skill 教 agent 探索、编写、validate、run、读取证据、修改和回归；
- stable selector resolver；
- partial-effects diagnostics；
- Notepad/Calculator/File Explorer real-app cases。

### A3：Minimal real web RPA

- visible Edge attach；
- Windows accessibility observation；
- label/name/role selector；
- navigation/set value/click/final screenshot；
- 最小 web smoke：打开百度、输入参数化关键词、提交搜索并验证结果页；
- 后续挑战目标见 `agent-computer-use-rpa-challenge-input-forms-design.md`。

### A4：Hardening

- input/output/permission manifest；
- secret scan；
- multi-environment regression；
- signed release conformance。

## 10. Exit Gate

Agent-authored RPA alpha 只有同时满足以下条件才能标记 `gate_passed`：

- agent 从空白 scaffold 编写一个真实 app task；
- agent 完成至少一次失败诊断、源码修改和成功 rerun；
- task source 中无 ephemeral element reference；
- fixed Robot runner 和 `ADHLibrary` 可从发布包运行；
- Robot keyword 与 child action event 完整关联；
- validator 对故意注入的 stale reference、secret、未标注坐标和越界 output path 明确拒绝；
- real-app fixture 在 clean VM 可重复通过；
- 若宣称 web RPA alpha ready，则百度搜索 smoke 必须在可见浏览器中通过语义 selector 完成导航、输入、提交和结果验证。
