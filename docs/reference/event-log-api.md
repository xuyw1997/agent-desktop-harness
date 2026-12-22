# ADH Event Log API Reference

状态：规范性

版本：随 `adh_version` 整体发布

消费者：timeline/report、agent RPA debugging、Robot listener、diagnostics

## 1. Version identity

Event log 不维护独立 schema/contract version。每条 event 必须携带当前 `adh_version` 与 `runtime_id`；producer 和 consumer 必须完全匹配二者，否则以 `version_mismatch` 或 `runtime_identity_mismatch` 拒绝消费。

Agent 和 RPA diagnostics 只能把本文定义的 canonical JSONL 作为动作执行证据。CLI 文本、stdout、driver trace 和平台私有 debug log 不是兼容的执行事实来源。ADH 不从这些 events 自动生成业务 RPA source。

## 2. EventEnvelope

每行是一个 UTF-8 JSON object：

```json
{
  "adh_version": "0.1.10",
  "runtime_id": "adh-python-cp312-win-x64-0.1.10",
  "execution_id": "cell_42",
  "event_id": "evt_000042",
  "session_id": "s_001",
  "timestamp": "2026-07-14T08:20:33.123Z",
  "kind": "action.end",
  "actor": "agent_python",
  "entry_adapter": "cli",
  "cell_id": "cell_42",
  "parent_event_id": "evt_000040",
  "payload": {},
  "artifacts": []
}
```

| Field | Type | Rule |
|---|---|---|
| `adh_version` | string | exact ADH release version |
| `runtime_id` | string | exact installed runtime identity |
| `execution_id` | string/null | 一次 Python cell 或 RPA run 的统一诊断 identity |
| `event_id` | string | session 内唯一、不可复用 |
| `session_id` | string | unified desktop/Python execution session identity |
| `timestamp` | RFC 3339 string | UTC、毫秒精度 |
| `kind` | enum string | 本文注册的 event kind |
| `actor` | enum string | `agent_python`, `robot`, `system`, `user` |
| `entry_adapter` | enum/null | `cli`, `mcp`, `robot`, `internal` |
| `cell_id` | string/null | Python cell identity |
| `parent_event_id` | string/null | action child event 指向 cell/Robot keyword parent |
| `payload` | object | kind-specific DTO |
| `artifacts` | ArtifactRef[] | 外置大对象引用；与 Computer SDK 使用同一 DTO |

未知字段必须忽略；未知 `kind` 可保留并跳过，但 exact `adh_version/runtime_id` 检查不能跳过。

## 3. ArtifactRef

```json
{
  "id": "img_12",
  "kind": "image",
  "media_type": "image/png",
  "path": "sessions/s_001/snapshots/snap_12/screenshot.png",
  "sha256": "<hex>",
  "size_bytes": 123456,
  "redacted": false,
  "truncated": false
}
```

`path` 相对于 `<ADH_DATA_ROOT>`，不得写 install root 或临时绝对路径。artifact 默认 retention 30 天，与 active snapshot TTL 独立。

## 4. Python cell events

Event kinds：

```text
python.cell.start
python.cell.end
python.cell.error
python.cell.timeout
python.worker.reset
```

`python.cell.start` payload：

```json
{
  "worker_generation": 3,
  "source_hash": "sha256:...",
  "source_summary": "for-loop: computer.scroll",
  "timeout_ms": 30000
}
```

`python.cell.end/error/timeout` payload：

```json
{
  "status": "error",
  "completed_action_count": 4,
  "has_side_effects": true,
  "partial_effects": true,
  "child_event_ids": ["evt_101", "evt_102"],
  "error": {
    "code": "action_failed",
    "message": "...",
    "retryable": true,
    "recovery": "observe"
  },
  "duration_ms": 842
}
```

v1 没有 `cancelled` cell status/event，也没有 approval event。

## 5. Action child events

只有有副作用的 Computer method（包括 `launch_app`、`click`、`type_text`、`press_key`、`scroll`）产生 `action.start`，并以 `action.end` 或 `action.error` 结束。discovery method 不伪装成 action；`observe` 使用第 6 节独立事件。action events 是 agent 调试 RPA、判断 partial effects 和修复 source 的主要执行事实。

