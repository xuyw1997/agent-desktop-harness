# ADH RPA Challenge Input Forms 后续挑战设计

状态：后续挑战目标；不阻塞 Stage 13 Agent-Authored RPA Alpha

日期：2026-07-29

本文定义 `RPA Challenge - Input Forms` 的后续 showcase 和验收目标。Stage 13
的首个真实网页 gate 使用更小的百度搜索 smoke；只有该 smoke、RPA authoring
工具链和 web semantic backend 稳定后，才推进本挑战。

## 1. 目标

由 agent 像 coding agent 一样从空白 workspace 编写、运行和调试 RPA 源码：

1. 使用可见浏览器打开 `https://www.rpachallenge.com/`。
2. 从网页下载 Excel 到明确授权的本地目录。
3. 读取并校验 Excel 中的 10 条输入记录。
4. 点击 `Start` 后完成 10 轮动态表单填写。
5. 每轮都按字段语义重新定位控件，不依赖字段在页面中的排列位置。
6. 最终结果为 10/10，正确率 100%，并保存可审计的运行证据。

ADH 不包含该网站的硬编码流程，也不根据探索 session 自动生成业务源码；业务
循环、字段映射、等待、恢复和断言均由 agent 编写。

## 2. 不作为当前 Alpha Gate

本挑战不阻塞 Stage 13 Alpha，原因包括：

- 同时引入浏览器下载、本地 XLSX、动态字段、10 轮副作用和外部站点稳定性；
- 失败发生在提交边界时，需要显式处理“本轮是否已经提交”的不确定状态；
- 外部网站变化或网络故障不应阻塞基础 RPA authoring 工具链交付。

Stage 13 的当前 web gate 只要求打开百度、输入参数化关键词、提交搜索并验证结果页。

## 3. 前置能力

- `ADHLibrary`、fixed Robot runner/listener、validator，以及 MCP `init_rpa` / `validate_rpa` / `run_rpa`；
- 可见 Edge attach、导航和 DOM/accessibility observation；
- 基于 label/name/role 的 fresh semantic selector；
- web `set value`、`click` 和提交后的状态验证；
- 浏览器下载和授权目录内的文件发现；
- release-locked XLSX parser，或等价的受控 Excel 读取 helper；
- 有 deadline、轮询间隔和失败证据的异步页面等待。

浏览器 chrome 和系统文件对话框走 desktop backend；网页内容走 web semantic
backend。两条 action path 必须写入同一 canonical event chain。

## 4. 输入和输出合同

建议输入：

```yaml
base_url: https://www.rpachallenge.com/
download_dir: ./work/downloads
expected_rounds: 10
page_timeout_seconds: 20
```

建议输出：

```yaml
completed_rounds: 10
expected_rounds: 10
accuracy_percent: 100
result: passed
source_file: ./work/downloads/challenge.xlsx
```

下载目录、输出目录和允许访问的本地文件必须进入 task permission manifest；源码、
defaults、日志和 package 中不得包含用户 secret。

## 5. Excel 字段映射

Agent 必须按表头语义映射，不按列号或网页控件顺序映射：

| Excel 字段 | 网页字段语义 |
|---|---|
| `First Name` | First Name |
| `Last Name` | Last Name |
| `Company Name` | Company Name |
| `Role in Company` | Role in Company |
| `Address` | Address |
| `Email` | Email |
| `Phone Number` | Phone Number |

运行前必须拒绝缺失表头、重复表头、空记录或记录数不符合 task contract 的输入，
不能进入部分填写后才发现数据结构错误。

## 6. Agent-Authored 执行流程

1. 打开或复用目标可见浏览器，导航到 `base_url`。
2. 等待 `Download Excel` 和 `Start` 进入可操作状态。
3. 下载 Excel，等待下载完成并验证文件处于授权目录。
4. 由 agent-authored Python helper 解析 Excel，完成字段和记录数预校验。
5. 点击 `Start`，等待第 1 轮表单 ready。
6. 对每条记录重新按 label/name/role 解析 7 个字段，填写并验证当前值。
7. 提交当前轮，等待 round counter 前进或最终结果出现后再处理下一条。
8. 第 10 轮后读取结果，断言完成数和正确率，输出 final evidence。

禁止使用：

- screenshot/screen 绝对坐标；
- `Tab N`、固定控件顺序或 `nth item`；
- 探索 session 中的 `snapshot_id`、`element_index` 或 transient DOM id；
- 不检查当前 round 的整段盲目重放。

## 7. 页面等待和截图

等待循环必须有明确 deadline、250–500 ms 轮询间隔和 ready 条件。轻量轮询使用
`include_screenshot=False`；只在页面 ready、最终成功或超时诊断时采集截图。

`window appeared`、元素总数或一次 action 返回成功都不等于页面 ready。每轮提交后
至少验证以下条件之一：

- round counter 已从 N 前进到 N+1；
- 当前表单已重排并进入下一轮 ready 状态；
- 第 10 轮后最终结果面板已出现。

禁止无 `sleep` 的 busy polling，也不能为了等待而连续向 Agent 输出加载中的截图。

## 8. 失败和恢复

- 填写前失败：保留当前 round，修复后只重试未完成字段。
- 填写中失败：重新观察本轮真实字段值，避免重复覆盖已确认字段。
- 提交后状态不明：先读取 round/result 状态；未确认前不得再次点击 Submit。
- 外部网站或网络失败：返回独立的 environment failure，不伪装成 selector failure。
- 任意 partial effects：报告 completed actions、当前记录索引、round 和 failure artifacts。

## 9. 测试分层

1. 静态合同：拒绝临时 selector、坐标、未授权路径和缺失字段映射。
2. 确定性 fixture：使用固定 Excel 和受控网页 fixture 验证 10 轮动态排列。
3. Live showcase：在 clean VM 上连接真实网站并下载真实 Excel，不作为每次 CI 的
   强制 gate。

确定性 fixture 与 live site 使用同一 task source 和 selector 语义，只允许通过
variables 切换 base URL、下载目录和 timeout。

## 10. Exit Gate

- Agent 从 neutral scaffold 编写业务源码，并至少完成一次失败诊断、源码修改和成功 rerun；
- 本地 Excel 预校验和 7 个字段的语义映射有自动化测试；
- 10 轮中字段任意重排仍全部填写正确；
- 最终结果为 10/10、100%；
- task source 中不存在坐标、Tab 次数、nth item 或 ephemeral selector；
- 每轮提交都有 round advancement evidence，超时不会重复提交；
- 运行报告包含下载、解析、每轮提交和最终结果的 canonical event/artifact chain。
