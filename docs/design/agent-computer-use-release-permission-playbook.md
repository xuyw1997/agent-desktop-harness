# ADH 发布与 macOS 授权落地 Playbook

日期：2026-07-03  
适用项目：`agent-desktop-harness` / ADH  
目标：用户能通过一行命令安装，并用一条 `adh grant` 完成 macOS 截图和辅助功能授权引导。

## 1. 验收目标

这个 playbook 的完成标准不是“文档写了安装命令”，而是以下路径能真实跑通：

```bash
brew install --cask adh-dev/tap/adh
adh grant
adh doctor
adh python --code 'window = computer.get_window(app="TextEdit"); emit(computer.observe(window))'
```

以及：

```bash
npm install -g @adhq/adh
adh grant
adh doctor --json
adh install mcp --client codex
```

macOS 上由 `adh python` / MCP / Robot 发出的 `computer.observe`、capture 和 action 的真实执行进程必须是同一个稳定签名的 `ADH.app`，而不是 Terminal、iTerm、Node、Python、Homebrew Ruby 或 npm package 临时路径。

可拷贝模板目录：

```text
../adh-release-scaffold/
```

该目录现在包含最小 macOS Swift app-agent、AppKit onboarding 窗口、npm launcher、Homebrew Cask、`curl | sh` installer、release workflow 和 release gate 脚本。

macOS TCC 修复准则见：

```text
../adh-release-scaffold/docs/macos-tcc-repair-runbook.md
```

Python runtime 来源、版本、trusted 执行模型和跨渠道 packaging 统一见：

```text
agent-computer-use-python-runtime-packaging-design.md
```

## 2. 一行安装策略

推荐排序：

1. Homebrew Cask：macOS 用户首选。
2. npm global package：跨平台 agent 用户首选。
3. GitHub Release 手动下载：debug / air-gapped / 企业分发。
4. `curl | sh`：官网 convenience installer，只作为薄包装。

以上正式渠道必须携带 pinned python-build-standalone CPython 3.12。`pipx`、`uv tool` 和 source install 只作为使用 host Python 的 non-hermetic developer channel，不进入正式安装推荐排序。

用户命令：

```bash
brew install --cask adh-dev/tap/adh
npm install -g @adhq/adh
curl -fsSL https://adh.dev/install.sh | sh
```

安装后统一命令：

```bash
adh grant
adh doctor
```

## 3. Release 产物

每个 `vX.Y.Z` tag 应产出：

```text
dist/release/
  github/
    ADH-X.Y.Z-macos-universal.dmg
    ADH-X.Y.Z-macos-universal.zip
    adh-X.Y.Z-windows-x64.zip
    checksums.txt
    checksums.txt.sig
    sbom.spdx.json
  npm/
    adhq-adh-X.Y.Z.tgz
  homebrew/
    Casks/adh.rb
```

每个 ZIP/npm/ADH.app artifact 内必须包含对应平台/架构的 `python-runtime`、runtime manifest、third-party notices 和 SBOM entries；正式包不得回退到系统 Python。

Alpha 阶段 Windows 只发布 x64。release metadata 明确标记 ARM64 unavailable，但不创建 ARM64 ZIP、npm placeholder 或伪架构 artifact；ARM64 只有在独立 build/sign/verify/真实机 smoke 成为 required gate 后才加入产物列表。

macOS app identity：

```text
CFBundleIdentifier: dev.adh.agent
CFBundleName: ADH
CFBundleDisplayName: ADH
Team ID: stable Developer ID team
Signing: Developer ID Application
Runtime: hardened runtime
Notarization: required
Staple: required for DMG/ZIP release
```

Dev build identity：

```text
CFBundleIdentifier: dev.adh.agent.dev
CFBundleDisplayName: ADH Dev
```

不要让 dev build 和 release build 在 System Settings 里同名。

## 4. Homebrew Cask 模板

Homebrew Cask 应负责安装 `.app`，并把 app bundle 内的 CLI 链接成 `adh`。

```ruby
cask "adh" do
  version "0.1.0"
  sha256 "REPLACE_WITH_SHA256"

  url "https://github.com/adh-dev/adh/releases/download/v#{version}/ADH-#{version}-macos-universal.dmg"
  name "ADH"
  desc "Agent desktop computer use CLI, MCP server, and Robot Framework bridge"
  homepage "https://github.com/adh-dev/adh"

  app "ADH.app"
  binary "#{appdir}/ADH.app/Contents/MacOS/adh", target: "adh"

  zap trash: [
    "~/.adh",
  ]

  caveats <<~EOS
    Before the first GUI task, run:
      adh grant
      adh doctor
  EOS
end
```

