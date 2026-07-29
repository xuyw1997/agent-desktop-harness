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
  "adh_version": "0.1.0",
  "runtime_id": "adh-python-cp312-win-x64-0.1.0",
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
robot.keyword.start
robot.keyword.end
robot.keyword.error
robot.run.end
rpa.workspace.init
rpa.validate
rpa.package
```

Robot keyword event 使用 `actor=robot`、`entry_adapter=robot`、`cell_id=null`。调用 Computer SDK 的 keyword 将 action events 作为 child events，并通过 `parent_event_id` 关联 keyword event。

`rpa.workspace.init` 只记录 neutral scaffold metadata，不能包含从 session 推断的业务步骤。`rpa.validate` 和 `rpa.package` 记录 source manifest/hash、结果与问题摘要，不记录 secret 或完整 source。不存在 session-to-source generation event。

## 9. Ordering and durability

- 同一 session 内 event append 顺序是 canonical order。
- parent start 必须先于 child；parent end/error 必须晚于全部 child。
- writer flush policy 必须保证进程 crash 后最多丢失当前未完成 event，不得产生伪造 success。
- event id 单调性只用于排序辅助，不作为 wall-clock 时间。
- secret source/value 默认 redacted；完整 source 如保存，必须作为受控 artifact reference。

## 10. Conformance

Conformance 按 milestone profile 执行，不得用尚未进入该 milestone 的 consumer 阻塞前置交付：

- Windows M2/M3 profile：exact identity、cell/action parent-child 与 ordering、partial effects、policy deny、timeout、artifact reference、source/value redaction、crash durability、unknown-field handling。
- Robot profile：在 Robot library 进入对应 milestone 后，增加 Robot keyword mapping。
- RPA profile：在 agent-authored RPA 进入对应 milestone 后，增加 fixed runner/listener parent-child、failure evidence、validator 和 debug artifact conformance；不增加 session-to-source generator。

因此 Robot/RPA event tests 不进入 Windows first-usable M2 gate，但 schema 仍保留为后续规范定义。
