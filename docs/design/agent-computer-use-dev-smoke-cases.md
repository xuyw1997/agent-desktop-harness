# ADH Dev Smoke Cases 设计

状态：Windows alpha 设计定稿
适用：macOS / Windows、local dev / CI / release verify

## 1. 原则

- `tests/smoke/cases.yaml` 是 smoke inventory 的唯一事实源。
- CLI runner 与 CI 读取同一 registry；本文 case 表由 generator 自动生成，不人工维护第二套清单。
- 所有桌面操作均通过 Python code-first API。正式与开发模式都不提供 click/observe/type/scroll 等单动作命令。
- 开发诊断使用 `adh dev run_python --file <script>`；case runner 可调用同一 execution service，不通过 shell 拼接动作。
- dev/release 共用 `<ADH_DATA_ROOT>`；case 用独立 session id、fixture identity 和 cleanup 隔离。

## 2. Registry contract

路径：

```text
tests/smoke/cases.yaml
```

每个 case 必须包含：

```yaml
cases:
  - id: S1-03
    tier: S1
    platform: [windows]
    capabilities: [windows.observe, windows.action.click, windows.action.type_text]
    fixture: notepad
    script: tests/smoke/scripts/S1-03.py
    timeout: 60s
    cleanup: close_without_save
```

字段语义：

| 字段 | contract |
|---|---|
| `id` | 全局唯一、稳定；禁止复用已删除 id |
| `tier` | `S0` 环境、`S1` 核心闭环、`S2` fallback/边界 |
| `platform` | `macos`、`windows` 或二者 |
| `capabilities` | 来自 protocol capability registry；runner 在执行前检查 |
| `fixture` | 受控目标 app/数据集 identity |
| `script` | 通过 Python Execution Service 执行的 case script |
| `timeout` | case 总 timeout，不是用户 cancellation API |
| `cleanup` | registry 中已注册的幂等 cleanup strategy |

CI 校验 YAML schema、id 唯一性、capability 存在性、script/fixture/cleanup 可解析性。Markdown 表格由 `adh dev smoke docs --check` 生成并在 drift 时失败。

## 3. Runner CLI

```bash
adh dev smoke list --platform windows
adh dev smoke run S1-03
adh dev smoke run --tier S1 --platform windows
adh dev smoke run --registry tests/smoke/cases.yaml
adh dev run_python --file tests/smoke/scripts/S1-03.py
```

`adh dev smoke run` 是 registry orchestration 命令，不是桌面动作命令。runner 负责 doctor preflight、fixture、session、timeout、cleanup、result collection；实际桌面动作仍在 script 的 `computer.*` 调用中。

不允许：

```text
adh dev observe
adh dev click
adh dev type-text
adh dev scroll
adh dev screenshot
```

## 4. 标准 script 结构

```python
window = computer.get_window(app="Notepad")
before = computer.observe(window, include_tree=True, include_screenshot=True)
editor = before.element(12)
computer.click(window, element=editor)
computer.type_text(window, "ADH smoke test", element=editor)
after = computer.observe(window, include_tree=True)
assert "ADH smoke test" in after.tree
emit({"before": before.snapshot_id, "after": after.snapshot_id})
```

动作失败抛异常并停止后续语句。case 若有意验证恢复，必须在 script 中显式 `try/except`，并在继续前重新 observe。

## 5. Generated case inventory

以下表是 `tests/smoke/cases.yaml` 的生成视图；实现期不得手改表格。

| ID | Tier | Platform | Fixture | Purpose |
|---|---|---|---|---|
| S0-01 | S0 | all | none | install/runtime/DoctorReport exact identity |
| S0-02 | S0 | windows | none | daemon/driver/named-pipe readiness |
| S0-03 | S0 | macOS | TextEdit | signed app/TCC readiness |
| S1-01 | S1 | all | platform editor | observe with requested tree/screenshot artifacts |
| S1-02 | S1 | all | platform editor | ElementRef click/type/verify closed loop |
| S1-03 | S1 | windows | Notepad | UIA + screenshot + text input |
| S1-04 | S1 | windows | Calculator | bounded Python loop and semantic actions |
| S1-05 | S1 | all | platform editor | stale/missing snapshot recovery |
| S1-06 | S1 | all | platform editor | trusted Python import/file/subprocess capabilities |
| S1-07 | S1 | all | platform editor | CLI/MCP CellResult parity |
| S1-08 | S1 | all | platform editor | Robot direct SDK parity |
| S2-01 | S2 | windows | fallback fixture | background failure → foreground automatic fallback |
| S2-02 | S2 | windows | elevated fixture | UIPI policy denial |
| S2-03 | S2 | all | hanging script | timeout and descendant cleanup |
| S2-04 | S2 | all | snapshot fixture | 30m TTL / 128 LRU / action pin behavior |

## 6. Required assertions

### S0-01 identity

- `DoctorReport.adh_version` 等于 CLI/daemon/driver/worker 版本。
- `install.runtime_id` 等于 runtime manifest identity。
- 任一不一致时执行被拒绝，错误为 `version_mismatch` 或 `runtime_identity_mismatch`。
- `install_channel`、`install_root`、`runtime_id` 非空，`next_action` 无动作时为 `null`。

### S1 observe/action

- `include_tree/include_screenshot` 精确控制采集和 artifact 创建。
- bounds/point 使用窗口截图实际像素。
- `Observation.element(index)` 能引用完整 snapshot 中未出现在 compact view 的元素。
- 裸 element index 被拒绝。
- action 失败抛异常；未捕获时不执行后续 Python 语句。

### S1 Robot

- Robot 使用 ADH 固定 Python/Robot runner。
- keyword 直接进入 Computer SDK，不创建 cell context/worker。
- `ADHActionError` 映射为 Robot keyword failure。
- Robot event 符合 `docs/reference/event-log-api.md`。

### S2 timeout cleanup

v1 不暴露用户 cancellation。case 只验证服务端 timeout、worker crash 和 host-exit cleanup：已按下的键/鼠标按钮被释放，worker descendants 被 Job Object 清理，CellResult 如实报告 partial effects。

### S2 snapshot retention

- active snapshot 默认 TTL 30 分钟。
- 每 session 上限 128，超限 LRU eviction。
- action 执行期间 snapshot 被 pin。
- eviction 后 ElementRef 返回 `missing_snapshot`。
- artifact 独立保留默认 30 天。

## 7. Artifact 与数据目录

所有 case 输出写入：

```text
<ADH_DATA_ROOT>/sessions/<session_id>/
<ADH_DATA_ROOT>/smoke/<run_id>/
<ADH_DATA_ROOT>/robot-output/<run_id>/
```

其中 `<ADH_DATA_ROOT>`：

- macOS/Linux：`~/.adh`
- Windows：`%LOCALAPPDATA%\ADH`

case 不使用 `~/.adh-dev`、`%LOCALAPPDATA%\ADH Dev\sessions` 或 workspace 随机目录作为产品数据根。

## 8. CI gates

Windows alpha gate：

1. x64 runtime bundle 只构建一次，带 manifest/checksum。
2. ZIP/npm/release verify 消费同一个 bundle。
3. Windows real-machine/VM verify 强制通过 S0 与指定 S1 cases。
4. ARM64 在完整 CI、签名和真实机 smoke 就绪前标记 unavailable，不生成占位包。
5. capability inventory diff、case registry schema、generated docs drift 均为 blocking checks。

## 9. Completion criteria

一次 smoke run 必须产生 machine-readable result、canonical event log、必要 artifact references、cleanup result 与 runtime identity。Markdown 文本仅用于人类阅读，不作为 CI 或 RPA generator 的输入。
