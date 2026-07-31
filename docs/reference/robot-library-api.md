# ADH Robot Framework Library API Reference

状态：规范性

版本：随 `adh_version` 整体发布

实现：`adh.robot.ADHLibrary`

## 1. Runtime and architecture

Robot task 必须由 ADH 自带的固定 Python/Robot runner 执行：

```bash
adh rpa run tasks/invoice.robot --vars input.json
```

Agent host 已加载 ADH MCP 时应使用同一实现对应的 `init_rpa`、
`validate_rpa` 和 `run_rpa` 工具；CLI 仅作为 CLI-only host 的入口。

runner 从 `adh.exe` sibling install root 解析 embedded runtime，并验证 `adh_version + runtime_id`。不接受 `--python`、`--venv`、workspace overlay、user site 或外部 `PYTHONPATH`。

Robot library 直接复用 `adh.sdk.Computer` 并连接 daemon，不经过 Python Execution Service，也不创建 agent cell worker：

```text
Robot runner → ADHLibrary → Computer SDK → daemon → platform driver
```

Robot output 默认写入 `<ADH_DATA_ROOT>/robot-output/<run_id>`。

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
| `Get Window` | `window=None, app=None, title_contains=None, pid=None` | WindowRef |
| `Open App` | `app, args=None, wait_for_window=10s` | LaunchResult |
| `Open Web Page` | `url, browser=Microsoft Edge, wait_for_window=15s` | WindowRef |
| `Focus Window` | `window` | none |

### Observe and element

| Keyword | Arguments | Returns |
|---|---|---|
| `Observe Window` | `window, include_screenshot=True, include_tree=True, include_actions=False` | Observation |
| `Get Element` | `observation, index` | ElementRef |
| `Find Element` | `observation, role/name/value/ancestor selectors` | ElementRef |
| `Wait For Element` | `window, role/name/value/ancestor selectors, timeout=None, interval=400ms` | ElementRef |
| `Capture Screenshot` | `window` | ArtifactRef |
| `Save Artifact` | `artifact, destination` | destination path |

### Actions

| Keyword | Arguments | Returns |
|---|---|---|
| `Click Element` | `window, element, delivery=auto, verify=auto` | none |
| `Click Observed Point` | `window, observation, x, y, max_age=5s, delivery=auto, verify=none` | none |
| `Type Text` | `window, text, element=None, delivery=auto, verify=auto` | none |
| `Set Field Value` | `window, value, element, delivery=auto, verify=auto` | none |
| `Press Key` | `window, key, delivery=auto` | none |
| `Hotkey` | `window, keys, delivery=auto` | none |

`verify` 的类型、默认值和语义与 `computer-sdk-api.md` 完全一致。API 不接受 `path_hint`。

`Click Observed Point` 只用于瞬态控件在第一次 `stale_element` 后的坐标 fallback。`${observation}` 必须由当前运行刚刚截取，坐标必须从该观察的窗口截图边界、明确声明的目标相对几何规则或 agent 编写的纯计算 helper 重新计算。Robot 本身不会理解截图；不得把探索阶段的绝对坐标写入 task。关键字执行前检查观察年龄、窗口几何/DPI、显示器拓扑、前台窗口和截图边界，失败时以 `stale_observation` 终止且不点击。点击后必须验证独立业务后置条件。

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

## 6. Coordinates and dispatch

point/bounds 坐标为当前窗口截图实际像素，窗口左上角为原点。logical/physical screen coordinates 仅为 metadata/internal conversion。

action path 由 driver 自动选择并写入 event log；Robot keyword 不暴露平台 path override。

## 7. Events

Robot listener 按 `event-log-api.md` 写 `robot.run.*`、`robot.keyword.*`。调用 Computer SDK 的 keyword 产生关联 action child events。Agent 使用 canonical event chain 调试自己编写的 RPA source；ADH 不从该 event chain 自动生成业务代码。

## 8. Conformance

测试至少覆盖：固定 runner identity、session lifecycle、每个 keyword 的参数/返回值、ElementRef binding、action exception→keyword failure、Robot TRY recovery、coordinate contract、event parent-child、artifact output root，以及 CLI/MCP/Robot 共享 Computer SDK 语义 parity。
