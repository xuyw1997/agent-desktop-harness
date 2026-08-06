# ADH Python Runtime 与跨渠道打包设计

日期：2026-07-10

本文定义 ADH 对 Python 的版本、来源、目录、信任模型、固定执行环境和跨渠道发布 contract。它是以下组件的统一规范源：

- CLI adapter；
- MCP adapter；
- Python Execution Service；
- trusted Python worker；
- `adh.sdk.Computer`；
- Robot Framework library、RPA validator/runner 与 agent-authored helper libraries。

Windows/macOS 平台文档只描述平台安装路径、签名和 native runtime，不再各自决定 Python 版本或供应链。

## 1. 最终决策

### 1.1 正式渠道携带 Python

正式、可复现渠道必须携带 ADH 自己的 Python runtime：

```text
Windows:
  ZIP
  npm global package
  MSI（后续）

macOS:
  ADH.app / DMG
  Homebrew Cask
  npm global package 中携带的 ADH.app
```

正式渠道不得依赖：

```text
PATH 上的 python/python3
用户已安装的 Homebrew Python
Microsoft Store Python
系统 framework Python
conda/pyenv/venv 的偶然激活状态
```

### 1.2 开发工具可以使用 host Python，agent execution 不可以

以下方式只用于开发、测试、lint 和 SDK 编辑：

```text
pipx install agent-desktop-harness
uv tool install agent-desktop-harness
source checkout + venv
editable install
```

它们可以使用开发环境提供的 Python 3.12，但不能作为 CLI/MCP `run_python` 或发布版 Robot runner 的执行环境。source checkout 要测试 code-first execution，必须先执行 runtime staging，使用与产品相同的 ADH 自带 pinned runtime。

`adh doctor --json` 必须明确输出：

```text
python_runtime.mode=embedded
python_runtime.channel_hermetic=true
python_execution.environment_switching=false
```

### 1.3 单一 Python minor

第一条产品版本线固定：

```text
Python requirement: >=3.12,<3.13
Runtime ABI: cp312
```

每个 ADH release 锁定一个具体 patch version，例如 `3.12.x`，实际值写入 release manifest，不在设计文档硬编码。

ADH 不在同一 release 中混用多个 Python minor。升级到 3.13 或更高版本必须作为显式 runtime migration，经过 Robot、native extension、RPA 和全部渠道 gate。

### 1.4 Runtime 来源

跨平台 embedded runtime 统一来自 pinned `python-build-standalone` artifact。

每个平台/架构都必须固定：

```text
upstream project
upstream release/tag
artifact filename
Python version
target triple
build flavor
sha256
license/notice
```

不采用“Windows 官方 embeddable package + macOS 自建 CPython”的双供应链。若未来替换 runtime provider，必须以 ADR 和一次完整 release migration 处理。

## 2. 架构

正式安装共享一份只读 base runtime：

```text
CLI adh run_python ─┐
                    ├─ Python Execution Service
MCP run_python ─────┘
                    ├─ trusted worker process
                    ├─ adh.sdk
                    ├─ Robot Framework
                    └─ RPA validator/runner
                         ↓
              shared read-only Python runtime
```

“共享 runtime”表示共享同一版本和文件层，不表示所有组件运行在同一进程：

- CLI/MCP frontend 可以是不同进程。
- 每个 persistent ADH session 最多一个独立 worker；不定义额外 execution context。
- Robot task 可以由独立 runner 进程执行。
- Windows daemon/driver 与 macOS `ADH.app` native backend 不嵌入 CPython 执行 agent code。

## 3. Runtime 布局

### 3.1 Windows

```text
ADH/
  adh.exe
  adhd.exe
  adh-windows-driver.exe
  adh-python-worker.exe
  python-runtime/
    python.exe
    python312.dll
    DLLs/
    Lib/
    base-packages/
      adh/
      robot/
      robotframework-*.dist-info/
    runtime-manifest.json
    THIRD_PARTY_NOTICES.txt
```

