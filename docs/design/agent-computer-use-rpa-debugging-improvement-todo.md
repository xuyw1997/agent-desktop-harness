# ADH RPA 调试效率改进 TODO

状态：实施中（第 3～10 节及第 12.1 节已完成）

创建时间：2026-08-05

最后更新：2026-08-05

## 1. 背景

本文接替已过时的 `agent-computer-use-rpa-ocr-evaluation-todo.md`，记录当前 RPA 真实 Agent 评测暴露出的调试效率问题以及 ADH 本体、Skill 和测试侧的后续工作。

最新评测任务 `019fd000-1551-7ae2-824f-5db3dc85d462` 持续约 61 分钟。Agent 执行了 25 次 `run_rpa`、30 次 `validate_rpa` 和 68 次交互式 `run_python`，但最终仍未完成任务。25 次 RPA 的实际运行时间合计约 272 秒，主要时间消耗在缺少隔离的完整重跑、推测式诊断和不断扩大的源码修改上。

本轮问题可以归纳为：

- Agent 没有先用最终 Robot 源码跑通最小业务垂直切片；
- 单一大型 Robot Task 同时承担初始化、批处理、OCR、输出和提交，无法隔离调试；
- 多轮失败复用已经包含多窗口、多标签、缩放、弹窗和部分副作用的应用状态；
- 顶层泛化错误遮蔽了被重试或忽略的底层失败及其证据；
- Agent 没有优先使用失败运行返回的事件、Artifact 和 canonical JSONL；
- Window Observation 与 Desktop Observation 的像素范围没有被 Agent 清楚区分；
- validator 没有提前发现部分确定性的组合键、Robot 表达式和 Python helper 问题；
- UIA provider/cache 偶发错误仍会中断 Observation。

## 2. 设计原则

- RPA 业务源码继续由 Agent 像 coding agent 一样自行编写、验证、运行和调试。
- ADH 只提供完整执行事实、稳定错误语义和更短的取证路径，不推断 UI 业务原因，不生成恢复策略。
- `adh-rpa-events.jsonl` 继续作为每次 RPA 运行的 canonical 事实源；`adh-rpa-run.json` 是派生摘要。
- `diagnostics.event_excerpt` 必须是原始事件的有界裁剪，不得改写、总结或添加针对当前评测的诊断结论。
- 不增加 `stable_failure_signature`、`repeated_failure`、`recovery_direction` 等带判断色彩的公共字段。
- 是否属于相同失败、应该如何恢复以及何时改变策略，由 Agent 根据事实判断。
- 不增加 Playwright、Selenium、浏览器插件或 ADH OCR API。
- 不增加浏览器专用高层动作、`click_live` 或 `Click Observed Element`。
- 不自动关闭或重置用户已有应用窗口；RPA 只能清理自己创建或明确拥有的资源。
- 已完成的 task/tag 选择、Observation fixture、结构化层级、bounds/center、`Click Observed Point`、时间分区日志和源码编码健康检查继续作为实现基础。

## 3. P0：基于原始事件的失败导航

- [x] 改进 `run_rpa` 的 `diagnostics.event_excerpt` 选择逻辑，同时保留：
  - 最终未处理的 `failure_event_id` 对应事件；
  - 同一 Robot Task 中最近的底层 `robot.keyword.error`；
  - 与这些失败关联的 `robot.failure.evidence`；
  - 关联的 `artifact.created` 和 action terminal events；
  - 解释父子关系所需的最小 keyword/task 事件。
- [x] excerpt 中的事件必须保持 canonical envelope 和原始 payload，不生成原因摘要或恢复建议。
- [x] 被 `Run Keyword And Ignore Error`、`Wait Until Keyword Succeeds` 或其他 Robot 控制结构处理过的底层失败仍写入 canonical 日志。
- [x] 最终 Task 失败时，bounded excerpt 必须允许 Agent看到最近被处理的底层失败；最终 Task 成功时，不得把已处理失败误报为运行失败。
- [x] `diagnostics.artifacts` 自动汇总 excerpt 所引用的 Observation、Tree、Screenshot 和其他 ArtifactRef，且不得为了补齐列表而重新观察或截图。
- [x] `diagnostics.log_ref` 始终指向该 execution 的完整 JSONL；excerpt 不足时 Agent 可以按 event identity 深入读取。
- [x] MCP `run_rpa`、CLI `adh rpa run --json` 和 `adh-rpa-run.json` 提供一致的 `execution_id`、`failure_event_id`、`event_excerpt`、`artifacts`、`log_ref`、`completed_action_count` 和 `partial_effects`。

