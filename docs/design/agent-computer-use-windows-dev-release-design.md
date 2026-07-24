# ADH Windows Dev、Smoke 与发布设计

日期：2026-07-09

本文以当前 Windows runtime 和 Python code-first 设计作为唯一工程基线，定义 Windows 端开发、诊断、smoke gate 和发布落地。

本文不定义 UIA/HWND/WGC 细节；那些分别见：

- `agent-computer-use-windows-platform-design.md`
- `agent-computer-use-windows-runtime-design.md`
- `agent-computer-use-windows-dispatch-design.md`
- `agent-computer-use-python-runtime-packaging-design.md`
- `agent-computer-use-windows-implementation-plan.md`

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
  \\.\pipe\adh-dev-session-{user-sid}-{terminal-session-id}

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

Stage 2 的 `doctor/install/start/stop/status` 是 `adh.exe` 原生 bootstrap commands，不经过 `adh/cli.py`，因此 native-only payload 在 embedded Python 尚未 staged 时仍可诊断和修复。Stage 5 后，`adh.exe` 才把 `python`、`mcp`、smoke runner 等 Python commands 通过 `CreateProcessW` 分派给固定 sibling runtime。

`adh dev install-windows --user` 行为：

在 implementation plan 的 Stage 2 native-only gate，命令允许安装最小 dev payload，并由 DoctorReport 明确报告 `python_runtime.mode=unavailable`；不得广告 `adh python` / MCP ready。Stage 5 完成后，该命令必须执行下面的完整产品行为：

```text
1. Build or locate dev binaries.
2. Copy binaries and the pinned python-build-standalone CPython 3.12 runtime to %LOCALAPPDATA%\ADH Dev.
3. Create `<ADH_DATA_ROOT>` logs/cache/temp/session/Robot-output directories; do not create a separate dev data root.
4. Write dev runtime manifest.
5. Refuse if an old ADH-owned process is still running; after an explicit stop, start adhd.exe for the current user session.
6. Probe named pipe ACL.
7. Return doctor-compatible JSON.
8. Start a trusted Python worker probe and verify imports, workspace I/O, subprocess, timeout/crash cleanup and capability revocation after exit.
```

完整 dev install 还必须验证 `adh.exe` 通过自身真实位置进入固定 embedded Python adapter，且 `adh-python-worker.exe` 是真实 thin launcher；argv/stdin/stdout/stderr、exit code、Ctrl-C、Unicode 和随机 cwd 均不得落到系统 Python。若已有 ADH-owned process 未停止，install 必须拒绝覆盖，不能隐式强杀后继续。

Stage 5 的 dev Doctor 是明确的 development intermediate：runtime、manifest、session/worker probe 可以 ready，但在 Execution Service adapters 尚未进入 Stage 6 前，顶层仍为 `ready=false`，issue 为 `python_execution_service_not_staged`、`next_action=null`。不得把 worker probe 成功等同于产品 M2 ready。

不做：

- 不注册 LocalSystem service。
- 不安装 kernel driver。
- 不修改全局安全策略。
- 不默认启用 UIAccess。
- 不提供 updater、原位 upgrade orchestration 或自动 rollback；只支持停止全部进程后的完整 uninstall + reinstall。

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

## 4. Canonical smoke 引用

本文不定义或复制 smoke case 编号、脚本、fixture、断言和 P0 子集。它们的唯一事实源是：

- registry：[`tests/smoke/cases.yaml`](../../tests/smoke/cases.yaml)
- 规范与生成视图：[`agent-computer-use-dev-smoke-cases.md`](agent-computer-use-dev-smoke-cases.md)

当前 canonical registry 共 9 个 case；runner 根据每个 case 的 `platform` 字段自动选出 Windows 适用集合，release 文档不再维护第二套 Windows S0/S1 清单或手写数量。执行入口统一为：

```powershell
adh dev smoke validate
adh dev smoke docs --check
adh dev smoke run --tier S0 --platform windows
adh dev smoke run --tier S1 --platform windows
adh dev smoke run S1-03
```

Windows dev/release gate 必须直接读取同一 registry。新增、删除、改名或调整平台范围时，只修改 registry、case 资源及其生成文档；不得在本文增加平行 case table。每次 release verify 使用的具体 case 集合必须写入 machine-readable test result，与 `adh_version` 和 `runtime_id` 一起保存。

## 5. Windows release identity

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
  \\.\pipe\adh-session-{user-sid}-{terminal-session-id}

Logs:
  %LOCALAPPDATA%\ADH\logs

Data:
  %LOCALAPPDATA%\ADH