注意：

- Homebrew Cask 官方模型里，`app` 用于移动 `.app` 到 `/Applications`，`binary` 可把 bundle 内可执行文件链接到 `brew --prefix/bin`。
- 不要在 Cask `postflight` 中尝试自动写 TCC。
- `caveats` 只提示用户运行 `adh grant`，不做权限魔法。

验证：

```bash
brew audit --cask adh
brew style --fix Casks/adh.rb
brew install --cask ./Casks/adh.rb
which adh
adh doctor --json
```

## 5. npm 包模板

`package.json`：

```json
{
  "name": "@adhq/adh",
  "version": "0.1.0",
  "description": "Agent desktop computer use CLI, MCP server, and Robot Framework bridge",
  "license": "Apache-2.0",
  "bin": {
    "adh": "bin/adh"
  },
  "files": [
    "bin/",
    "scripts/",
    "dist/",
    "README.md",
    "LICENSE"
  ],
  "scripts": {
    "postinstall": "node scripts/postinstall.mjs"
  },
  "engines": {
    "node": ">=20"
  }
}
```

`bin/adh`：

```javascript
#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..");

function platformExecutable() {
  const platform = process.platform;
  const arch = process.arch;

  if (platform === "darwin") {
    return path.join(root, "dist", "darwin", arch, "ADH.app", "Contents", "MacOS", "adh");
  }
  if (platform === "win32") {
    return path.join(root, "dist", "windows", arch, "adh.exe");
  }
  if (platform === "linux") {
    return path.join(root, "dist", "linux", arch, "adh");
  }

  throw new Error(`Unsupported platform: ${platform}/${arch}`);
}

const exe = platformExecutable();
if (!fs.existsSync(exe)) {
  console.error(`ADH runtime not found for ${process.platform}/${process.arch}: ${exe}`);
  process.exit(1);
}

const result = spawnSync(exe, process.argv.slice(2), { stdio: "inherit" });
process.exit(result.status ?? 1);
```

`scripts/postinstall.mjs`：

```javascript
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

if (process.platform !== "darwin") {
  process.exit(0);
}

const sourceApp = path.join(root, "dist", "darwin", process.arch, "ADH.app");
const homeApplications = path.join(os.homedir(), "Applications");
const targetApp = path.join(homeApplications, "ADH.app");

try {
  if (!fs.existsSync(sourceApp)) process.exit(0);
  fs.mkdirSync(homeApplications, { recursive: true });

  if (!fs.existsSync(targetApp)) {
    fs.cpSync(sourceApp, targetApp, { recursive: true });
    console.log(`Installed ADH.app to ${targetApp}`);
  }

  console.log("Run `adh grant` before the first macOS GUI task.");
} catch (error) {
  console.warn(`ADH postinstall could not prepare ADH.app: ${error.message}`);
  console.warn("You can still run `adh grant`; it will repair the app location.");
}
```

注意：

- npm 官方 `bin` 字段会创建命令行入口，入口脚本必须有 node shebang。
- `postinstall` 会在 `npm install -g` 时执行，但不要在这里弹系统权限；只做稳定 app 位置准备和提示。
- `adh grant` 本身也要具备 repair fallback：如果稳定位置没有 `ADH.app`，但 npm package 内存在 app bundle，就先复制到 `~/Applications/ADH.app`，再执行稳定副本。
- 第一版可以把多平台 runtime 打进同一个包，避免 optional package 发布权限和企业代理问题。
- npm 中的 Windows runtime 与 macOS `ADH.app` 必须携带同一 Python minor/base package lock；Node launcher 只选择平台 artifact，不安装 Python dependency。

验证：

```bash
scripts/release/check-local.sh
node --check bin/adh
node --check scripts/postinstall.mjs
node tests/test-install-script.mjs
node tests/test-update-homebrew-cask.mjs
node tests/test-package-macos.mjs
node tests/test-npm-pack-dry-run.mjs
node tests/test-e2e-dry-run.mjs
node tests/test-runtime-artifacts.mjs
node tests/test-macos-app-identity.mjs
node tests/test-release-artifacts.mjs
node tests/test-repair-runbook.mjs
node tests/test-npm-launcher-repair.mjs
npm pack
npm install -g ./adhq-adh-0.1.0.tgz
adh --version
adh doctor --json
```

