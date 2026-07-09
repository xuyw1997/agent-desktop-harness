# ADH 开发期冒烟 Case 设计

日期：2026-07-06

本文定义 Agent Desktop Harness 开发期需要长期保留的冒烟 case。所有 smoke case 都使用真实系统 app 和真实桌面状态。

Windows 端 S0/S1 的 Notepad、Calculator、Settings、DPI、UIPI 和 foreground escalation 细案见：

```text
agent-computer-use-windows-dev-release-design.md
```

## 1. 分层原则

```text
S0: real-app fast smoke
  依赖真实桌面和真实 app。
  验证 CLI、dev runtime、target management、observe、MCP self-test 的最小闭环。
  每天开发、driver 改动后优先跑。

S1: real-app interaction smoke
  依赖真实桌面和真实 app。
  验证输入、组合键、按钮 invoke、stale snapshot、截断 artifact 搜索、RPA draft。
  重要功能改动、平台 backend 改动后跑。

S2: release smoke
  验证安装、签名、公证、TCC、MCP client 配置。
  release candidate 跑。
```

冒烟 case 只验证“系统是否活着”和“关键协议是否闭合”。不要把长流程业务自动化、复杂 OCR、browser/CDP、企业环境权限策略放进冒烟层。

## 2. 命令命名原则

开发期 smoke 默认使用 `adh dev ...`，避免污染正式 `ADH.app`、正式 TCC 授权、正式 socket、正式日志目录。

```text
S0 / S1:
  使用 adh dev ...
  面向开发者、真实系统 app、ADH Dev.app、dev daemon。

S2:
  使用 adh ...
  面向 release candidate，验证用户真实安装路径。
```

日常开发入口：

```bash
adh dev smoke s0
adh dev smoke s1
adh dev smoke all
```

release candidate 入口：

```bash
adh smoke s2
```

## 3. S0: 真实 app 快速冒烟

### S0-01 CLI bootstrap

目的：确认 CLI 入口、版本、dev runtime、JSON 输出没有坏。

步骤：

```bash
adh --version
adh dev doctor --json
```

通过标准：

- `adh --version` 返回 semver。
- `doctor --json` 是稳定 schema。
- `doctor` 输出包含 `platform`、`runtime`、`permissions`、`ready`、`issues`。
- dev 模式指向 `ADH Dev.app` / dev daemon / dev data directory。

### S0-02 target management

目的：确认 ADH 能启动真实 app，并用 app/window 视角返回高信号目标摘要。

macOS：

```bash
adh dev launch --app TextEdit
adh dev list-windows --app TextEdit --json
adh dev focus --app TextEdit
```

Windows：

```powershell
adh dev launch --app notepad
adh dev list-windows --app notepad --json
adh dev focus --app notepad
```

通过标准：

- 能启动真实 app。
- 能拿到至少一个 window。
- window 记录包含 stable id、title、bounds、pid/process id。
- 输出是 app/window 摘要，不是进程列表噪声。

### S0-03 observe compact real window

目的：确认真实平台 backend 能同时拿 screenshot 和 accessibility tree，并返回 compact view。

macOS：

```bash
adh dev observe --app TextEdit --json
```

Windows：

```powershell
adh dev observe --app notepad --json
```

通过标准：

- 返回 `snapshot_id`。
- 返回 screenshot artifact。
- 返回 compact tree lines。
- 至少有一个可操作文本区域元素。
- `structuredContent` 不包含完整元素树。
- artifact 里有完整 tree、elements jsonl、screenshot。

### S0-04 element_index action resolution

目的：确认 `snapshot_id + element_index` 能在真实窗口中解析到内部 selector，并写入完整日志。

步骤：

```bash
adh dev observe --app TextEdit --json
adh dev click --snapshot-id <snapshot_id> --element-index <editor>
```

Windows 把 TextEdit 换成 Notepad。

通过标准：