Windows trusted control indicator（更新：2026-08-14 14:22:04 +08:00）额外产生以下 system lifecycle events：

```text
control_indicator.shown
control_indicator.hidden
control_indicator.idle_timeout
control_indicator.user_stop
```

`shown` 在 control episode 第一个 `action.start` 之前记录；`hidden` 表示最后一个 active episode 因 session close 正常结束；`idle_timeout` 表示 session 无 active cell/lease 且连续 5 分钟没有 activity，因此仅隐藏提示层。`idle_timeout` 必须携带 `idle_timeout_ms=300000` 和 `session_closed=false`，不能伪装成 session close。这三类事件不计入 completed action，不参与 `has_side_effects` 或 `partial_effects` 计算。

```json
{
  "kind": "action.end",
  "parent_event_id": "evt_cell_start",
  "payload": {
    "method": "click",
    "source_span": {"start_line": 3, "end_line": 3},
    "control_context": [
      {"kind": "for", "loop_id": "loop_1", "iteration": 0, "bound": 4}
    ],
    "input": {
      "delivery": "auto",
      "target": {"snapshot_id": "snap_12", "element_index": 12}
    },
    "resolved_target": {
      "window_id": "w_1",
      "snapshot_id": "snap_12",
      "element_index": 12,
      "role": "button",
      "name": "Save",
      "bounds": {"x": 100, "y": 200, "width": 80, "height": 30}
    },
    "dispatch": {
      "attempted_paths": ["windows.uia.invoke"],
      "rejected_paths": [],
      "action_path": "windows.uia.invoke",
      "fallback_used": false
    },
    "outcome": {
      "ok": true,
      "verified": true
    },
    "duration_ms": 184
  }
}
```

public `ActionResult` v1 只返回成功；action 失败抛异常。rejection/fallback/foreground/input details 仍可完整记录在 event payload，但不是 public ActionResult contract。

## 6. Observe 与 snapshot events

```text
observe
snapshot.evicted
artifact.created
artifact.deleted
```

`observe` 记录请求的 include flags、实际采集项、snapshot id、element/raw-node counts 和 artifact references。`snapshot.evicted` reason 为 `ttl` 或 `lru`；action pin 期间不得出现 eviction。

## 7. Policy events

```text
policy.denied
```

payload 包含 action method、resolved target summary、deny code 和 recovery。v1 policy 只有 allow/deny；不定义 approval requested/granted/denied 事件。

## 8. Robot events

```text
robot.run.start
robot.run.summary
robot.suite.start
robot.suite.end
robot.task.start
robot.task.end
robot.keyword.start
robot.keyword.end
robot.keyword.error
robot.run.end
robot.failure.evidence
robot.cleanup.window
rpa.workspace.init
rpa.validate
```

Robot keyword event 使用 `actor=robot`、`entry_adapter=robot`、`cell_id=null`。同一次运行共享 `execution_id=run_id`。调用 Computer SDK 的 keyword 将 `action.start/end/error` 作为 child events，并通过 `parent_event_id` 关联 keyword event。

`robot.failure.evidence` payload 保存 task、keyword、source、line、keyword stack、session/window/snapshot identity 和证据采集错误；Observation、Tree 和截图通过 `artifacts` 引用，不再重复写 `failure.json`。`robot.run.summary` 是同一事件流内的派生终结事件，保存 completed action、partial effects 和 cleanup 摘要。

`rpa.workspace.init` 只记录 neutral scaffold metadata，不能包含从 session 推断的业务步骤。`rpa.validate` 记录 source manifest/hash、结果与问题摘要，不记录 secret 或完整 source。不存在 package event，也不存在 session-to-source generation event。

### 8.1 Physical streams and derived outputs

主流程的 daemon-owned canonical stream 按 UTC 日期写入 `<ADH_DATA_ROOT>/logs/events/YYYY/MM/DD/events-YYYYMMDD.jsonl`。daemon 在每次 append 时根据当前 UTC 日期选择分区，因此跨 UTC 午夜不需要重启；历史分区不覆盖，本阶段不压缩。RPA 的 `output_dir` 是输出根目录，每次运行在其下创建 `YYYY/MM/DD/YYYYMMDDTHHMMSS.mmmZ-<run_id>/adh-rpa-events.jsonl`，同一输出根连续运行不会覆盖既有事件、Robot 报告或失败 Artifact。两类 stream 使用完全相同的 envelope、event kind、identity、parent-child 和 ArtifactRef 合同；物理位置和分区策略不同不构成两套证据语义。