```

渠道只决定 `<install_root>`，不改变 sibling layout：portable ZIP 使用用户解压目录；npm 使用 package 内 `dist/windows/x64`；未来 MSI 默认使用 `C:\Program Files\ADH`。launcher 解析 symlink/shim 后，以真实 `adh.exe` 或 platform runtime root 为基准寻找全部 sibling artifacts，不能通过 cwd 或 PATH 猜测。

Authenticode（Windows packaging alpha 暂缓）：

```text
adh.exe: unsigned
adh-python-worker.exe: unsigned
adhd.exe: unsigned
adh-windows-driver.exe: unsigned
publisher: null
timestamped: false
policy: certificate_not_available_for_windows_packaging_alpha
```

四个 EXE 必须全部为 unsigned，或者在未来恢复签名步骤后全部为同一 publisher 的有效 signed + timestamped 状态；混合状态和无效签名始终失败。当前 Stage 7 只 gate 可分发安装、payload 完整性和 clean VM lifecycle，Authenticode 不阻塞 alpha。

Release `doctor` 必须检查：

- canonical `DoctorReport.install.install_channel/install_root/runtime_id` 是否与真实 launcher 和 runtime manifest 一致。
- `payload-manifest.json` 是否覆盖当前渠道安装的最终 payload，且所有文件 hash 匹配。
- 四个 exe 是否存在（`adh.exe`、`adh-python-worker.exe`、`adhd.exe`、`adh-windows-driver.exe`）。
- 四个 exe 的 signing status 是否与 payload manifest 一致。
- 当前 unsigned alpha 是否保持四个 exe 全部未签名，且 publisher/certificate/timestamp 均为空。
- 未来存在签名时，publisher 是否一致且 timestamp 是否存在。
- CLI、daemon、driver、worker、runtime manifest 是否分别探测并报告完全一致的 `adh_version + runtime_id`。
- capability registry 生成的 9 个 first-usable ready methods 是否与 API inventory 一致；deferred methods/options 不得广告为 ready。

## 6. Release artifacts

每个 tag 应产出：

```text
dist/release/windows/x64/               # canonical unsigned-alpha payload
  adh.exe
  adh-python-worker.exe
  adhd.exe
  adh-windows-driver.exe
  python-runtime/...
  payload-manifest.json                    # excluded from its own entry list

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
  dist/windows/x64/payload-manifest.json

dist/release/npm/
  adh-X.Y.Z.tgz                         # exact tested/published package
  checksums.txt

dist/release/symbols/windows/x64/       # private CI artifact, not shipped in ZIP/npm
  *.pdb
```

Alpha 只发布 x64。release metadata 必须明确记录 `windows_arm64.status="unavailable"` 和原因，但不得生成 ARM64 ZIP、npm placeholder directory 或指向 x64 binary 的伪 ARM64 artifact。只有 ARM64 CI build、签名、embedded runtime、npm launcher 和真实 ARM64 smoke 全部成为 required gate 后，才能把 ARM64 加入上述产物矩阵。

可选后续渠道：

```text
MSI installer
winget package
MSIX only if app identity constraints become useful
```

M0-M4 不要求 MSI。ZIP + npm runtime 足够支撑 alpha。

## 7. Windows release scripts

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
4. Enforce Windows 11 x64 24H2/build 26100 minimum and stage a complete app-local native dependency closure; do not depend on preinstalled VC Redist.
5. Write release metadata marking Windows ARM64 unavailable; do not build or stage placeholder artifacts.
6. Produce adh.exe / adh-python-worker.exe / adhd.exe / adh-windows-driver.exe for x64, with PE file/product version resources and private PDB mapping.
7. Fetch/checksum/stage the locked python-build-standalone CPython 3.12 runtime, ADH/Robot base package lock and trusted worker; execution always uses this fixed environment and rejects environment switching.
8. Write `runtime-manifest.json` describing provider/ABI/locks/runtime identity; it does not contain hashes of ADH EXEs whose bytes will change during signing.
9. Stage the unsigned canonical payload directory.
```

`sign-windows.ps1`（暂缓、非默认 Stage 7 流程）：

```text
1. Load signing cert from CI secret or local certificate store.
2. Sign all exe files, including `adh-python-worker.exe`.
3. Timestamp signatures.
4. When explicitly invoked, fail if any signature is missing.
5. Do not re-sign third-party python.exe/DLL/PYD with the ADH certificate; cover them with pinned upstream checksums, SBOM and the final payload manifest.
6. After signing, generate `payload-manifest.json` over every final payload file except `payload-manifest.json` itself, and verify the four EXE/PDB build identities. The outer ZIP/TGZ checksum covers the manifest file.
```

`verify-windows.ps1`：

```text
1. Verify all four executables have one consistent signing state; unsigned is allowed for the current alpha and mixed/invalid state fails.
2. If signed, verify publisher and timestamp; `-RequireAuthenticode` restores the strict future gate.
3. Verify file version/product version.
4. Run each EXE's static version/identity probe.
5. Run adh.exe doctor --json only as a static/dry-run schema and install-layout probe; do not require live `ready=true` here.
6. Validate runtime artifact layout.
7. Verify runtime manifest/provider/checksum/ABI, fixed environment identity, full trusted Python capabilities, and Job Object timeout/crash/host-exit cleanup.
8. Verify `payload-manifest.json` against final payload bytes and verify the generated method+option first-usable inventory. Live `ready=true` and independent daemon/driver/worker probes belong to the interactive clean-VM job.
```

