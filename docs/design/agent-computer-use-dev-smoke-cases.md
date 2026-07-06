# ADH 开发期冒烟 Case 设计

日期：2026-07-06

本文定义 Agent Desktop Harness 开发期需要长期保留的冒烟 case。目标不是覆盖完整平台矩阵，而是在每次开发后快速确认核心闭环没有断。

## 1. 分层原则

```text
S0: no-desktop smoke
  不依赖真实 GUI 权限。
  使用 mock backend / fixture snapshot / schema validation。
  每次提交、每次 PR 都跑。

S1: local-desktop smoke
  依赖开发机真实桌面。
  macOS 使用 TextEdit / Finder / Calculator。
  Windows 使用 Notepad / Calculator / Explorer。
  每天开发、driver 改动、release 前跑。

S2: release smoke
  验证安装、签名、公证、TCC、MCP client 配置。
  release candidate 跑。
```

冒烟 case 只验证“系统是否活着”和“关键协议是否闭合”。不要把长流程业务自动化、复杂 OCR、浏览器 CDP、企业环境权限策略放进冒烟层。

## 2. S0: 不依赖桌面的快速冒烟

### S0-01 CLI bootstrap

目的：确认 CLI 入口、版本、配置目录、JSON 输出没有坏。

步骤：

```bash
adh --version
adh doctor --json --backend mock
```

通过标准：

- `adh --version` 返回 semver。
- `doctor --json` 是稳定 schema。
- `doctor` 输出包含 `platform`、`backend`、`permissions`、`ready`、`issues`。
- mock backend 下不访问真实 AX/UIA/WGC/TCC。

### S0-02 MCP handshake

目的：确认 MCP server 能启动，并且只暴露上层工具面。

步骤：

```bash
adh mcp --backend mock
```

通过标准：

- MCP initialize 成功。
- tools list 只包含 public tools。
- 不暴露 `uia_tree`、`ax_tree`、`post_message`、`send_input`、`screenshot` 等底层/debug-only tool。
- `observe` 存在，并覆盖 screenshot + tree + metadata。

### S0-03 fixture observe compact view

目的：确认 `observe` 给模型看的内容足够短，完整信息进 artifact。

步骤：

```bash
adh observe --backend mock --fixture docs/fixtures/simple-form.json --json
```

通过标准：

- 返回 `snapshot_id`。
- 文本里使用 tree line。
- 每个可操作元素有 `element_index`。
- `structuredContent` 不包含完整元素树。
- artifact 里有完整 tree、elements jsonl、screenshot placeholder。

### S0-04 element_index action resolution

目的：确认 `snapshot_id + element_index` 能解析到内部 selector，并写入完整日志。

步骤：

```bash
adh observe --backend mock --fixture docs/fixtures/simple-form.json --json
adh click --snapshot-id snap_fixture --element-index 3 --backend mock
```

通过标准：

- action 通过 `snapshot_id + element_index` 找到元素。
- 给 agent 的输出保持简短。
- event log 记录 `snapshot_id`、`element_index`、selector、action_path、before/after summary。
- 日志包含足够信息用于 RPA 生成，但 action response 不把完整 selector 泄到默认上下文。

### S0-05 stale snapshot recovery

目的：确认 UI 变化后旧元素索引不会被静默误用。

步骤：

```bash
adh click --snapshot-id snap_old --element-index 3 --backend mock
```

通过标准：

- 如果 snapshot 已过期，返回 `stale_snapshot`。
- 响应明确提示重新 `observe`。
- 不自动猜新元素。

### S0-06 observe truncation + external search hint

目的：确认元素很多时不会把完整 tree 塞进模型上下文。

步骤：

```bash
adh observe --backend mock --fixture docs/fixtures/large-tree.json --json
```

通过标准：

- 返回 `truncated=true`。
- 文本末尾包含 full searchable tree artifact 路径。
- 给出先检查 `rg`、`grep`、`awk`、`Select-String`、`findstr` 的提示。
- 不提供 MCP search tool。
- 不提供 `adh snapshot search`。

### S0-07 policy block

目的：确认敏感目标默认阻止 observe/action。

步骤：

```bash
adh observe --backend mock --fixture docs/fixtures/password-manager.json --json
```

通过标准：

- 返回 `policy_denied`。
- 不生成可读完整 tree artifact。
- 日志记录 deny reason。
- 不返回敏感文本。

### S0-08 RPA draft from session log

目的：确认从 agent 探索日志到 Robot task 的基础链路没有断。

步骤：

```bash
adh rpa draft --session fixtures/session-simple-form --out /tmp/adh-simple-form.robot
adh rpa validate /tmp/adh-simple-form.robot
```

通过标准：

- 生成 `.robot` 文件。
- Robot task 不写死旧 `element_index`。
- 使用 selector/locator 风格表达可复用动作。
- validate 通过。

## 3. S1: 本地真实桌面冒烟

### S1-01 app launch + list windows

目的：确认 ADH 能发现目标 app 和窗口。

macOS fixture：

```bash
adh launch --app TextEdit
adh list-windows --app TextEdit --json
```

Windows fixture：