### 验收

- 一个底层 helper 在重试中连续失败、随后由顶层关键字抛出泛化错误时，`run_rpa` 返回的 excerpt 同时包含顶层错误、最近的底层原始错误和失败证据引用。
- Agent 不读取整个日志文件即可定位相关 source、line、keyword stack、window、snapshot 和 ArtifactRef。
- CLI、MCP 和磁盘摘要的相同字段通过 contract fixture 比对。

## 4. P0：UIA Observation 偶发错误收口

- [x] 将 UIA provider/cache 解析失败映射为稳定、可测试的结构化错误码，保留原始 HRESULT 和 provider message。
- [x] 对 `Malformed Cacheresponse pTreeStructure` 类 Observation 采集错误执行至多一次有界重试。
- [x] 记录实际 `capture_attempts`、每次 provider failure 和最终结果。
- [x] 重试失败后返回原始 provider 事实，不把错误改写成 selector、stale 或业务错误。
- [x] 单次 Observation 失败不得污染 session、snapshot store 或后续 Observation。
- [x] 增加 Chromium/Edge 大型 UIA tree 和 provider malformed response 的 Rust/Python 回归测试。

## 5. P0：Window 与 Desktop capture scope

- [x] Observation metadata 明确记录 `capture_scope`，至少区分 `window` 和 `display`。
- [x] Window capture 记录目标 WindowRef 和实际窗口截图区域，并明确不承诺包含跨窗口覆盖层。
- [x] Desktop capture 记录 display identity、topology generation、DPI、屏幕区域和前台窗口 identity。
- [x] Robot Library 和 Python SDK 返回一致的 capture scope metadata。
- [x] failure evidence 保留最后一次已请求 Observation 的 capture scope，不自动生成另一个 scope 的截图。
- [x] 文档明确：Windows Text Extractor 读取的是桌面像素，窗口截图不能证明源区域没有被另一个窗口遮挡。

### 验收

- 在多显示器环境中，Agent 可以从 Observation 判断截图属于哪个 display、窗口或桌面区域。
- 目标窗口上方存在另一个顶层窗口时，Window Observation 与 Desktop Observation 的不同结果具有明确、可追踪的 metadata。

## 6. P0：validator 确定性健康检查

- [x] 对常量形式的 Robot `Press Key` 和 `Press Global Key` 参数执行组合键语法校验。
- [x] 在运行前拒绝未知 token，并返回源文件、行号、原始 chord 和合法语法说明。
- [x] 覆盖 `PLUS`、`MINUS` 以及 chord 分隔符本身为 `+` 的测试。
- [x] 对高置信度的 Robot IF 表达式错误提供 source-health finding，例如 `''${status}'' == ''PASS''`。
- [x] finding 给出 Robot 变量表达式的正确语义，但不重写 Agent 源码。
- [x] Python helper 继续执行编译检查，并对高置信度的 undefined-name 提供 warning，例如使用模块名称但没有 import。
- [x] Python 静态 warning 不得因 Robot library 动态暴露方式产生大量误报；无法高置信判断时不报告。

实施记录（2026-08-05）：第 3～6 节已落地到 execution diagnostics、RPA runner、Windows UIA driver/protocol、Computer SDK、Robot Library 与 source-health validator。合同测试覆盖被处理的嵌套失败、成功运行不误报、diagnostics 磁盘一致性、UIA malformed response 的一次有界重试、大型 Chromium 形态 tree、capture scope/failure evidence 以及组合键、Robot IF 和 Python helper 健康检查。

## 7. P0：Skill 的最小 Robot 垂直切片门槛

- [x] 明确交互式 `run_python` 成功不能替代最终 Robot vertical slice 成功。
- [x] 第一次 `run_rpa` 必须选择一个最小 Robot Task，并完成一条从输入到可验证输出的业务闭环。
- [x] 最小 Task 成功前，禁止增加批量循环、分页、广泛恢复、最终提交或完整 happy-path orchestration。
- [x] 要求 Agent 将可独立验证的阶段拆成不同 Task 或 tag；具体业务名称由 Agent决定，不由 ADH scaffold 生成。
- [x] 推荐但不强制固定名称的阶段包括：初始化目标、处理一个项目、生成输出、提交输出和完整流程。
- [x] 完整流程只能在所有被依赖的最小 Task 分别通过后运行。
- [x] `init_rpa` 继续创建中性 workspace，不生成上述业务 Task。

