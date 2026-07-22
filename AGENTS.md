# Repository instructions

## Windows native execution

- 本项目涉及 Rust 编译、Windows 原生进程、UIA、命名管道及公司安全软件。
- `cargo build/test/run`、`rustc`、`refresh.cmd`、ADH CLI/server 和 UIA 测试应优先在 Codex 沙箱外执行。
- 如果出现 `Access denied`、`Permission denied`、`EPERM`、`os error 5`、GUI/UIA 结果为空、子进程不可见，或者本应出现的云壳弹窗没有出现，首先按原命令在沙箱外重试，不要先修改代码或工具链。
- `link.exe` 的 `LNK1104: 无法打开文件 <target>.exe` 不能单独判定为云壳拦截。已确认该错误可能来自残留进程占用、并发链接或第三方文件扫描造成的瞬时锁竞争；应先检查目标 EXE 是否仍被进程占用，并保持同一 `native/windows/target` 路径重试。必要时使用 Cargo `-j 1` 降低链接并发并加入短暂重试间隔；不要运行 `cargo clean`、切换临时 target、修改代码或等待云壳审批来掩盖问题。
- 只有明确出现云壳弹窗、云壳拦截文案或对应安全软件事件时，才判定为云壳拦截；此时立即停止并等待用户点击“仍要运行”。没有明确云壳证据时继续排查实际错误，不要停下来要求用户审批。
