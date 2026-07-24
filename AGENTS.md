# Repository instructions

## ADH skill development boundary

- The installed ADH skill is an end-user artifact for agents that execute desktop workflows. It is not an instruction source for developing or testing this repository, and repository-development tasks must not load or follow the installed skill merely because they concern ADH internals.
- The canonical skill source in this repository is `skills/adh`. Edit that source only when the requested change affects the shipped agent workflow; do not edit the installed copy under the user profile.
- Skill source changes take effect for executing agents only after the Windows `refresh` script installs the updated artifact. Until refresh completes and the Codex host or task reloads it, the installed skill may be stale.
- For ADH implementation work, use repository code, tests, design/reference documents, and the development wrappers as the authoritative development instructions.

## Windows native execution

- Codex 中执行桌面操作时，如果当前任务已经加载 ADH 的四个 MCP 工具，应优先通过 host-managed MCP 调用 ADH；不要从 Codex shell 沙箱绕回 `adh.exe` 命名管道。
- 如果 sandbox 内的 ADH CLI 返回 `sandbox_ipc_denied` 或命名管道 `os error 5`，不要启动第二个 daemon，也不要放宽 pipe ACL。改用已注册的 ADH MCP；必须验证 CLI、编译或 conformance 时，按原命令在沙箱外执行。
- `adh doctor` 对 `sandbox_ipc_denied` 的恢复动作是 `use_registered_mcp_or_run_cli_outside_sandbox`。只有普通 PowerShell/沙箱外 CLI 也不可达时，才按独立的 `daemon_unavailable` 排查 daemon。

- 本项目涉及 Rust 编译、Windows 原生进程、UIA、命名管道及公司安全软件。
- `cargo build/test/run`、`rustc`、`refresh.cmd`、ADH CLI/server 和 UIA 测试应优先在 Codex 沙箱外执行。
- 如果出现 `Access denied`、`Permission denied`、`EPERM`、`os error 5`、GUI/UIA 结果为空、子进程不可见，或者本应出现的云壳弹窗没有出现，首先按原命令在沙箱外重试，不要先修改代码或工具链。
- `link.exe` 的 `LNK1104: 无法打开文件 <target>.exe` 不能单独判定为云壳拦截。已确认该错误可能来自残留进程占用、并发链接或第三方文件扫描造成的瞬时锁竞争；应先检查目标 EXE 是否仍被进程占用，并保持同一 `native/windows/target` 路径重试。必要时使用 Cargo `-j 1` 降低链接并发并加入短暂重试间隔；不要运行 `cargo clean`、切换临时 target、修改代码或等待云壳审批来掩盖问题。
- 只有明确出现云壳弹窗、云壳拦截文案或对应安全软件事件时，才判定为云壳拦截；此时立即停止并等待用户点击“仍要运行”。没有明确云壳证据时继续排查实际错误，不要停下来要求用户审批。
