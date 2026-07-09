# ADH Windows Dev、Smoke 与发布设计

日期：2026-07-09

本文定义 Windows 端开发、诊断、冒烟和发布落地。它补齐 macOS 文档已经细化到 `ADH Dev.app` / onboarding / release gate 后，Windows 侧缺少的同等工程层次。

本文不定义 UIA/HWND/WGC 细节；那些分别见：

- `agent-computer-use-windows-platform-design.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-dispatch-design.md`

## 1. Dev identity

Windows dev runtime 使用独立身份：

```text
Install path:
  %LOCALAPPDATA%\ADH Dev

Executables:
  %LOCALAPPDATA%\ADH Dev\adh.exe
  %LOCALAPPDATA%\ADH Dev\adhd.exe
  %LOCALAPPDATA%\ADH Dev\adh-windows-driver.exe

Pipe:
  \\.\pipe\adh-dev-session-{user-sid}

Logs:
  %LOCALAPPDATA%\ADH Dev\logs

Data:
  %LOCALAPPDATA%\ADH Dev

Sessions:
  %LOCALAPPDATA%\ADH Dev\sessions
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
```

`adh dev install-windows --user` 行为：

```text
1. Build or locate dev binaries.
2. Copy binaries to %LOCALAPPDATA%\ADH Dev.
3. Create logs/data/session directories.
4. Write dev runtime manifest.
5. Start or restart adhd.exe for current user session.
6. Probe named pipe ACL.
7. Return doctor-compatible JSON.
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
run_in_interactive_session
run_target_at_same_integrity
restart_adh_as_admin
repair_pipe_acl
repair_authenticode
enable_wgc_runtime
none
```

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
| S0-02 target management | `adh dev launch --app notepad`; `adh dev list-windows --app notepad --json`; `adh dev focus --app notepad` | 至少一个 HWND；title/bounds/pid/class 可用 |
| S0-03 observe | `adh dev observe --app notepad --json` | screenshot artifact；compact tree；snapshot_id；editor element |
| S0-04 element action resolution | click editor element | event log 有 snapshot_id、element_index、selector、action_path |
| S0-05 MCP self-test | `adh dev mcp --self-test --app notepad` | public tools only；完成一次 real observe |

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
| S1-01 type text | Notepad | UIA ValuePattern 或 foreground explicit path；post observe 能看到文本 |
| S1-02 combo key | Notepad find | `mod+f` 映射为 Ctrl+F；日志记录 normalized/platform key sequence |
| S1-03 click button / invoke | Calculator | 数字按钮优先 UIA Invoke；结果为 3 |
| S1-04 stale element | Notepad / Save dialog | 旧 snapshot 不误点；返回 stale/observe recovery |
| S1-05 artifact search | Settings | truncated=true；tree artifact 可用 `rg` 搜索 |
| S1-06 policy deny | Credential Manager / security settings | 返回 policy_denied；不写敏感 full tree |
| S1-07 foreground escalation | Windows Terminal | background_unavailable；显式 foreground 后才 SendInput |
| S1-08 DPI mapping | Notepad on non-100% DPI | 坐标转换日志正确；点击不偏移 |
| S1-09 elevated target | elevated Notepad | medium ADH 返回 same-integrity next_action，不发送输入 |

第一版 P0 只要求：

```text
P0-1 S0-01
P0-2 S0-02
P0-3 S0-03
P0-4 S0-04
P0-5 S1-01
P0-6 S1-03
```

## 6. Windows release identity

Release runtime：

```text
Install path:
  C:\Program Files\ADH

Executables:
  C:\Program Files\ADH\adh.exe
  C:\Program Files\ADH\adhd.exe
  C:\Program Files\ADH\adh-windows-driver.exe

Pipe:
  \\.\pipe\adh-session-{user-sid}

Logs:
  %LOCALAPPDATA%\ADH\logs

Data:
  %LOCALAPPDATA%\ADH
```

Authenticode：

```text
adh.exe: signed + timestamped
adhd.exe: signed + timestamped
adh-windows-driver.exe: signed + timestamped
publisher: stable ADH publisher
```

Release `doctor` 必须检查：

- install path 是否为稳定路径。
- 三个 exe 是否存在。
- 三个 exe 是否签名。
- publisher 是否一致。
- timestamp 是否存在。
- daemon / driver version 是否和 CLI 一致。

## 7. Release artifacts

每个 tag 应产出：

```text
dist/release/github/
  adh-X.Y.Z-windows-x64.zip
  adh-X.Y.Z-windows-arm64.zip
  checksums.txt
  sbom.spdx.json

dist/npm-staging/adh/
  dist/windows/x64/adh.exe
  dist/windows/x64/adhd.exe
  dist/windows/x64/adh-windows-driver.exe
  dist/windows/arm64/adh.exe
  dist/windows/arm64/adhd.exe
  dist/windows/arm64/adh-windows-driver.exe
```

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
1. Restore native/windows dependencies.
2. Build x64 and arm64.
3. Produce adh.exe / adhd.exe / adh-windows-driver.exe.
4. Write version manifest.
5. Stage dist/release/windows/{arch}.
```

`sign-windows.ps1`：

```text
1. Load signing cert from CI secret or local certificate store.
2. Sign all exe files.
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
```

`package-windows.ps1`：

```text
1. Zip x64 runtime.
2. Zip arm64 runtime.
3. Generate checksums.
4. Emit metadata consumed by npm staging.
```

## 9. CI release gate

Windows release job：

```yaml
build-windows:
  runs-on: windows-2025
  steps:
    - uses: actions/checkout@v4
    - name: Build Windows
      run: pwsh scripts/release/build-windows.ps1
    - name: Sign Windows
      run: pwsh scripts/release/sign-windows.ps1
    - name: Verify Windows
      run: pwsh scripts/release/verify-windows.ps1
    - name: Package Windows
      run: pwsh scripts/release/package-windows.ps1
```

Gate 必须覆盖：

```text
native/windows builds for x64
native/windows builds for arm64 or explicitly marked unavailable
all exe signed in release mode
doctor JSON schema valid
npm runtime artifacts include daemon and driver
GitHub zip artifacts include daemon and driver
checksums include Windows artifacts
```

## 10. MCP / npm launcher

npm launcher 在 Windows 上不能只找到 `adh.exe`；它还必须保证 sibling runtime 可发现：

```text
dist/windows/x64/
  adh.exe
  adhd.exe
  adh-windows-driver.exe
```

`adh.exe` 启动时按自身路径解析 daemon / driver，避免 npm global shim 工作目录影响 runtime 查找。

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
