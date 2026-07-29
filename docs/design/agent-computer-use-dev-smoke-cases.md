# ADH Dev Smoke Cases 设计

状态：Windows alpha 设计定稿
适用：macOS / Windows、local dev / CI / release verify

## 1. 原则

- `tests/smoke/cases.yaml` 是 smoke inventory 的唯一事实源。
- CLI runner 与 CI 读取同一 registry；本文 case 表由 generator 自动生成，不人工维护第二套清单。
- 所有桌面操作均通过 Python code-first API。正式与开发模式都不提供 click/observe/type/scroll 等单动作命令。
- 桌面诊断使用 `adh run_python --file <script>`；registry orchestration 由仓库 smoke 脚本负责，不通过 shell 拼接动作。
- dev/release 共用 `<ADH_DATA_ROOT>`；case 用独立 session id、fixture identity 和 cleanup 隔离。

## 2. Registry contract

路径：

```text
tests/smoke/cases.yaml
```

仓库中的 bootstrap registry 使用 JSON-compatible YAML 1.2 子集，因此在 pinned third-party packages 尚未 stage 时也能用 Python 标准库验证；它仍是合法 YAML。fixture 和 cleanup 分别注册在同目录的 `fixtures.json` 与 `cleanups.json`。

每个 case 必须包含：

```yaml
cases:
  - id: S1-03
    name: Windows Notepad closed loop
    tier: S1
    platform: [windows]
    capabilities: [windows.observe, windows.action.click, windows.action.type_text]
    fixture: notepad
    script: tests/smoke/scripts/S1-03.py
    timeout: 60s
    cleanup: close_without_save
    executor: python_cell
    description: Exercise UIA observation and text input in Notepad.
```

字段语义：

| 字段 | contract |
|---|---|
| `id` | 全局唯一、稳定；禁止复用已删除 id |
| `name` | 稳定的人类可读短名称 |
| `tier` | 短期 registry 仅使用 `S0` 环境和 `S1` 核心闭环 |
| `platform` | `macos`、`windows` 或二者 |
| `capabilities` | 来自 protocol capability registry；runner 在执行前检查 |
| `fixture` | 受控目标 app/数据集 identity |
| `script` | 通过 Python Execution Service 执行的 case script |
| `timeout` | case 总 timeout，不是用户 cancellation API |
| `cleanup` | registry 中已注册的幂等 cleanup strategy |
| `executor` | `python_cell/runner_probe/adapter_parity` |
| `description` | 用例目标和通过意图，不作为机器断言来源 |
| `resources` | 可选的 Robot task、fixture data 等额外输入；registry validator 必须验证路径 |

CI 校验 YAML schema、id 唯一性、capability 存在性、script/fixture/cleanup 可解析性。Markdown 表格由 `scripts/windows/smoke.cmd docs --check` 校验并在 drift 时失败。

## 3. Runner CLI

```bash
scripts/windows/smoke.cmd list --platform windows
scripts/windows/smoke.cmd validate
scripts/windows/smoke.cmd docs --check
scripts/windows/smoke.cmd run S1-03
scripts/windows/smoke.cmd run --tier S1 --platform windows
scripts/windows/smoke.cmd run --registry tests/smoke/cases.yaml
adh run_python --file tests/smoke/scripts/S1-03.py
```

`scripts/windows/smoke.cmd run` 是 repository registry orchestration，不是产品桌面动作命令。runner 负责 doctor preflight、fixture、session、timeout、cleanup、result collection；实际桌面动作仍在 script 的 `computer.*` 调用中。

Stage 6 已实现 registry 的 `list/validate/docs --check`、case resolution 与真实 `run`。Windows runner 统一通过共享 Python Execution Service 执行 `runner_probe`、`python_cell` 和 `adapter_parity`，并负责 real-app fixture、精确 window id、timeout、cleanup 与 machine-readable result；不得回退到同 ID 的旧 macOS hard-coded case。

不允许：

```text
产品 CLI 单动作命令
第二套开发 runtime 命令
独立 smoke 产品子命令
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
| S1-06 | S1 | all | platform editor | trusted Python import/file/subprocess capabilities |
| S1-07 | S1 | all | platform editor | CLI/MCP CellResult parity |

## 6. Required assertions

### S0-01 identity

- `DoctorReport.ready=true` 且不存在 error issue；CLI、daemon、driver、worker、runtime manifest 必须分别探测并报告相同 `adh_version + runtime_id`，不得把同一个 manifest 值复制成五份证据。
- `install.runtime_id` 等于 runtime manifest identity；runner 通过 `ADH_SMOKE_COMPONENT_IDENTITIES` 提供五个独立 component probes。
- 任一不一致时执行被拒绝，错误为 `version_mismatch` 或 `runtime_identity_mismatch`。
- `install_channel`、`install_root`、`runtime_id` 非空，`next_action` 无动作时为 `null`。

### S1 observe/action

- `include_tree/include_screenshot` 精确控制采集和 artifact 创建。
- bounds/point 使用窗口截图实际像素。
- `Observation.element(index)` 能引用完整 snapshot 中未出现在 compact view 的元素。
- 裸 element index 被拒绝。
- action 失败抛异常；未捕获时不执行后续 Python 语句。
- `S1-07` 是成功路径：CLI/MCP 都必须 `status=ok`、至少完成一个预期动作、无 error/partial effects，且所有 child event ids 能在各自 canonical event log 中解析；两个 adapter 同时失败不得算 parity 通过。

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

一次 smoke run 必须产生 machine-readable result、canonical event log、必要 artifact references、cleanup result 与 runtime identity。Markdown 文本仅用于人类阅读，不作为 CI 或 agent RPA debugging 的执行事实。
