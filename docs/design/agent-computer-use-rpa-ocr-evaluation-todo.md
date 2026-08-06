# ADH RPA OCR 评测改进 TODO

状态：已过时（Outdated，仅保留为历史记录）

创建时间：2026-08-03

最后更新：2026-08-05

> 本文对应早期 OCR 评测，后续实现、验收和优先级不再以本文为准。尚未完成且仍然有效的工作已经重新梳理到 [ADH RPA 调试效率改进 TODO](agent-computer-use-rpa-debugging-improvement-todo.md)。请勿继续向本文添加新任务或依据本文的旧实施顺序开发。

## 1. 背景

本文记录 RPA OCR Challenge 多轮真实 Agent 评测暴露出的 ADH 能力缺口和后续实现项。相关评测任务包括：

- `019fc6a8-c330-7543-a8b7-6d15213a0018`
- `019fc76f-bfe5-7af0-bd51-4e664cde7bc2`

最近一次评测持续约 34 分钟，Agent 连续执行 9 次 `run_rpa`，但每次都停在第一条发票下载链接之前，没有进入 Robot OCR。主要问题不是单次 ADH action 阻塞，而是：

- 公共 Observation 缺少结构化父子关系，Agent 被迫解析展示用 tree 文本；
- 同名瞬态链接在 semantic click 时出现 `stale_element`，坐标 fallback 的基础读取能力不完整；
- Python helper 失败时没有自动保存最后一次 Observation，导致 Agent 缺少真实失败证据；
- `run_rpa` 不能选择单个 task/tag，Agent 使用完整流程调试一个纯解析函数；
- skill 没有有效约束 Agent 先跑通最终 Robot 的最小垂直切片；
- RPA 源码工作区和 Codex 文件编辑沙箱没有稳定对齐。

## 2. 设计边界

本轮改进继续遵守以下边界：

- RPA 业务代码由 Agent 像 coding agent 一样自行编写、运行和调试；
- ADH 不从 session 或 action log 自动生成业务流程；
- 不引入 Playwright、Selenium 或浏览器插件；
- Robot Library 只提供与 Computer SDK 对齐的基础观察、查询、动作和诊断能力；
- 不恢复 `Open Web Page` 等高层浏览器业务方法；
- 不新增基于 role/name 自动猜测候选的 `click_live`；
- 不新增 `Click Observed Element`；坐标 fallback 使用可组合的 `Get Element Bounds/Center + Click Observed Point`。

## 3. P0：结构化元素层级

- [x] 将 native driver 已有的 `parent_index` 和 `depth` 暴露到公共协议与 Python SDK。
- [x] 将 `automation_id` 和 `class_name` 暴露到公共 `ElementSummary`。
- [x] 保证 `parent_index` 只引用同一 Observation 中的 element index。
- [x] 为 `Observation` 增加纯查询方法：
  - `parent(element)`
  - `ancestors(element)`
  - `descendants(element, ...)`
- [x] 为 Robot Library 增加 `Find Descendant`，支持在同一 Observation 中以祖先 `ElementRef`、role、name、value 和状态筛选后代。
- [x] 禁止调用方通过解析展示用 `Observation.tree` 的缩进来恢复公共元素层级。

验收标准：

- Agent 能先找到包含动态 ID 和 DueDate 的当前行，再在该行下找到唯一 `link`；
- 查询不依赖 tree 文本格式、持久化 index 或探索阶段 snapshot；
- 对双层 `gridcell` 和四个同名下载图标有 Windows Edge 集成测试。

## 4. P0：Observation 绑定的坐标基础能力

- [x] Python SDK 增加 `observation.element_bounds(element)`。
- [x] Python SDK 增加 `observation.element_center(element)`。
- [x] Robot Library 增加 `Get Element Bounds`。
- [x] Robot Library 增加 `Get Element Center`。
- [x] 上述方法必须验证：
  - `ElementRef.snapshot_id == Observation.snapshot_id`；
  - element index 存在且唯一；
  - bounds 非空，宽高大于零；
  - bounds 和 center 位于当前截图范围内；
  - 计算过程不重新读取 live UIA，也不做 role/name relocation。
- [x] bounds 不可用时返回稳定错误码 `element_bounds_unavailable`，并在 details 中说明原因。
- [x] 保留现有 `Click Observed Point` 作为唯一 Observation 绑定坐标点击动作。

推荐 Robot 组合：

```robot
${center}=    Get Element Center    ${observation}    ${element}
Click Observed Point
...    ${window}
...    ${observation}
...    ${center.x}
...    ${center.y}
...    max_age=5s
...    verify=none
```

验收标准：

- semantic click 第一次返回 `stale_element` 后，Agent 可以从新 Observation 中重新定位元素、读取中心点并执行受保护点击；
- 窗口、DPI、显示器、前台状态或 Observation 年龄变化时不发送点击；
- 点击后由 Agent 编写独立业务后置条件验证结果。

## 5. P0：任意 RPA 失败的证据保存

