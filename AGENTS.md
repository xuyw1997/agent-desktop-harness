# Repository instructions

## Windows native execution

- 本项目涉及 Rust 编译、Windows 原生进程、UIA、命名管道及公司安全软件。
- `cargo build/test/run`、`rustc`、`refresh.cmd`、ADH CLI/server 和 UIA 测试应优先在 Codex 沙箱外执行。
- 如果出现 `Access denied`、`Permission denied`、`EPERM`、`os error 5`、GUI/UIA 结果为空、子进程不可见，或者本应出现的云壳弹窗没有出现，首先按原命令在沙箱外重试，不要先修改代码或工具链。
- 如果云壳拦截程序，立即停止并等待用户点击“仍要运行”。
