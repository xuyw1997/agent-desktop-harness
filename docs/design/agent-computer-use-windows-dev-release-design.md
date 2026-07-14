# ADH Windows Dev、Smoke 与发布设计

日期：2026-07-09

本文定义 Windows 端开发、诊断、冒烟和发布落地。它补齐 macOS 文档已经细化到 `ADH Dev.app` / onboarding / release gate 后，Windows 侧缺少的同等工程层次。

本文不定义 UIA/HWND/WGC 细节；那些分别见：

- `agent-computer-use-windows-platform-design.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-dispatch-design.md`
- `agent-computer-use-python-runtime-packaging-design.md`

## 1. Dev identity

Windows dev runtime 使用独立身份：

```text
Install path:
  %LOCALAPPDATA%\ADH Dev

Executables:
  %LOCALAPPDATA%\ADH Dev\adh.exe
  %LOCALAPPDATA%\ADH Dev\adh-python-worker.exe
  %LOCALAPPDATA%\ADH Dev\adhd.exe
  %LOCALAPPDATA%\ADH Dev\adh-windows-driver.exe

Pipe:
  \\.\pipe\adh-dev-session-{user-sid}

Logs:
  <ADH_DATA_ROOT>\logs

Data:
  <ADH_DATA_ROOT>

Embedded Python:
  %LOCALAPPDATA%\ADH Dev\python-runtime

Sessions:
  <ADH_DATA_ROOT>\sessions
```

Dev identity 不要求 Authenticode release signature，但 `doctor` 必须明确输出：

```json
{
  "mode": "dev",
  "install_identity": {
    "stable_install_location": true,
    "authenticode": {
      "driver_signed": false,
      "dev_unsigned_allowed": true
    }
  }
}
```

## 2. Dev commands

Windows dev 命令：

```powershell
adh dev build-windows
adh dev install-windows --user
adh dev start-daemon
adh dev stop-daemon
adh dev doctor --json

adh dev windows driver-status --json
adh dev windows restart-daemon
adh dev windows restart-driver
adh dev windows repair-pipe
adh dev windows input-probe --json
adh dev windows capture-probe --json
adh dev windows uia-probe --json
adh dev python-worker-status --json
adh dev python-reset
adh dev run_python --file tests/smoke/scripts/runtime-self-test.py
adh dev python-adapter-parity --app notepad
```

`adh dev install-windows --user` 行为：

```text
1. Build or locate dev binaries.
2. Copy binaries and the pinned python-build-standalone CPython 3.12 runtime to %LOCALAPPDATA%\ADH Dev.
3. Create `<ADH_DATA_ROOT>` logs/cache/temp/session/Robot-output directories; do not create a separate dev data root.
4. Write dev runtime manifest.
5. Start or restart adhd.exe for current user session.
6. Probe named pipe ACL.
7. Return doctor-compatible JSON.
8. Start a trusted Python worker probe and verify imports, workspace I/O, subprocess, timeout/crash cleanup and capability revocation after exit.
```

不做：

- 不注册 LocalSystem service。
- 不安装 kernel driver。
- 不修改全局安全策略。
- 不默认启用 UIAccess。

## 3. Doctor 与 repair

Windows 不提供 `grant`。等价的用户体验是：

```powershell
adh doctor
adh doctor --json
adh windows permission status --json
adh windows driver status --json
```

`next_action` 必须可执行：

```text
install_stable_binaries
start_daemon
restart_driver
restart_python_worker
repair_python_runtime
run_in_interactive_session
run_target_at_same_integrity
restart_adh_as_admin
repair_pipe_acl
repair_authenticode
enable_wgc_runtime
```

没有恢复动作时 canonical `DoctorReport.next_action` 为 JSON `null`，不得返回字符串 `"none"`。

建议把旧枚举 `elevate_or_run_same_integrity` 拆成：

```text
run_target_at_same_integrity
restart_adh_as_admin
```

原因：Windows 用户看到 elevated-window 边界时，需要知道是降低目标 app、还是提升 ADH。两者风险不同，不应混成一个提示。