Windows 的 `adh.exe` 与 `adh-python-worker.exe` 使用 `CreateProcessW` 启动真实 install root 下固定 sibling `python-runtime\python.exe` 和固定 module；不在 Rust launcher 内加载 `python312.dll`。launcher 使用隔离环境，转发 stdio、Unicode argv、exit code 与 console control，并把 Python child 放入对应 Job Object。MCP adapter、worker 和 Robot runner 都通过 install root 定位 `python-runtime`，不根据 cwd、PATH、venv 或系统 Python 猜测路径。

### 3.2 macOS

```text
ADH.app/
  Contents/
    MacOS/
      ADH
      adh
      adh-python-worker
    Resources/
      python-runtime/
        bin/python3
        lib/python3.12/
        base-packages/
          adh/
          robot/
        runtime-manifest.json
        THIRD_PARTY_NOTICES.txt
```

所有 Mach-O、dynamic library、framework 和 worker executable 必须作为 `ADH.app` nested code 完成 codesign/notarization 验证。Homebrew Cask 和 npm macOS package 都收口到同一 `ADH.app` 内容，不各自构造 Python 环境。

## 4. Base Runtime 内容

只读 base layer 至少包含：

```text
完整 CPython 标准库
adh CLI/MCP adapters
Python Execution Service
adh.sdk
Robot Framework
ADH Robot library/listener
RPA validator/runner toolchain
固定的 runtime dependencies
runtime manifest / license / SBOM metadata
```

正式 runtime 不在安装后原地执行 `pip install`。base layer 变化只能发布并安装一个新的完整 ADH artifact，以保证签名、checksum 和 SBOM 仍然成立；不得单独替换 Python DLL 或 package。

base runtime 在运行时不可修改：不得把 `__pycache__`、pip cache、temp、session artifact 或 Robot output 写回 install root。所有可写内容统一进入 `<ADH_DATA_ROOT>`：macOS/Linux 为 `~/.adh`，Windows 为 `%LOCALAPPDATA%\ADH`。

```text
<ADH_DATA_ROOT>/cache/python/
<ADH_DATA_ROOT>/tmp/
<ADH_DATA_ROOT>/sessions/
<ADH_DATA_ROOT>/robot-output/
```

worker 设置 `PYTHONPYCACHEPREFIX=<ADH_DATA_ROOT>/cache/python/<runtime_id>` 与 ADH-owned temp environment；Robot runner 把配置的 `output_dir` 视为输出根目录，每次运行写入其下的 `YYYY/MM/DD/YYYYMMDDTHHMMSS.mmmZ-<run_id>` 独立目录。

## 5. Trusted Python 执行模型

### 5.1 默认是完整 Python

以下入口默认执行 trusted/full Python：

```text
adh start_session
adh run_python --code
adh run_python --file
adh reset_python
adh close_session
MCP run_python
```

ADH 不禁止：

```text
import / __import__
open / pathlib
eval / exec / compile
subprocess
socket / network clients
ctypes
文件系统和注册表访问
第三方模块导入
```

这些能力最终是否成功，由启动 ADH 的 agent host、OS sandbox、用户权限、企业策略和网络环境决定。

### 5.2 Worker 是生命周期边界，不是安全边界

保留独立 worker 的原因：

- persistent globals；
- CLI/MCP session/worker 隔离；
- timeout 与故障清理；
- crash recovery；
- stdout/stderr/result capture；
- Job Object / process group 的 timeout/crash/host-exit cleanup；
- 避免在 daemon/driver 内执行 agent Python。

worker 默认使用当前用户 token，不使用 restricted token，不关闭网络，也不限制工作区外文件访问。Job Object/process group 只用于生命周期管理以及 timeout/crash/host-exit 时清理后代进程，不宣称是 Python sandbox。v1 不提供用户 cancellation。

### 5.3 安全责任边界

```text
agent host / Codex / enterprise sandbox
  → 决定 Python 可访问的文件、网络、进程和系统资源

ADH Python Execution Service
  → 提供代码执行、session、timeout、结果和事件关联

computer.* / daemon policy
  → 只约束并审计经 ADH Computer SDK 发出的桌面动作
```