## 6. macOS app-agent 架构

所有需要 TCC 的调用都走 `ADH.app`：

```text
adh CLI
  ↓ resolves stable ADH.app
open -b dev.adh.agent --args --agent
  ↓ local IPC
ADH.app agent
  ↓
Accessibility / ScreenCaptureKit / targeted input
```

IPC 可选：

1. Unix domain socket：简单，适合 CLI/daemon。
2. XPC：macOS 原生，适合长期强化。
3. loopback HTTP：调试方便，但要有 token 和 localhost binding。

socket 路径：

```text
<ADH_DATA_ROOT>/run/adh.sock
```

token 文件：

```text
<ADH_DATA_ROOT>/agent-token
mode 0600
```

## 7. `adh grant` 设计

命令：

```bash
adh grant
adh grant --status --json
adh grant --open accessibility
adh grant --open screen-recording
adh grant --repair
```

行为：

```text
1. Locate stable ADH.app.
2. If npm temporary app is the only copy, copy it to ~/Applications/ADH.app.
3. Verify bundle id, code signature, notarization where possible.
4. Launch ADH.app --onboarding through LaunchServices.
5. Onboarding UI requests Accessibility and Screen Recording.
6. Poll runtime preflight.
7. Run functional probes.
8. Exit once ready.
```

不要承诺“静默授权”。macOS TCC 必须由用户确认。

## 8. Swift 权限探测骨架

`PermissionDiagnostics.swift`：

```swift
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

struct PermissionStatus: Codable {
    let accessibility: Bool
    let screenRecording: Bool
    let bundleIdentifier: String
    let bundlePath: String
}

func currentPermissionStatus(promptAccessibility: Bool = false, requestScreen: Bool = false) -> PermissionStatus {
    let bundle = Bundle.main
    let bundleId = bundle.bundleIdentifier ?? "unknown"
    let bundlePath = bundle.bundlePath

    let axOptions: NSDictionary = [
        kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: promptAccessibility
    ]
    let accessibility = AXIsProcessTrustedWithOptions(axOptions)

    let screenRecording: Bool
    if requestScreen {
        screenRecording = CGRequestScreenCaptureAccess()
    } else {
        screenRecording = CGPreflightScreenCaptureAccess()
    }

    return PermissionStatus(
        accessibility: accessibility,
        screenRecording: screenRecording,
        bundleIdentifier: bundleId,
        bundlePath: bundlePath
    )
}
```

`adh grant --status --json` 输出必须来自 app-agent 的这套诊断，CLI 不应该自己猜。

## 9. System Settings 打开策略

优先 deep link：

```text
x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility
x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture
```

如果 deep link 在某个 macOS 版本失效：

```text
open "x-apple.systempreferences:com.apple.preference.security"
```

UI 上显示短步骤：

```text
Privacy & Security → Accessibility → enable ADH
Privacy & Security → Screen & System Audio Recording → enable ADH
```

## 10. 功能探针

仅看 preflight 不够，授权完成后必须跑功能探针：

Accessibility probe：

```text
1. 读取 frontmost application。
2. 枚举窗口。
3. 至少拿到一个 AX role/title/bounds。
```

Screen probe：

```text
1. 用 ScreenCaptureKit 截取一个小区域或前台窗口。
2. 确认返回非空 image buffer。
3. 确认截图尺寸和 scale 信息可用。
```

最终 ready 条件：

```json
{
  "accessibility": {"granted": true, "probe": "passed"},
  "screen_recording": {"granted": true, "probe": "passed"},
  "app_identity": {"stable": true, "signed": true}
}
```

## 11. Release workflow 模板

`.github/workflows/release.yml` 结构：