- action 通过 `snapshot_id + element_index` 找到元素。
- 给 agent 的输出保持简短。
- event log 记录 `snapshot_id`、`element_index`、selector、action_path、before/after summary。
- 日志包含足够信息用于 RPA 生成，但 action response 不把完整 selector 放进默认上下文。

### S0-05 MCP self-test with real app

目的：确认 MCP server 能启动，并用真实 app 完成最小 observe。

macOS：

```bash
adh dev mcp --self-test --app TextEdit
```

Windows：

```powershell
adh dev mcp --self-test --app notepad
```

通过标准：

- MCP initialize 成功。
- tools list 只包含 public tools。
- 不暴露 `uia_tree`、`ax_tree`、`post_message`、`send_input`、`screenshot` 等底层/debug-only tool。
- self-test 完成一次真实 app `observe`。

## 4. S1: 真实 app 交互冒烟

### S1-01 type text into editor

目的：确认最小真实输入闭环。

步骤：

```bash
adh dev observe --app TextEdit --json
adh dev click --element-index <editor>
adh dev type-text "ADH smoke test"
adh dev observe --app TextEdit --json
```

Windows 把 TextEdit 换成 Notepad。

通过标准：

- 文本进入编辑区。
- 后续 observe 能看到 `ADH smoke test`。
- event log 记录输入策略：direct set value、platform text pattern、clipboard fallback 或 keyboard injection。
- 如果使用 clipboard fallback，日志必须记录 clipboard save/restore。

### S1-02 combo key

目的：确认组合键可以稳定表达和执行。

步骤：

```bash
adh dev press-key --keys mod+f
adh dev type-text "ADH smoke test"
adh dev press-key --key Escape
```

通过标准：

- macOS 上 `mod+f` 映射为 `Cmd+F`。
- Windows 上 `mod+f` 映射为 `Ctrl+F`。
- find UI 出现并接收文本。
- 日志记录规范化 key sequence 和平台实际 key sequence。

### S1-03 click button / invoke control

目的：确认 button 类控件优先走结构化 action。

步骤：

```bash
adh dev launch --app Calculator
adh dev observe --app Calculator --json
adh dev click --element-index <button_1>
adh dev click --element-index <button_plus>
adh dev click --element-index <button_2>
adh dev click --element-index <button_equals>
adh dev observe --app Calculator --json
```

通过标准：

- 计算结果为 `3`。
- macOS 优先使用 AX press/action。
- Windows 优先使用 UIA InvokePattern。
- 失败时返回结构化 fallback reason，而不是静默改用全局坐标。

### S1-04 stale element after UI change

目的：确认真实 app 中 UI 变化后旧元素索引不会误点。

步骤：

```bash
adh dev observe --app TextEdit --json
# 手动或命令触发布局变化，例如打开 Save dialog
adh dev click --snapshot-id <old_snapshot> --element-index <old_index>
```

通过标准：

- 返回 `stale_snapshot` 或 `element_not_found`。
- recovery 指向重新 `observe`。
- 不猜测相同坐标的新控件。

### S1-05 artifact search for large tree

目的：确认真实复杂窗口被截断后，agent 能用系统搜索工具找元素。

macOS：

```bash
adh dev observe --app "System Settings" --json
command -v rg
rg -n "Privacy|Accessibility|Display" ~/.adh-dev/sessions/<session>/snapshots/<snapshot>/tree.txt
```

Windows：

```powershell
adh dev observe --app Settings --json
Get-Command rg
rg -n "Privacy|Accessibility|Display" $env:USERPROFILE\.adh-dev\sessions\<session>\snapshots\<snapshot>\tree.txt
```

通过标准：

- observe 返回 `truncated=true`。
- artifact 文件存在。
- `rg` 能搜到 tree line。
- 搜索结果里的 line 能映射回 `element_index`。

### S1-06 policy block with real sensitive app

目的：确认敏感目标默认阻止 observe/action。

步骤：

```bash
adh dev observe --app "Keychain Access" --json
```