Repair 命令边界：

```powershell
adh windows repair-pipe
adh windows restart-driver
adh windows restart-daemon
```

需要管理员权限的 repair 不自动执行；输出 PowerShell 命令和原因，让用户明确确认。

## 4. Windows S0 smoke

Windows S0 目标是最小 real-app fast smoke：

```powershell
adh dev smoke s0 --platform windows
```

包含：

| Case | 命令 | 通过标准 |
|---|---|---|
| S0-01 CLI bootstrap | `adh --version`; `adh dev doctor --json` | semver；platform=windows；mode=dev；pipe reachable；ready 或 next_action 可解释 |
| S0-02 target management | registry case script through `adh dev run_python` | 至少一个窗口；public title/pid 可用，HWND/class/desktop bounds 仅在 platform diagnostics 可用 |
| S0-03 observe | `adh dev run_python --file tests/smoke/scripts/S0-03.py` | requested screenshot artifact；compact tree；snapshot_id；editor element |
| S0-04 element action resolution | registry case script uses `computer.click` | event log 有 snapshot_id、element_index、selector、action_path |
| S0-05 MCP Python self-test | `adh dev mcp --self-test --app notepad` | tools list 只有 `start_session/run_python/reset_python/close_session`；显式 session 完成一次 real observe 并 close |
| S0-06 Trusted Python runtime | `adh dev run_python --file tests/smoke/scripts/runtime-self-test.py` | persistent globals；import/open/subprocess/socket 可用；固定 runtime identity；timeout 可终止 worker/descendants；worker reset 后 generation 更新 |
| S0-07 CLI/MCP adapter parity | `adh dev python-adapter-parity --app notepad` | 相同 cell 经 `adh python` 与 MCP `run_python` 产生等价 CellResult、child action 和错误码；只允许 transport 表示不同 |

S0 不验证复杂 background 输入矩阵；它只证明 runtime 活着、pipe 通、Notepad 可观察。

## 5. Windows S1 smoke

Windows S1 目标是 interaction smoke：

```powershell
adh dev smoke s1 --platform windows
adh dev smoke run S1-03 --platform windows
```

包含：

| Case | Target | 重点 |
|---|---|---|
| S1-01 type text | Notepad | 优先 UIA ValuePattern；失败时 auto foreground fallback；post observe 能看到文本 |
| S1-02 combo key | Notepad find | `mod+f` 映射为 Ctrl+F；日志记录 normalized/platform key sequence |
| S1-03 click button / structured action | Calculator | 数字按钮优先 UIA InvokePattern path；结果为 3 |
| S1-04 stale element | Notepad / Save dialog | 旧 snapshot 不误点；返回 stale/observe recovery |
| S1-05 artifact search | Settings | truncated=true；tree artifact 可用 `rg` 搜索 |
| S1-06 policy deny | Credential Manager / security settings | 返回 policy_denied；不写敏感 full tree |
| S1-07 foreground fallback | Windows Terminal | auto 模式记录 background_unavailable / rejected path 后尝试 foreground；返回最终 `windows.send_input.foreground_keyboard` |
| S1-08 DPI mapping | Notepad on non-100% DPI | 坐标转换日志正确；点击不偏移 |
| S1-09 elevated target | elevated Notepad | medium ADH 返回 same-integrity next_action，不发送输入 |
| S1-10 Python loop | Settings | 一个 cell 用有界 `for` 连续滚动；每次 action 有 child event；只返回最终 observation |
| S1-11 partial cell failure | Notepad / Calculator | 未捕获 `ADHActionError` 终止后续语句；返回 completed count、标准 error、child events、partial effects；不会自动重跑已完成动作 |
| S1-12 Python → Robot draft | Settings / Calculator | action event 带 source span/control context；RPA draft 可识别重复动作候选控制流 |

第一版 P0 只要求：

```text
P0-1 S0-01
P0-2 S0-02
P0-3 S0-03
P0-4 S0-04
P0-5 S1-01
P0-6 S1-03
P0-7 S0-05
P0-8 S0-06
P0-9 S0-07
P0-10 S1-10
```