- [x] ADHLibrary 在每次 `Observe Window` 成功后记录当前 session/window 的最后 Observation。
- [x] Robot listener 在任意 keyword 或 task 以 `FAIL` 结束时检查是否已有 failure evidence。
- [x] 对 Python helper、Robot BuiltIn 和第三方纯计算 library 的失败，也保存最后 Observation。
- [x] 失败元数据统一写入 canonical `robot.failure.evidence` 事件，包括 window/session/snapshot identity、Robot task、keyword、source file、line 和 keyword stack。
- [x] `observation.json`、`tree.txt`（请求过 tree 时）和 screenshot（请求过 screenshot 时）作为该事件引用的 Artifact 保存。
- [x] 证据采集失败不得覆盖原始业务错误；采集错误写入 canonical event payload。
- [x] 同一次失败不得由 action、verification 和 listener 重复生成多组相同证据。
- [x] 删除重复的 `failure.json` 和 `adh-rpa-evidence.json`；运行摘要从 canonical event stream 派生。

验收标准：

- Python helper 抛出 `AssertionError` 时，`diagnostics.event_excerpt` 包含 `robot.failure.evidence`，并能解析到失败树和截图 Artifact；
- Agent 不需要依赖 HTML/XML 报告即可知道失败时的实际窗口和 Observation。

## 6. P0：元素状态和 bounds 语义

- [x] 设计决策：不新增 `bounds_status`、`has_bounds`、`intersects_screenshot` 或 `uia_offscreen` 公共字段，避免为每个 `ElementSummary` 增加重复状态和上下文开销。
- [x] 正常路径继续只公开现有 `bounds: Rect | None`；`Get Element Bounds/Center` 成功时直接返回 `Rect` 或 `Point`，不额外返回 `available` 状态。
- [x] bounds 无法安全使用时统一返回 `element_bounds_unavailable`，只在该次失败的 `details.reason` 中返回一个具体原因：
  - `provider_missing`
  - `invalid`
  - `outside_screenshot`
  - `screenshot_unavailable`
  - `snapshot_mismatch`
  - `element_not_found`
- [x] 明确定义并测试现有 `states` 的 UIA provider 语义：`enabled`、`visible`、`keyboard_focusable`、`focused` 只表示对应 provider 属性为 true；其中 `visible` 是 `IsOffscreen=false`，不得解释为“元素完整位于当前截图内”。
- [x] 增加 Observation 一致性回归测试：
  - tree-only 与 screenshot+tree 使用相同的元素层级、states、bounds 和结构稳定性协议；
  - 动态表格在连续 Observation 中重建 index 后，必须通过当前 parent/descendant 层级从双层 `gridcell` 和四个同名链接中重新找到唯一目标；
  - `structure_stable` 只代表结构拓扑稳定，不代表 name、value、bounds 或页面内容稳定。

验收标准：

- Agent 不再使用 `visible` 推断 React 节点是否属于当前数据版本或坐标是否安全；
- 正常 Observation 不因该设计增加公共状态字段；
- bounds 失败原因只在 `element_bounds_unavailable.details.reason` 中按需出现；
- tree-only 与 screenshot+tree 不因截图开关产生元素协议差异；
- 动态表格重新观察后不得复用旧 `ElementRef` 或 index；
- 同一页面连续观察出现差异时，能够区分结构变化、现有 provider 状态变化和 bounds 缺失/无效。

## 7. P1：可选择的 RPA 调试运行

- [x] MCP `run_rpa` 增加可选参数：
  - `task`
  - `include_tags`
  - `exclude_tags`
- [x] CLI `adh rpa validate/run` 提供完全一致的 task/tag 参数。
- [x] validator 对指定 task/tag 组合执行 fixed Robot dry-run 校验。
- [x] 运行结果和 `adh-rpa-run.json` 记录规范化后的 task 和 tag 过滤条件。

验收标准：

- Agent 可以先运行 `Single Invoice Smoke`，而不执行分页、完整循环和 CSV 上传；
- task/tag 过滤不改变固定 runtime、权限、artifact 或 cleanup 规则。

## 8. P1：导出 Observation fixture

当前 Windows runtime 已经将 Observation 相关数据持久化：event log 保存 session/snapshot/window/screen 和 artifact 引用，tree artifact 保存完整 elements，截图按 `include_screenshot` 单独保存；RPA 失败时还会生成完整 `observation.json`。本项不再新增一套 Observation 采集或底层持久化机制，而是在这些现有数据之上提供稳定的测试样本导出能力。

- [x] 增加 `Export Observation Fixture` Robot keyword 和对应 SDK 能力，将当前 Observation 已有的数据导出到显式授权的 RPA output/workspace 目录。
- [x] 导出过程复用现有 event、tree 和 screenshot artifact；已有数据完整时不得重新观察窗口、重新遍历 UIA 或重新截图。
- [x] fixture 使用版本化 JSON schema，将 Observation metadata、完整 elements、parent/depth、states、bounds、tree 以及所需 artifact 整理成可独立读取的样本。
- [x] fixture 必须是脱离内部 artifact retention 的持久副本，不能只保存可能在 30 天后失效的内部 artifact path 或 opaque artifact id。
- [x] fixture 只能作为纯计算 helper 的测试输入；其中的 snapshot identity、`ElementRef`、element index 和坐标均为历史证据，不得用于后续桌面 action。
- [x] 提供测试 helper，允许 Agent 直接加载 fixture，对真实 UIA 数据做毫秒级解析回归。