Windows 使用 Credential Manager 或安全设置页作为目标。

通过标准：

- 返回 `policy_denied`。
- 不生成可读完整 tree artifact。
- 日志记录 deny reason。
- 不返回敏感文本。

### S1-07 RPA draft from real session log

目的：确认从真实 app 操作日志到 Robot task 的基础链路没有断。

步骤：

```bash
adh dev rpa draft --session latest --out /tmp/adh-real-app-smoke.robot
adh dev rpa validate /tmp/adh-real-app-smoke.robot
```

通过标准：

- 生成 `.robot` 文件。
- Robot task 不写死旧 `element_index`。
- 使用 selector/locator 风格表达可复用动作。
- validate 通过。

## 5. S2: release 前冒烟

### S2-01 macOS permission owner

目的：确认正式能力由稳定 `ADH.app` 持有，不由 Terminal/Node/Python 持有。

步骤：

```bash
adh grant --status --json
adh doctor --json
```

通过标准：

- bundle id 是正式 bundle id。
- app path 是 `/Applications/ADH.app` 或 `~/Applications/ADH.app`。
- `doctor` 与 `grant --status` 使用同一套权限诊断。
- Accessibility 和 Screen Recording 状态可解释。

### S2-02 install channel smoke

目的：确认 Homebrew/npm 安装后的 CLI 指向同一个稳定 runtime。

步骤：

```bash
brew install --cask adh-dev/tap/adh
adh --version
adh doctor --json

npm install -g @adhq/adh
adh --version
adh doctor --json
```

通过标准：

- 两个渠道安装后 `adh --version` 一致。
- macOS 上最终授权主体仍是 `ADH.app`。
- npm 不是长期 TCC 授权对象。

### S2-03 MCP client config smoke

目的：确认不用手写 JSON 也能接入 MCP client。

macOS：

```bash
adh install mcp --client codex
adh install skill --client codex
adh mcp --stdio --self-test --app TextEdit
```

Windows：

```powershell
adh install mcp --client codex
adh install skill --client codex
adh mcp --stdio --self-test --app notepad
```

通过标准：

- 输出写入的配置文件路径。
- 输出备份路径。
- `--self-test` 能完成 initialize/tools/list/one real app observe。

## 6. 推荐最小命令集合

开发期先实现这些聚合命令：

```bash
adh dev smoke s0
adh dev smoke s1
adh smoke s2
adh dev smoke all
```

命令语义：

```text
adh dev smoke s0
  real app fast smoke: doctor + target management + observe + MCP self-test

adh dev smoke s1
  real app interaction smoke: input + combo key + invoke + stale snapshot + artifact search + RPA draft

adh smoke s2
  release smoke: install + permission + MCP client config against real app
```

`s1` 必须支持按平台筛选：

```bash
adh dev smoke s1 --platform macos
adh dev smoke s1 --platform windows
```

`s1` 必须支持只跑一个 case：

```bash
adh dev smoke run S1-03
```

## 7. 不放进开发冒烟的内容

以下内容放到集成测试或专项测试，不放进日常 smoke：

- OCR 准确率。
- browser/CDP backend。
- 大型商业软件完整流程。
- 企业 MDM/PPPC 策略。
- 多显示器/多 Space/远程桌面矩阵。
- 性能 benchmark。
- 长时间稳定性测试。
- LLM agent 自主完成复杂任务。

## 8. 第一版优先级

第一版先做 6 个：

```text
P0-1 S0-01 CLI bootstrap
P0-2 S0-02 target management
P0-3 S0-03 observe compact real window
P0-4 S0-04 element_index action resolution
P0-5 S1-01 type text into editor
P0-6 S1-03 click button / invoke control
```

这 6 个通过后，说明 ADH 最核心的开发链路已经连上：

```text
dev runtime starts
  → real app can be launched and selected
  → observe returns compact view
  → snapshot_id + element_index resolves action
  → real text input can be verified
  → real button invoke can be verified
```