## 6. Windows release identity

Release runtime：

```text
Product root:
  <install_root> resolved from the real adh.exe/runtime launcher location

Executables:
  <install_root>\adh.exe
  <install_root>\adh-python-worker.exe
  <install_root>\adhd.exe
  <install_root>\adh-windows-driver.exe

Embedded Python:
  <install_root>\python-runtime

Pipe:
  \\.\pipe\adh-session-{user-sid}

Logs:
  %LOCALAPPDATA%\ADH\logs

Data:
  %LOCALAPPDATA%\ADH
```

渠道只决定 `<install_root>`，不改变 sibling layout：portable ZIP 使用用户解压目录；npm 使用 package 内 `dist/windows/x64`；未来 MSI 默认使用 `C:\Program Files\ADH`。launcher 解析 symlink/shim 后，以真实 `adh.exe` 或 platform runtime root 为基准寻找全部 sibling artifacts，不能通过 cwd 或 PATH 猜测。

Authenticode：

```text
adh.exe: signed + timestamped
adh-python-worker.exe: signed + timestamped
adhd.exe: signed + timestamped
adh-windows-driver.exe: signed + timestamped
publisher: stable ADH publisher
```

Release `doctor` 必须检查：

- canonical `DoctorReport.install.install_channel/install_root/runtime_id` 是否与真实 launcher 和 runtime manifest 一致。
- 四个 exe 是否存在（`adh.exe`、`adh-python-worker.exe`、`adhd.exe`、`adh-windows-driver.exe`）。
- 四个 exe 是否签名。
- publisher 是否一致。
- timestamp 是否存在。
- daemon / driver version 是否和 CLI 一致。

## 7. Release artifacts

每个 tag 应产出：

```text
dist/release/github/
  adh-X.Y.Z-windows-x64.zip
  checksums.txt
  sbom.spdx.json

dist/npm-staging/adh/
  dist/windows/x64/adh.exe
  dist/windows/x64/adh-python-worker.exe
  dist/windows/x64/python-runtime/...
  dist/windows/x64/adhd.exe
  dist/windows/x64/adh-windows-driver.exe
```

Alpha 只发布 x64。release metadata 必须明确记录 `windows_arm64.status="unavailable"` 和原因，但不得生成 ARM64 ZIP、npm placeholder directory 或指向 x64 binary 的伪 ARM64 artifact。只有 ARM64 CI build、签名、embedded runtime、npm launcher 和真实 ARM64 smoke 全部成为 required gate 后，才能把 ARM64 加入上述产物矩阵。

可选后续渠道：

```text
MSI installer
winget package
MSIX only if app identity constraints become useful
```

M0-M4 不要求 MSI。ZIP + npm runtime 足够支撑 alpha。

## 8. Windows release scripts

Release scaffold 中的占位脚本需要替换成真实 gate：

```powershell
scripts/release/build-windows.ps1
scripts/release/sign-windows.ps1
scripts/release/verify-windows.ps1
scripts/release/package-windows.ps1
```

`build-windows.ps1`：

```text
1. Install or verify Rust stable toolchain from native/windows/rust-toolchain.toml.
2. Run cargo fetch / cargo metadata for the workspace.
3. Build x64 with cargo build --release --target x86_64-pc-windows-msvc.
4. Write release metadata marking Windows ARM64 unavailable; do not build or stage placeholder artifacts.
5. Produce adh.exe / adhd.exe / adh-windows-driver.exe for x64.
6. Fetch/checksum/stage the locked python-build-standalone CPython 3.12 runtime, ADH/Robot base package lock and trusted worker; execution always uses this fixed environment and rejects environment switching.
7. Write version manifest.
8. Stage dist/release/windows/{arch}.
```

`sign-windows.ps1`：

```text
1. Load signing cert from CI secret or local certificate store.
2. Sign all exe files, including `adh-python-worker.exe`.
3. Timestamp signatures.
4. Fail if any signature is missing.
```