```yaml
name: release

on:
  push:
    tags:
      - "v*.*.*"
  workflow_dispatch:

jobs:
  validate:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v4
      - name: Check scaffold completeness
        run: node scripts/release/check-scaffold-complete.mjs .
      - name: Check version consistency
        run: scripts/release/check-version-consistency.sh
      - name: Check npm package metadata
        run: node scripts/release/check-npm-package.mjs .

  build-macos:
    runs-on: macos-15
    needs: [validate]
    steps:
      - uses: actions/checkout@v4
      - name: Fetch and verify pinned Python runtime
        run: scripts/release/fetch-python-runtime.sh macos-universal
      - name: Build universal ADH.app
        run: scripts/release/build-macos.sh
      - name: Import Developer ID certificate
        run: scripts/release/import-macos-cert.sh
        env:
          ADH_CODESIGN_P12_BASE64: ${{ secrets.ADH_CODESIGN_P12_BASE64 }}
          ADH_CODESIGN_PASSWORD: ${{ secrets.ADH_CODESIGN_PASSWORD }}
      - name: Codesign
        run: scripts/release/codesign-macos.sh
      - name: Package macOS artifacts
        run: scripts/release/package-macos.sh
      - name: Check macOS app identity
        run: scripts/release/check-macos-app-identity.sh dist/release/github/ADH.app
      - name: Notarize
        run: scripts/release/notarize-macos.sh
        env:
          APPLE_NOTARY_KEY_ID: ${{ secrets.APPLE_NOTARY_KEY_ID }}
          APPLE_NOTARY_ISSUER_ID: ${{ secrets.APPLE_NOTARY_ISSUER_ID }}
          APPLE_NOTARY_API_KEY_P8_BASE64: ${{ secrets.APPLE_NOTARY_API_KEY_P8_BASE64 }}
      - name: Verify
        run: scripts/release/verify-macos.sh dist/release/github/ADH.app
      - name: Generate macOS checksums and SBOM
        run: |
          scripts/release/generate-checksums.sh dist/release/github
          node scripts/release/generate-sbom.mjs dist/release/github
      - name: Check GitHub Release artifacts
        run: node scripts/release/check-release-artifacts.mjs dist/release/github
      - name: Upload verified macOS bundle
        uses: actions/upload-artifact@v4
        with:
          name: adh-macos-release
          path: |
            dist/release/github/ADH-*-macos-universal.dmg
            dist/release/github/ADH-*-macos-universal.zip
          if-no-files-found: error

  build-windows:
    runs-on: windows-2025
    needs: [validate]
    steps:
      - uses: actions/checkout@v4
      - name: Fetch and verify pinned Python runtime
        run: pwsh scripts/release/fetch-python-runtime.ps1 windows
      - name: Build Windows
        run: pwsh scripts/release/build-windows.ps1
      - name: Sign Windows
        run: pwsh scripts/release/sign-windows.ps1
      - name: Verify Windows
        run: pwsh scripts/release/verify-windows.ps1
      - name: Package Windows x64
        run: pwsh scripts/release/package-windows.ps1
      - name: Upload verified Windows bundle
        uses: actions/upload-artifact@v4
        with:
          name: adh-windows-x64-release
          path: |
            dist/release/github/adh-*-windows-x64.zip
            dist/release/metadata/windows.json
          if-no-files-found: error

  package-npm:
    runs-on: ubuntu-24.04
    needs: [build-macos, build-windows]
    steps:
      - uses: actions/checkout@v4
      - name: Download verified macOS bundle
        uses: actions/download-artifact@v4
        with:
          name: adh-macos-release
          path: dist/release/github
      - name: Download verified Windows bundle
        uses: actions/download-artifact@v4
        with:
          name: adh-windows-x64-release
          path: dist/release
      - name: Verify downloaded manifests and checksums
        run: node scripts/release/check-runtime-artifacts.mjs dist/release
      - name: Build npm staging package
        run: node scripts/npm/build-packages.mjs --out-dir dist/npm-staging
      - name: Smoke test npm package metadata
        run: node scripts/release/check-npm-package.mjs dist/npm-staging
      - name: Check runtime artifacts in npm package
        run: node scripts/release/check-runtime-artifacts.mjs dist/npm-staging/adh
      - name: Upload verified npm package
        uses: actions/upload-artifact@v4
        with:
          name: adh-npm-package
          path: dist/npm-staging/adhq-adh-*.tgz
          if-no-files-found: error

  publish:
    runs-on: ubuntu-24.04
    needs: [package-npm]
    steps:
      - uses: actions/checkout@v4
      - uses: actions/download-artifact@v4
        with:
          name: adh-macos-release
          path: dist/release/github
      - uses: actions/download-artifact@v4
        with:
          name: adh-windows-x64-release
          path: dist/release
      - uses: actions/download-artifact@v4
        with:
          name: adh-npm-package
          path: dist/npm-staging
      - name: Final manifest and checksum gate
        run: node scripts/release/check-release-artifacts.mjs dist/release
      - name: Publish GitHub Release
        run: gh release create "$GITHUB_REF_NAME" dist/release/github/*
      - name: Publish npm
        run: npm publish dist/npm-staging/adhq-adh-*.tgz --provenance --access public
      - name: Update Homebrew tap
        run: scripts/release/update-homebrew-cask.sh
```