trusted Python 可以直接使用 `ctypes`、subprocess 或其他库绕过 `computer.*`。这些副作用不会自动进入 ADH action log，也不能作为可靠的 agent-authored RPA desktop action path。入口 skill 必须要求：桌面自动化优先使用 `computer.*`；通用文件/网络/计算任务可以使用普通 Python。

ADH 不声称能够审计或批准任意 Python 的全部副作用。

## 6. Import 与固定执行环境

CLI/MCP `run_python`、发布版 Robot runner 和 RPA validator/runner 只使用当前 ADH release 自带的一套 Python 与 package environment：

```text
read-only ADH base runtime
  + release-locked ADH/Robot/automation packages
  + full Python language and OS capabilities
```

不提供以下参数或配置：

```text
--venv
--python
--pythonpath
workspace venv overlay
user site-packages
inherited PYTHONPATH
MCP per-server interpreter/environment override
```

worker 启动时使用隔离配置：忽略激活的 venv、global user site 和外部 `PYTHONPATH`，并验证 executable、ABI、runtime manifest、base package lock 与当前 ADH release 一致。这里限制的是环境身份和可复现性，不限制 trusted Python 对文件、网络、subprocess、ctypes 或 workspace 外路径的正常访问。

需要新增第三方包时，必须更新 `python-base-requirements.lock` 并发布新的 ADH artifact；不能在已安装 runtime 上原地 `pip install`。session 只隔离 globals 和 worker 生命周期，不创建或选择另一套 Python 环境。

`pyproject.toml` 声明产品依赖的兼容版本范围以及 dev/test extras；`packaging/python-base-requirements.lock` 锁定产品 runtime 的全部精确版本与 hashes。CI 从二者生成 dependency inventory 并验证：每个 direct dependency 位于声明范围内、lock 无遗漏/多余 direct dependency、release bundle 与 lock 完全一致。

## 7. Runtime Manifest

每个正式 runtime 包含：

```json
{
  "runtime_id": "adh-python-cp312-win-x64-X.Y.Z",
  "provider": "python-build-standalone",
  "provider_release": "<pinned>",
  "python_version": "3.12.x",
  "python_abi": "cp312",
  "target": "x86_64-pc-windows-msvc",
  "artifact": "<upstream-artifact>",
  "upstream_sha256": "<sha256>",
  "adh_version": "X.Y.Z",
  "base_packages_lock_sha256": "<sha256>",
  "channel_hermetic": true,
  "execution_trust_model": "host_enforced",
  "built_at": "<reproducible-build-metadata>"
}
```

`runtime_id` 只由 `adh_version`、platform、architecture、pinned Python provider artifact SHA-256 和 base package lock SHA-256 这五个锁定输入的 canonical JSON SHA-256 派生。canonical JSON 使用 UTF-8、字段名升序、无空白；生成结果再写入 `runtime-manifest.json`。`runtime_id` 不得依赖 manifest 自身的 checksum、payload manifest 或 ZIP/TGZ checksum，因此不存在自引用。

`runtime-manifest.json` 是 Python provider、ABI、locks、runtime identity、Doctor 和 SBOM 的事实来源；它在 ADH binaries 签名前生成，不包含 ADH EXE 的最终文件 hash。

Windows 签名完成后另生成 `payload-manifest.json`，覆盖 canonical payload 中除 manifest 自身之外每个最终文件的 path/size/sha256，并关联 `runtime_id`、四个 PE version/build identities 和 upstream runtime checksum。渠道 ZIP/npm 只能封装该 payload，不能改变 payload 内文件；外层 ZIP/TGZ checksum 覆盖 manifest 文件本身，渠道 archive checksum 不进入 runtime identity。

## 8. Build 与供应链

Release CI 顺序：

```text
1. Read runtime lock manifest.
2. Download pinned python-build-standalone artifact.
3. Verify upstream sha256 before extraction.
4. Normalize runtime layout without modifying CPython binaries unnecessarily.
5. Install locked ADH/Robot dependencies into base-packages staging.
6. Compile bytecode only if reproducible flags are fixed.
7. Remove build-only caches and credentials.
8. Generate runtime manifest, THIRD_PARTY_NOTICES and SBOM entries.
9. Run import/stdlib/native-extension smoke.
10. Sign/notarize ADH-owned platform binaries.
11. Generate final payload manifest over signed bytes.
12. Package channel archives, generate their checksums, run packaged gates, and publish the exact tested artifacts.
```