```powershell
adh launch --app notepad
adh list-windows --app notepad --json
```

通过标准：

- 能启动 app。
- 能拿到至少一个 window。
- window 记录包含 stable id、title、bounds、pid/process id。

### S1-02 observe real window

目的：确认真实平台 backend 能同时拿 screenshot 和 accessibility tree。

macOS：

```bash
adh observe --app TextEdit --json
```

Windows：

```powershell
adh observe --app notepad --json
```

通过标准：

- 返回 `snapshot_id`。
- 返回 screenshot artifact。
- 返回 compact tree lines。
- 至少有一个可操作文本区域元素。
- macOS 日志记录 AX action path。
- Windows 日志记录 UIA action path。

### S1-03 type text into editor

目的：确认最小真实输入闭环。

步骤：

```bash
adh observe --app TextEdit --json
adh click --element-index <editor>
adh type-text "ADH smoke test"
adh observe --app TextEdit --json
```

Windows 把 TextEdit 换成 Notepad。

通过标准：

- 文本进入编辑区。
- 后续 observe 能看到 `ADH smoke test`。
- event log 记录输入策略：direct set value、platform text pattern、clipboard fallback 或 keyboard injection。
- 如果使用 clipboard fallback，日志必须记录 clipboard save/restore。

### S1-04 click button / invoke control

目的：确认 button 类控件优先走结构化 action。

macOS fixture：Calculator。

Windows fixture：Calculator。

步骤：

```bash
adh launch --app Calculator
adh observe --app Calculator --json
adh click --element-index <button_1>
adh click --element-index <button_plus>
adh click --element-index <button_2>
adh click --element-index <button_equals>
adh observe --app Calculator --json
```

通过标准：

- 计算结果为 `3`。
- macOS 优先使用 AX press/action。
- Windows 优先使用 UIA InvokePattern。
- 失败时返回结构化 fallback reason，而不是静默改用全局坐标。

### S1-05 stale element after UI change

目的：确认真实 app 中 UI 变化后旧元素索引不会误点。

步骤：

```bash
adh observe --app TextEdit --json
# 手动或命令触发布局变化，例如打开 Save dialog
adh click --snapshot-id <old_snapshot> --element-index <old_index>
```

通过标准：

- 返回 `stale_snapshot` 或 `element_not_found`。
- recovery 指向重新 `observe`。
- 不猜测相同坐标的新控件。

### S1-06 artifact search for large tree

目的：确认真实复杂窗口被截断后，agent 能用系统搜索工具找元素。

fixture：

- macOS: System Settings。
- Windows: Settings 或 Explorer。

步骤：

```bash
adh observe --app "System Settings" --json
command -v rg
rg -n "Privacy|Accessibility|Display" ~/.adh/sessions/<session>/snapshots/<snapshot>/tree.txt
```

Windows：

```powershell
adh observe --app Settings --json
Get-Command rg
rg -n "Privacy|Accessibility|Display" $env:USERPROFILE\.adh\sessions\<session>\snapshots\<snapshot>\tree.txt
```

通过标准：

- observe 返回 `truncated=true`。
- artifact 文件存在。
- `rg` 能搜到 tree line。
- 搜索结果里的 line 能映射回 `element_index`。

## 4. S2: release 前冒烟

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

步骤：

```bash
adh install mcp --client codex
adh install skill --client codex
adh mcp --stdio --self-test
```

通过标准：

- 输出写入的配置文件路径。
- 输出备份路径。
- `--self-test` 能完成 initialize/tools/list/one mock observe。

## 5. 推荐最小命令集合

开发期先实现这些聚合命令：

```bash
adh smoke s0
adh smoke s1
adh smoke s2
adh smoke all
```

命令语义：

```text
adh smoke s0
  mock backend + fixture snapshots + MCP schema + RPA draft

adh smoke s1
  local desktop real app smoke

adh smoke s2
  install / permission / MCP client release smoke
```

`s1` 必须支持按平台筛选：

```bash
adh smoke s1 --platform macos
adh smoke s1 --platform windows
```

`s1` 必须支持只跑一个 case：

```bash
adh smoke run S1-03
```

## 6. 不放进开发冒烟的内容

以下内容放到集成测试或专项测试，不放进日常 smoke：

- OCR 准确率。
- browser/CDP backend。
- 大型商业软件完整流程。
- 企业 MDM/PPPC 策略。
- 多显示器/多 Space/远程桌面矩阵。
- 性能 benchmark。
- 长时间稳定性测试。
- LLM agent 自主完成复杂任务。

## 7. 第一版优先级

第一版先做 6 个：

```text
P0-1 S0-01 CLI bootstrap
P0-2 S0-02 MCP handshake
P0-3 S0-03 fixture observe compact view
P0-4 S0-04 element_index action resolution
P0-5 S1-02 observe real window
P0-6 S1-03 type text into editor
```

这 6 个通过后，说明 ADH 最核心的开发链路已经连上：

```text
CLI/MCP starts
  → observe returns compact view
  → snapshot_id + element_index resolves action
  → real desktop backend can observe
  → real text input can be verified
```