验收标准：

- Agent 可以从一次已有 Observation 导出一个自包含 fixture，不需要重新触发桌面采集；
- selector、结构遍历和纯解析函数可以在不启动真实应用、不执行桌面操作的情况下回归；
- 内部 artifact 被 retention 清理后，fixture 仍可完整读取；
- fixture 中的历史 `ElementRef`、snapshot 或坐标不能被误用于真实动作。

## 9. P1：结构化失败摘要

- [ ] `run_rpa` 返回稳定的 `failure` 对象，而不只返回 stdout、stderr 和报告路径。
- [ ] `failure` 至少包含：
  - task/keyword/source/line
  - error type/message
  - last completed action
  - window/session/snapshot identity
  - failure artifact paths
  - stable failure signature
- [ ] 相同 failure signature 应便于 Agent 判断多轮运行没有取得实质进展。

示例：

```json
{
  "failure": {
    "task": "Single Invoice Smoke",
    "keyword": "Challenge.Find Invoice Link",
    "source": "task.robot",
    "line": 130,
    "error_type": "AssertionError",
    "message": "expected one invoice link",
    "last_completed_action": "Focus Window",
    "snapshot_id": "snapshot_...",
    "signature": "Challenge.Find Invoice Link|AssertionError"
  }
}
```

## 10. P1：validator 源码健康检查

- [x] 拒绝无法按 UTF-8 解码的 Robot/Python/YAML/JSON 源文件。
- [x] 对 Unicode replacement character `U+FFFD` 报错。
- [x] 对 selector 或 UI 文本中的连续 `???` 报告 `possible_encoding_corruption`。
- [x] 对跨运行持久化 `snapshot_id` 或 `element_index` 继续报错。
- [x] 对 `Click Observed Point` 无法追溯到当前 Observation 或纯计算 helper 的情况报告问题。
- [x] 对明显未使用的 UI selector 结果提供 warning，不阻止合法运行。

## 11. Skill 和 Host 集成 TODO

以下项目不应实现成 ADH 高层业务 API，但必须进入发布 skill 和宿主集成规范：

- [ ] 交互式 `run_python` 成功不能视为最终 Robot vertical slice 成功。
- [ ] 第一次 `run_rpa` 必须只覆盖一个最小 Robot task，并实际完成一条业务记录。
- [ ] 探索、诊断、调试和最终 RPA 必须使用相同的应用、身份/session、资源、配置、显示器和窗口启动方式。
- [ ] 诊断只能使用失败 RPA 的 Observation/artifact，不能用另一个探索窗口替代。
- [ ] 同一 failure signature 连续两次未推进时停止完整重跑，改用 fixture、单元测试或更小 task。
- [ ] 每次 rerun 只验证一个明确修改，不同时更改 selector、状态过滤和点击策略。
- [ ] `init_rpa` 后立即用 Agent 的正常文件编辑工具执行一次可写性预检。
- [ ] 遇到 writable-root 或 `permission denied` 时先申请 scoped escalation。
- [ ] 禁止通过未经 UTF-8 验证的 here-string、shell pipe 或临时 patch 管道绕过文件权限。
- [ ] ADH MCP 创建文件成功不代表 Codex 文件编辑工具对该目录具有写权限。

## 12. 实施顺序

1. 暴露 `parent_index/depth`，实现结构化 descendant 查询。
2. 实现 `Get Element Bounds` 和 `Get Element Center`。
3. 为任意 Robot/helper 失败保存最后 Observation。
4. 明确状态和 bounds 语义，并补 Edge React 表格测试。
5. 为 `run_rpa` 增加 task/tag 选择和结构化失败摘要。
6. 增加 Observation fixture。
7. 增加 validator 编码和源码健康检查。
8. 更新 ADH skill、API 文档、设计文档和 clean-VM conformance。

## 13. 完成门槛

只有同时满足以下条件，本文 TODO 才能标记为完成：

- 最终 Robot 的单条发票 smoke 可以稳定完成下载、Win+Shift+T OCR、解析和结果验证；
- 同一份源码扩展到完整三页挑战时不依赖持久化 index、snapshot 或探索坐标；
- 同名链接第一次 semantic click stale 后，可以通过 bounds/center 和 `Click Observed Point` 完成安全 fallback；
- 任意 helper 失败都产生结构化失败摘要、Observation、tree 和截图证据；
- Agent 可以通过 task/tag 和 fixture 在不完整重跑挑战的情况下调试纯解析逻辑；
- 权限失败不会触发绕过沙箱或有损字符写入；
- clean Windows 11 VM 上完成单条 smoke、失败恢复和完整挑战回归。