`package-windows.ps1`：

```text
1. Download/consume the canonical payload directory; do not rebuild binaries.
2. Create the ZIP by copying payload files without changing their hashes, then generate the ZIP checksum.
3. Emit ARM64 unavailable metadata without an artifact.
4. Build npm staging from the same payload and run `npm pack` exactly once using the CI-pinned Node/npm major.
5. Generate the TGZ checksum and retain that exact `.tgz` for clean-VM testing and final publish.
```

## 8. CI release gate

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
    - name: Generate payload manifest and statically verify
      run: pwsh scripts/release/verify-windows.ps1
    - name: Upload canonical unsigned-alpha payload
      uses: actions/upload-artifact@v4
      with:
        name: adh-windows-x64-unsigned-alpha-payload
        path: |
          dist/release/windows/x64/**
          dist/release/metadata/windows.json
        if-no-files-found: error
    - name: Upload private symbols
      uses: actions/upload-artifact@v4
      with:
        name: adh-windows-x64-symbols
        path: dist/release/symbols/windows/x64/**
        if-no-files-found: error
```

上述 job 是 canonical unsigned-alpha payload 的唯一生产者。独立 ZIP 与 npm job 通过 `actions/download-artifact@v4` 消费该 payload，验证 `payload-manifest.json` 后只做渠道封装。npm job 只运行一次 `npm pack`；最终 publish 直接使用 clean VM 已测试的同一 `.tgz`。Authenticode 签名步骤待证书可用后再恢复。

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
all 9 ready methods and documented ready options execute through the installed package
all deferred methods/options return their exact documented error without fake success
trusted Python import/file/network/subprocess contract passes
Job Object timeout/crash/host-exit/reset descendant cleanup contract passes
CLI/MCP CellRequest/CellResult parity contract passes
Python cell/action event M2 conformance, ordering, redaction and durability pass
snapshot TTL 30 minutes / 128-per-session LRU / action pin / missing_snapshot pass
PE version resources and minimum supported Windows build/CRT policy pass
one real npm pack; tested TGZ global install/random-cwd/stop/uninstall lifecycle passes under a temporary prefix
install root remains immutable; runtime cache/temp/session/Robot output only use <ADH_DATA_ROOT>
ZIP lifecycle is new/empty directory -> run -> adh stop -> delete; npm/dev managed lifecycle rejects supported overwrite/uninstall while running
default npm uninstall preserves <ADH_DATA_ROOT>; temporary prefix contains no package/shim payload residue
Windows 11 x64 24H2/build 26100 passes without Rust, system Python or preinstalled VC Redist
private symbols artifact maps all four PE build identities; ZIP/npm contain no PDB
checksums include Windows artifacts
```

最终 clean-VM gate 必须运行在固定拓扑的 Windows 11 x64 24H2/build 26100 VM：交互会话未锁屏、固定 `en-US` locale/DPI/display，且不预装 Rust、系统 Python 或 VC Redist prerequisite。ZIP 与 tested npm `.tgz` 都来自同一 canonical payload。安装并启动 daemon/driver/worker 后才验证 Doctor `ready=true`、独立 component identity、15-method/option conformance、CLI/MCP parity 与 canonical smoke。

## 9. MCP / npm launcher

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

`adh install agent --client <client> --scope user|project` 先验证并暂存安装包内的 ADH skill，再幂等配置所选 agent host 的 MCP；MCP 配置和四工具 probe 成功后，才原子替换共享的 `~/.agents/skills/adh`。失败必须恢复原 MCP 配置和原 skill，不得影响 `.agents/skills` 下的其他 skill。`--client codex` 在 Windows 上写入 Codex `config.toml` 的 `[mcp_servers.adh]`，command 指向 npm shim 或稳定绝对 `adh.exe`，args 固定为 `["mcp"]`。原有 `adh install mcp` 保留为只配置 MCP 的兼容命令。`adh mcp status --client codex` 必须启动真实 STDIO server并证明工具 inventory 恰好为四个 execution tools；最终 daemon/driver identity 仍由 `adh doctor --json` 证明。开发 `refresh` 自动执行 `install agent` 的 user-scope 安装和 probe，完成后提示重启 agent host。

## 10. Windows 不做的事

M0-M4 不做：

- LocalSystem service。
- kernel driver。
- UIAccess helper。
- 跨用户 session。
- hidden control of elevated windows。
- 自动安装全局证书。
- 绕过 UAC / secure desktop。
- in-product updater、原位 upgrade orchestration、自动 rollback。

如果某个 app 只能通过这些能力稳定控制，第一版必须返回结构化不可用，而不是用不可靠输入路径假装成功。