## 8. P0：Skill 的失败取证和迭代规则

- [x] 将失败后的强制取证顺序写入主 Skill 和 `rpa-authoring.md`：
  1. 读取 `status`、`partial_effects` 和 `completed_action_count`；
  2. 读取 `diagnostics.event_excerpt`；
  3. 检查 excerpt 引用的 `diagnostics.artifacts`；
  4. excerpt 不足时读取 `diagnostics.log_ref` 指向的 JSONL 相关片段；
  5. 最后才观察当前桌面、形成假设并修改代码。
- [x] 明确新的 `run_python` Observation 只能描述当前桌面，不能替代失败瞬间的 Observation 和 Artifact。
- [x] 每轮修改前要求 Agent形成一个最小可验证假设，并只修改与该假设直接相关的内容。
- [x] 禁止一轮同时改变 selector、缩放、导航、重试和点击路径后运行完整流程。
- [x] 同一阶段连续两次没有取得实质进展时，由 Agent停止完整重跑，改用更小 Task、Observation fixture 或纯 helper 单元测试。
- [x] “是否是同一失败”由 Agent比较原始事件、失败 keyword 和证据；ADH 不提供自动 failure signature。

## 9. P0：Skill 的可重复运行状态合同

- [x] 执行环境合同除应用 identity、账号/session、资源、显示器和窗口外，必须包含可验证的初始 UI 状态和清理策略。
- [x] 每次 debug/final run 前枚举候选窗口，禁止通过宽泛的应用名或返回列表顺序直接选取目标。
- [x] 复用现有窗口时，必须聚焦、观察并验证当前资源、内容标记和相关配置。
- [x] 无法证明现有状态满足合同时，使用 ADH `Open App` 启动并拥有一个新窗口，或停止并修复前置状态。
- [x] 可见 GUI 应用必须通过 ADH 启动；不得使用 Robot `Start Process` 或 shell 启动后再绕回 ADH 操作。
- [x] shell/Process 仍用于 `Get-Clipboard`、文件读取、数据转换等不依赖可见桌面状态的步骤。
- [x] 修改缩放、窗口布局、显示模式等持久配置前记录原始值；teardown 恢复 RPA 自己修改的配置。
- [x] RPA 只关闭自己创建或明确拥有的窗口、弹层和资源，不清理用户已有窗口。
- [x] `partial_effects=true` 后必须先核对实际状态，只继续未完成部分，不得直接整段重跑。

## 10. P0：Skill 的错误透明性和重试边界

- [x] `Wait Until Keyword Succeeds` 只包装无副作用、范围明确的状态探测。
- [x] 禁止用重试包装点击、刷新、导航、提交、文件写入或其他具有副作用的动作。
- [x] 使用 `Run Keyword And Ignore Error` 后，如果最终仍失败，必须在最终错误中保留原始 `${message}` 和对应阶段。
- [x] 禁止把不同底层错误统一改写成没有原始上下文的泛化错误。
- [x] 每次恢复动作必须具有独立 postcondition；刷新或切换窗口不能仅凭动作完成视为恢复成功。
- [x] stale 只证明旧 ElementRef 不安全，不自动规定 semantic retry 或坐标 fallback；Agent根据新 Observation 和证据选择下一步。

实施记录（2026-08-05）：第 7～10 节已写入 canonical `skills/adh/SKILL.md` 和 `references/rpa-authoring.md`。主 Skill 保留不可跳过的 Robot 垂直切片、失败取证、环境状态合同和副作用重试边界；RPA reference 提供可执行的分阶段、迭代、清理和错误透明性细则。发布合同测试固定这些关键规则，防止后续打包时回退。

## 11. P0：Skill 的 OCR 桌面范围规则

- [ ] 调用全局 Text Extractor 快捷键前，重新验证源窗口 identity、前台状态和 display。
- [ ] 拖拽 OCR 区域前使用 Desktop Observation 或桌面截图确认区域没有被其他窗口、弹层或系统 UI 遮挡。
- [ ] 坐标必须来自当前运行、当前 display topology 和当前 Observation，不得复用探索坐标。
- [ ] 全局快捷键后重新枚举窗口，并从当前 overlay Observation 中定位语义复制按钮。
- [ ] OCR失败时优先检查失败时的 desktop/window 证据和剪贴板原文，不立即改变坐标、缩放或解析规则。
- [ ] OCR内容继续通过 PowerShell `Get-Clipboard -Raw` 读取；不启动临时编辑器，不引入 ADH OCR API。