CI 不允许使用“最新”URL或未固定 checksum。下载失败时 release 必须失败，不能退回 runner 上的系统 Python。

Runtime lock 建议：

```text
packaging/python-runtime.lock.json
packaging/python-base-requirements.lock
```

## 9. 发布渠道矩阵

| 渠道 | Python 来源 | Hermetic | 定位 |
|---|---|---:|---|
| Windows ZIP | bundled python-build-standalone | yes | 正式 portable alpha/release |
| Windows npm | bundled python-build-standalone | yes | agent 用户一行安装 |
| Windows MSI | bundled python-build-standalone | yes | 后续企业安装 |
| macOS DMG / ADH.app | app-bundled python-build-standalone | yes | 正式 release |
| Homebrew Cask | 安装同一 ADH.app | yes | macOS 首选 |
| macOS npm | 携带/修复到同一 ADH.app | yes | agent 用户安装 |
| pipx | host Python 3.12 | no | SDK/开发工具；不启用 agent execution |
| uv tool | host/uv-managed Python 3.12 | no | SDK/开发工具；不启用 agent execution |
| source + venv | project venv Python 3.12 | no | 开发工具；code-first 测试须另行 stage embedded runtime |

正式文档不能把 pipx/uv 的成功当成 ZIP/npm/Cask runtime gate 的替代。

## 10. 安全更新发布与完整重装

Python patch、OpenSSL、SQLite、libffi 或 base package 出现安全更新时：

```text
update runtime lock
  → build all platform/arch variants
  → run CLI/MCP parity
  → run each channel's applicable canonical gates
  → generate runtime manifest + SBOM
  → sign/notarize ADH-owned binaries
  → generate final payload manifest
  → package ZIP/TGZ and generate channel checksums
  → run packaged clean-environment gates
  → publish the exact tested artifacts as ADH patch release
```

Computer API、Python execution、daemon protocol 与 DoctorReport 不维护独立 contract version；所有组件必须与 manifest 中的 `adh_version` 和 `runtime_id` 完全一致，否则拒绝执行。

Windows alpha 不包含 in-product updater、原位 upgrade orchestration 或自动 rollback。支持的版本变更流程是停止全部 ADH-owned processes，完整卸载旧 payload，再安装新的完整 ZIP/npm artifact。ADH 管理的 dev install 和 npm lifecycle 发现 daemon、driver、worker、MCP server 或 CLI session 仍在运行时必须拒绝并给出停止命令；不得自动终止进程后继续覆盖。

Windows ZIP 是 unmanaged portable 渠道，contract 只要求解压到新的或已清空的 install root、运行、执行 `adh stop`，再由用户删除整个目录；ADH 不声称能阻止 Explorer/PowerShell 强制删除运行中的 ZIP 目录。npm alpha 只保证完整 uninstall 后再 install，不承诺 `npm update` 期间保持服务可用。安装失败时报告失败并保持 `ready=false`，不执行自动 rollback。用户若要回到旧版本，必须重新安装一个完整、已签名且 manifest 匹配的旧 artifact；这被视为手工 reinstall，不是产品 rollback 功能。

Windows manifest 分层固定为：`runtime-manifest.json` 只描述 Python provider/ABI/locks/runtime identity，不记录 ADH EXE hash；当前 unsigned alpha 在最终构建完成后生成 `payload-manifest.json`，显式记录 `code_signing.required=false/status=unsigned` 并覆盖最终 payload 全部文件 hash；ZIP/TGZ checksum 最后生成。未来恢复 Authenticode 时，在签名后生成同一层 payload manifest。第三方 `python.exe`、DLL、PYD 不使用 ADH 证书重签，但必须由 pinned upstream checksum、payload manifest 和 SBOM 覆盖。

## 11. Doctor 与诊断

`adh doctor --json` 遵守 `docs/reference/doctor-report-api.md`；以下字段位于 `DoctorReport.platform_details`：