`adh-rpa-run.json`、Robot `output.xml`、`log.html` 和 `report.html` 是从执行结果生成的摘要或表现层，不是 canonical execution fact。不得生成 `adh-rpa-evidence.json`，也不得把 `failure.json` 作为并行元数据来源。

## 9. Failure diagnostics projection

`run_python` 和 `run_rpa` 在失败、超时或 `partial_effects=true` 时返回同形 `diagnostics`：

```json
{
  "execution_id": "cell_42",
  "session_id": "s_001",
  "cell_id": "cell_42",
  "failure_event_id": "evt_000042",
  "event_excerpt": [],
  "artifacts": [],
  "log_ref": {
    "kind": "jsonl",
    "media_type": "application/x-ndjson",
    "path": "..."
  }
}
```

`event_excerpt` 最多返回 8 条事件。失败的 RPA 优先保留最终未处理失败、同一 Task 中最近且最深的底层 keyword failure、不同原始消息的最近失败、对应父链、failure evidence 与 artifact events，并在容量允许时加入最近一次 Observation、最后完成的 action、Task terminal 和 cleanup。被 Robot 控制结构处理过的失败仍保留在 canonical JSONL；只有最终运行失败时才用于失败导航，最终成功的运行不会因此产生 `failure_event_id`。被选中的 event 原样返回，不改写 envelope 或 payload、不总结原因、不生成恢复建议。大对象不进入 excerpt，只通过 ArtifactRef 返回；`diagnostics.artifacts` 只汇总日志中已经存在并被 excerpt 关联的 Artifact，不触发新的观察或截图。

MCP `run_rpa`、CLI `adh rpa run --json` 和 `adh-rpa-run.json` 使用同一 runner 结果与 diagnostics 投影，因而提供一致的 execution identity、failure navigation、action count 和 partial-effects 字段。一次 execution 跨 UTC 午夜时，diagnostics 按 identity 合并相邻分区，并通过 `log_ref.kind=jsonl_segments` 返回涉及的有序 `paths`。Agent 先读 bounded projection 和相关 Artifact；不足以判断时，继续读取 `log_ref` 指向的 canonical JSONL，并按 execution/cell/event identity 过滤。只有事实指向 runtime、driver、worker、installation 或 crash 层时，才读取对应的 runtime diagnostics。

MCP `read_log_events` 接受 JSONL path，并可按 `execution_id`、`event_id`、`parent_event_id` 过滤。它默认从最新匹配事件向前返回最多 20 条原始事件；把 `page.previous_cursor` 作为下一次 `cursor` 可继续读取更早事件。单页最多 50 条，工具不重写 payload、不总结原因，也不产生恢复建议。

## 10. Ordering and durability

- 同一 session 内 event append 顺序是 canonical order。
- parent start 必须先于 child；parent end/error 必须晚于全部 child。
- writer flush policy 必须保证进程 crash 后最多丢失当前未完成 event，不得产生伪造 success。
- event id 单调性只用于排序辅助，不作为 wall-clock 时间。
- secret source/value 默认 redacted；完整 source 如保存，必须作为受控 artifact reference。

## 11. Conformance

Conformance 按 milestone profile 执行，不得用尚未进入该 milestone 的 consumer 阻塞前置交付：

- Windows M2/M3 profile：exact identity、cell/action parent-child 与 ordering、partial effects、policy deny、timeout、artifact reference、source/value redaction、crash durability、unknown-field handling。
- Robot profile：在 Robot library 进入对应 milestone 后，增加 Robot keyword mapping。
- RPA profile：在 agent-authored RPA 进入对应 milestone 后，增加 fixed runner/listener parent-child、failure evidence、validator 和 debug artifact conformance；不增加 session-to-source generator。

因此 Robot/RPA event tests 不进入 Windows first-usable M2 gate，但 schema 仍保留为后续规范定义。