## 12. P1：合同测试和真实评测

- [x] 增加嵌套失败被 Robot 重试或忽略后的 `run_rpa` 诊断合同测试。
- [x] 增加 MCP、CLI 和 `adh-rpa-run.json` diagnostics 一致性测试。
- [x] 增加常量组合键 validator 测试。
- [x] 增加 Robot IF 表达式和 Python undefined-name 健康检查测试。
- [x] 增加 UIA cache malformed response 有界重试测试。
- [ ] 在 clean VM 中覆盖预先存在的同应用窗口、多个候选窗口、持久配置和弹窗。
- [ ] 在多显示器 clean VM 中覆盖 OCR 源区域被另一个窗口遮挡的场景。
- [ ] Agent评测要求最小 Robot vertical slice 成功前完整流程运行次数为零。
- [ ] Agent评测要求同一阶段连续两次没有推进后，下一次必须选择更小 Task、fixture 或纯 helper 测试。
- [ ] 最终成功结果必须来自完整 Robot Task，并保留 canonical 日志、运行报告和最终成功截图。

## 12.1 P0：成功评测后的调用与上下文收敛

成功评测任务 `019fd0aa-5e85-7d93-83de-2cd27ccc6739` 持续约 32 分钟，执行了 16 次 `run_python`、13 次 `validate_rpa` 和 12 次 `run_rpa`。最终完整 RPA 约 64 秒完成，说明主要成本已经从桌面执行转移到 Agent 的源码迭代、重复验证和大对象上下文。

- [x] 取消 Skill 中“每次 `run_rpa` 前必须显式调用 `validate_rpa`”的机械要求；`run_rpa` 继续内部执行同一阻断性验证，显式验证用于集中编辑后、验证问题隔离和最终交付。
- [x] 将 `run_python` emitted 上下文预算收敛为 32 KiB；超限时返回有界预览、原始大小和 daemon 注册的完整 JSON ArtifactRef，不丢失原始 emitted 值。
- [x] 将默认 `diagnostics.event_excerpt` 上限从 12 条收敛为 8 条，并增加 MCP `read_log_events`，按 execution/event/parent identity 分页读取不经改写的 canonical JSONL 事件。
- [x] `ambiguous_selector` 返回最多 8 个紧凑候选差异，包括 automation/class identity、层级、bounds、states 和祖先摘要；SDK/Robot selector 可据此增加 `automation_id`、`class_name` 条件。
- [x] 增加按需 `Observation.element_details()`、`candidate_details()` 和 Robot `Get Element Details`，不扩大所有元素的默认 Observation 投影。
- [x] validator 对 `Find Element`、`Find Descendant`、`Get Element`、`Wait For Element` 产生的 `ElementRef` 执行高置信度属性检查；除 `snapshot_id`、`element_index` 外的直接属性访问以 `invalid_element_ref_attribute` 阻断。

本节不修改调试 Task 的状态机规则，也不增加性能报告；两项留待后续设计决策。

## 13. 实施顺序

1. 先完成原始失败事件导航、Artifact 汇总和 CLI/MCP/磁盘一致性。
2. 同步修改 Skill 的最小 vertical slice、失败取证和错误透明性规则。
3. 修复 UIA provider/cache Observation 偶发错误。
4. 补齐 capture scope metadata 和 OCR 桌面范围规则。
5. 补齐 validator 的组合键、Robot 表达式和 Python helper 健康检查。
6. 建立 clean VM 合同测试和端到端 Agent 评测。

## 14. 完成门槛

- `run_rpa` 顶层泛化失败仍能通过 bounded diagnostics 直接追溯到最近的底层原始失败和 Artifact。
- Agent在修改 RPA 前实际读取失败运行的 excerpt 和相关证据，不使用另一个探索窗口替代。
- 首次完整 RPA 运行前，至少一个最终 Robot 源码中的单项目垂直切片已成功。
- 同一阶段连续失败两次后不再继续完整重跑。
- 可重复运行的 RPA 能识别或隔离预先存在的窗口、弹窗、持久配置和部分副作用。
- OCR流程在多窗口和多显示器下能证明其 Desktop capture scope，并避免对被遮挡区域执行拖拽。
- validator 能在运行前发现确定性的 chord 语法错误和高置信源码健康问题。
- ADH 不输出 UI 业务原因、自动恢复方向或基于当前评测定制的诊断结论。