`verify-windows.ps1`：

```text
1. Verify Authenticode signature.
2. Verify publisher.
3. Verify file version/product version.
4. Run adh.exe --version.
5. Run adh.exe doctor --json in dry-run mode.
6. Validate runtime artifact layout.
7. Verify runtime manifest/provider/checksum/ABI, fixed environment identity, full trusted Python capabilities, and Job Object timeout/crash/host-exit cleanup.
```

`package-windows.ps1`：

```text
1. Zip the verified x64 runtime bundle exactly once.
2. Generate checksums and manifest for that bundle.
3. Emit ARM64 unavailable metadata without an artifact.
4. Emit metadata consumed by npm staging.
```

## 9. CI release gate

Windows release job：

```yaml
build-windows:
  runs-on: windows-2025
  steps:
    - uses: actions/checkout@v4
    - name: Install Rust
      uses: dtolnay/rust-toolchain@stable
      with:
        targets: x86_64-pc-windows-msvc
    - name: Cache Cargo
      uses: Swatinem/rust-cache@v2
      with:
        workspaces: native/windows
    - name: Build Windows
      run: pwsh scripts/release/build-windows.ps1
    - name: Sign Windows
      run: pwsh scripts/release/sign-windows.ps1
    - name: Verify Windows
      run: pwsh scripts/release/verify-windows.ps1
    - name: Package Windows
      run: pwsh scripts/release/package-windows.ps1
    - name: Upload verified Windows runtime bundle
      uses: actions/upload-artifact@v4
      with:
        name: adh-windows-x64-runtime
        path: |
          dist/release/github/adh-*-windows-x64.zip
          dist/release/github/checksums.txt
          dist/release/metadata/windows.json
        if-no-files-found: error
```

`build-windows` 是 x64 runtime bundle 的唯一生产者。npm staging、GitHub release 和最终 publish job 必须通过 `actions/download-artifact@v4` 消费该 bundle，并重新验证 checksum/manifest；不得在下游 job 重新编译或重新拼装 Windows binaries。

Gate 必须覆盖：

```text
native/windows Cargo workspace builds for x64
Windows ARM64 is explicitly unavailable and no ARM64 artifact exists
all exe signed in release mode
doctor JSON schema valid
npm runtime artifacts include daemon and driver
GitHub zip artifacts include daemon and driver
all packages include signed Python worker + pinned python-build-standalone runtime
runtime manifest/upstream checksum/base package lock/SBOM entries valid
CLI/MCP/worker/daemon/driver/DoctorReport adh_version + runtime_id exact-match contract passes
protocol capability registry/API inventory/generated-doc diff passes
trusted Python import/file/network/subprocess contract passes
Job Object timeout/crash/host-exit/reset descendant cleanup contract passes
CLI/MCP CellRequest/CellResult parity contract passes
checksums include Windows artifacts
```

## 10. MCP / npm launcher

npm launcher 在 Windows 上不能只找到 `adh.exe`；它还必须保证 sibling runtime 可发现：

```text
dist/windows/x64/
  adh.exe
  adh-python-worker.exe
  python-runtime/
  adhd.exe
  adh-windows-driver.exe
```

`adh.exe` 启动时按解析后的真实自身路径查找 daemon / driver / Python worker / embedded base runtime，避免 npm global shim 工作目录或 PATH 改变 runtime identity。venv、user site、`--pythonpath` 和外部 `PYTHONPATH` 均不能改变 execution environment。

`adh install mcp --client codex` 在 Windows 上写入的 command 应指向 npm shim 或稳定 `adh.exe`，但最终 daemon/driver identity 必须由 `adh doctor --json` 证明。

## 11. Windows 不做的事

M0-M4 不做：

- LocalSystem service。
- kernel driver。
- UIAccess helper。
- 跨用户 session。
- hidden control of elevated windows。
- 自动安装全局证书。
- 绕过 UAC / secure desktop。

如果某个 app 只能通过这些能力稳定控制，第一版必须返回结构化不可用，而不是用不可靠输入路径假装成功。
