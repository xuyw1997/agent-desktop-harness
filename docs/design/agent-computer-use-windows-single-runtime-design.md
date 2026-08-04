# ADH Windows 单 Runtime 与仓库工作流设计

状态：Windows alpha 现行设计。ADH 只有一套正式 runtime。

## 1. 决策

Windows 本地开发、测试和正式安装共用同一种 production-shaped payload，且
系统中只运行一套正式 ADH identity。仓库操作由脚本表达，不再进入产品 CLI。

唯一 identity：

```text
install root: %LOCALAPPDATA%\Programs\ADH\payload
manifest: runtime-manifest.json
daemon pipe: \\.\pipe\adh-session-<sid>-<terminal-session>
driver pipe: \\.\pipe\adh-driver-session-<sid>-<terminal-session>
mutex: Local\ADH-Session-<sid>-<terminal-session>
```

Doctor 只报告 `mode=release`，install channel 只来自实际发布渠道，例如
`windows_installer`、`windows_zip` 或 `windows_npm`。不存在 dev channel、dev
manifest、dev pipe 或 unsigned-dev bypass。

## 2. 产品 CLI

产品 CLI 的执行面与 MCP tool 名完全一致：

```powershell
adh start_session
adh run_python --code <code>
adh run_python --file <path>
adh reset_python --session-id <id>
adh close_session --session-id <id>
```

产品诊断和生命周期命令保留在顶层：

```powershell
adh start
adh stop
adh status
adh doctor --json
adh windows driver-status --json
adh windows restart-daemon
adh windows restart-driver
adh windows repair-pipe
```

## 3. 仓库脚本

开发者使用 `scripts/windows`：

```powershell
scripts\windows\build.cmd
scripts\windows\refresh.cmd
scripts\windows\check.cmd
scripts\windows\smoke.cmd validate
scripts\windows\smoke.cmd run --tier S1 --platform windows
scripts\windows\benchmark.cmd
scripts\windows\repl.cmd
```

`build` 生成并验证 canonical release-shaped payload。`refresh` 使用同级 staging
和 backup 目录替换正式 payload：先停止旧 runtime，再交换目录、启动并执行
Doctor；失败时恢复旧 payload。所有可删除或移动路径必须先验证位于
`%LOCALAPPDATA%\Programs\ADH` 内。

refresh 默认调用原子 `adh install agent`，确保正式 payload、用户目录中的 skill 和
Codex MCP 注册始终同步。现有 `-RegisterAgent` 参数继续兼容但不再必需；只有明确执行
payload-only 刷新且要求保留现有 agent host 配置时，才使用
`-SkipAgentRegistration`。

修改记录（2026-08-03）：将 agent integration 注册改为 refresh 默认步骤，修复
payload 已更新但用户目录中的 skill 仍为旧版本的问题。

## 4. Smoke 与 clean VM

Smoke inventory 仍以 `tests/smoke/cases.yaml` 为唯一事实源。仓库 smoke 脚本
直接使用 payload 随附的固定 Python 和 base packages，因此 clean VM 不需要
系统 Python。发布 payload 包含 registry、fixture、cleanup、script 和 resource，
package/remote installer gate 通过同一个脚本运行 S0/S1。

## 5. RPA

`adh rpa init` 只建立中性 workspace，不生成业务步骤。agent 直接编写和调试
Robot 源码，并使用 `adh rpa validate/run/package` 完成验证、运行和确定性打包。

## 6. 验收

- Python 全量 contract/unit tests 通过；
- Windows Rust workspace `cargo check` 与 `cargo test` 通过；
- CLI execution command set 与 MCP tool inventory 精确相等；
- Windows 实现和发布 payload 中不存在第二套 dev identity；
- release verifier、installer gate 和 smoke gate 使用同一个 runtime manifest。