## 12. Release gate

必须全部通过：

```bash
scripts/release/check-version-consistency.sh
node scripts/release/check-python-runtime-lock.mjs packaging/python-runtime.lock.json
scripts/release/build-macos.sh
scripts/release/verify-macos.sh
scripts/release/package-macos.sh
scripts/release/check-macos-app-identity.sh dist/release/github/ADH.app
scripts/release/generate-checksums.sh dist/release/github
node scripts/release/generate-sbom.mjs dist/release/github
node scripts/release/check-release-artifacts.mjs dist/release/github
scripts/release/build-windows.ps1
node scripts/npm/build-packages.mjs --out-dir dist/npm-staging
node scripts/release/check-npm-package.mjs dist/npm-staging
node scripts/release/check-runtime-artifacts.mjs dist/npm-staging/adh
brew audit --cask packaging/homebrew/Casks/adh.rb
```

每个平台/架构 runtime bundle 只能由对应 build job 生成一次。package-npm 与 publish 必须下载并校验该不可变 artifact；不得在下游 job 重新 build、重新签名或从不同 staging tree 拼出第二份 Windows runtime。Windows verify 是 build job 上传 artifact 之前的 required gate，失败时 ZIP、npm 和 publish 全部不可继续。

Windows build、sign、verify、package 的具体 gate 不在本文展开，见：

```text
agent-computer-use-windows-dev-release-design.md
agent-computer-use-python-runtime-packaging-design.md
```

macOS verify：

```bash
codesign --verify --deep --strict --verbose=2 "ADH.app"
spctl --assess --type execute --verbose "ADH.app"
xcrun stapler validate "ADH.app"
"ADH.app/Contents/MacOS/adh" --version
"ADH.app/Contents/MacOS/adh" doctor --json
"ADH.app/Contents/MacOS/adh" grant --status --json
```

`doctor` 必须证明 `python_runtime.mode=embedded`、provider/version/ABI/checksum/manifest/base-package-lock 一致，并声明 `execution_trust_model=host_enforced`、`worker_is_security_sandbox=false`。

本机授权 E2E：

```bash
ADH_E2E_DRY_RUN=1 scripts/e2e/macos-permission-onboarding.sh
scripts/e2e/macos-permission-onboarding.sh
```

需要断言：

- onboarding 可打开。
- `adh grant --status --json` 能区分 missing/granted。
- 用户完成授权后 UI 自动收敛。
- `adh doctor --json` 与 `adh grant --status --json` 状态一致。
- `adh python` 中请求 screenshot 的 `computer.observe` 返回非空 image artifact。
- `adh python` 中请求 tree 的 `computer.observe` 返回 AX tree。

## 13. 错误恢复

`adh grant --repair` 必须覆盖：

```text
multiple_app_copies
  找到 /Applications、~/Applications、npm package、Homebrew Caskroom 里的 ADH.app。
  推荐稳定副本。

wrong_tcc_target
  发现 Terminal/node/python 有授权但 ADH.app 没授权。
  告知用户要授权 ADH.app。

unsigned_or_adhoc
  dev build 可以继续，但提示 release 需要 Developer ID。

stale_tcc_record
  给出 tccutil reset 命令，不默认执行。

screen_recording_requires_restart
  提示重启 ADH.app agent。
```

不要自动执行：

```bash
tccutil reset Accessibility dev.adh.agent
tccutil reset ScreenCapture dev.adh.agent
```

只打印建议，让用户明确确认。

## 14. 参考依据

- Homebrew Cask Cookbook：`app` 安装 `.app`，`binary` 链接 CLI，`zap` 清理用户文件，`caveats` 提示安装后步骤。
- npm package docs：`bin` 提供命令入口；入口脚本需要 shebang；lifecycle scripts 中 `postinstall` 会在 `npm install -g` 时运行。
- Apple APIs：`AXIsProcessTrustedWithOptions` 用于 Accessibility 信任检查/提示；`CGPreflightScreenCaptureAccess` 和 `CGRequestScreenCaptureAccess` 用于 Screen Capture 预检/请求。
- 本地参考：`open-codex-computer-use` 的 npm staging、macOS app-agent/TCC 经验；`clawdcursor` 的 `grant`、Swift host app、permission-check/screenshot 经验。