```json
{
  "python_runtime": {
    "mode": "embedded",
    "provider": "python-build-standalone",
    "provider_release": "<pinned>",
    "version": "3.12.x",
    "abi": "cp312",
    "target": "x86_64-pc-windows-msvc",
    "manifest_valid": true,
    "upstream_checksum_verified": true,
    "base_packages_lock_valid": true,
    "channel_hermetic": true
  },
  "python_execution": {
    "execution_trust_model": "host_enforced",
    "full_python": true,
    "worker_is_security_sandbox": false,
    "environment_switching": false
  }
}
```

pipx/uv/source 未 stage embedded runtime 时只报告 developer tooling，不广告 CLI/MCP `run_python`：

```json
{
  "python_runtime": {
    "mode": "unavailable",
    "channel_hermetic": false,
    "reason": "embedded_runtime_not_staged"
  },
  "python_execution": {
    "execution_trust_model": "host_enforced",
    "full_python": true,
    "worker_is_security_sandbox": false,
    "environment_switching": false,
    "worker_ready": false
  }
}
```

## 12. Smoke 与 Release Gate

每个平台/架构至少验证：

- runtime manifest 与实际 interpreter 一致；
- Python version 满足 `>=3.12,<3.13`；
- 完整标准库可导入；
- `import adh`、`import robot` 成功；
- CLI/MCP `run_python` 使用同一 runtime id；
- Robot task 使用同一 base package lock；
- trusted worker 能执行 import、workspace 文件、subprocess 和 loop；
- timeout/crash/host-exit 能终止 worker 及其后代进程并释放输入状态；
- base runtime 运行时保持不可修改，pycache/temp/Robot output 均位于 `<ADH_DATA_ROOT>`；
- Windows ZIP 执行新/空目录→run→`adh stop`→删除目录；npm/dev managed lifecycle 在 ADH-owned process 仍运行时拒绝受支持的 uninstall/overwrite；完整 reinstall 后重新验证 manifest 和 exact identity；
- 激活的 venv、user site 和外部 `PYTHONPATH` 不改变 worker runtime/package identity；
- ZIP/npm/Cask/DMG 不依赖系统 Python；
- SBOM、notice、checksum 和签名覆盖 runtime payload。

安全 smoke 不验证 ADH 会阻止文件/网络/进程访问，因为这不是 ADH 的 contract。若 agent host 提供 sandbox，应由 agent host 自己的集成测试验证。

## 13. 迁移顺序

1. 把 `requires-python` 收敛为 `>=3.12,<3.13`。
2. 新增 runtime lock 和 base package lock schema。
3. 在 CI 获取并校验 pinned python-build-standalone artifacts。
4. 先打通 Windows x64 runtime staging。
5. 打通 macOS arm64/x64 app-bundled runtime 和 nested signing。
6. 让 CLI/MCP/worker/Robot 都从 runtime manifest 报告同一 runtime id。
7. 加入忽略 venv/user site/`PYTHONPATH` 的固定环境 gate。
8. 更新 npm/ZIP/Cask/DMG package gate。
9. 把 pipx/uv 明确标记为 developer tooling，并在未 stage embedded runtime 时禁用 agent execution。
10. 加入 Python runtime patch release + full reinstall runbook；Windows alpha 明确不提供 updater/rollback。

## 14. 不做的事

M0-M4 不做：

- in-product updater、自动原位升级和自动 rollback；

- 把 CPython runtime 打进普通 pure-Python wheel；
- 在正式包中回退到系统 Python；
- 允许安装后原地修改 signed base runtime；
- 同一 release 混用多个 Python minor；
- 将 worker 宣称为 Python 安全沙箱；
- 由 ADH 自己拦截任意 Python 文件、网络或进程操作；
- 承诺通过 ADH action log 审计所有普通 Python 副作用。

## 15. 最终定稿

```text
pinned python-build-standalone CPython 3.12 per platform/architecture
  + hermetic official release channels
  + one shared read-only base runtime
  + full trusted Python by default
  + one release-locked package environment
  + no interpreter, venv, user-site or PYTHONPATH switching
  + separate worker processes for lifecycle, not security
  + host/agent app owns sandbox policy
  + computer.* remains the auditable desktop path
```
