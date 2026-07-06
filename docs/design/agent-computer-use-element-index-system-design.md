# ADH Element Index 与 Snapshot 定位系统设计

日期：2026-07-06

本文定义 `observe` 与 `click` / `type_text` / `set_value` / `scroll` / `drag` 等动作工具之间的元素索引协议。

最终结论：

```text
给 agent 看：文本 tree line + element_index
工具定位：snapshot_id + element_index
系统内部：snapshot store 保存完整 element record / selector / native handle
日志记录：resolved element、selector、action_path、stale/relocation 细节
不引入 ref_id / target_ref 作为核心术语
```

## 1. 为什么不返回完整 JSON 元素树

完整 AX/UIA tree 很大，复杂应用里可能有几千到上万个节点。把每个元素的 selector、native payload、bounds、actions 都返回给模型，会快速消耗上下文，并且让模型被平台细节干扰。

ADH 默认不把完整树返回给 agent。`observe` 生成两份输出：

```text
1. Agent view
   文本 tree line + screenshot
   用于模型决策

2. Full snapshot store
   完整 tree、selector、native handle、action paths、diagnostics
   用于动作解析、日志、RPA、debug
```

这吸收 open-codex-computer-use 的有效实践：模型看到的是可读文本树和数字索引；runtime 内部保存 index 到真实元素记录的映射。

## 2. observe 给 agent 的文本格式

`observe` 默认返回文本 tree lines，而不是 JSON element array。

示例：

```text
App=com.apple.TextEdit (pid 1234)
Window: "Untitled", App: TextEdit.
0 standard window "Untitled" Frame: x=0, y=0, w=900, h=700
    1 toolbar
        2 button "Share" Frame: x=812, y=12, w=32, h=28
        3 button "Search" Frame: x=852, y=12, w=32, h=28
    4 scroll area
        5 text area "Document" (focused, settable) Value: "Hello..." Frame: x=24, y=88, w=852, h=560

The focused UI element is 5 text area "Document" (focused, settable) Value: "Hello...".
```

文本 tree line 规则：

- 每个可引用元素一行。
- 行首数字是 `element_index`。
- 缩进表达父子层级。
- 只展示模型需要的字段：role、name/title、关键 state、短 value、frame。
- 默认截断长文本。
- 默认过滤无意义 wrapper/container。
- 默认隐藏 native selector、platform payload、完整 actions。

## 3. observe 的 structuredContent

MCP `observe` 的 `structuredContent` 只放轻量元信息，不放完整元素树。

```json
{
  "snapshot_id": "snap_000123",
  "app": "TextEdit",
  "window": "Untitled",
  "pid": 1234,
  "element_count": 6,
  "raw_node_count": 842,
  "text_truncated": true,
  "image_artifact_id": "img_000123"
}
```

`screenshot` 作为 MCP image content 返回。CLI 可以通过 `adh screenshot` 保存图片 artifact。

## 4. 元素引用协议

ADH 不引入单独的 `ref_id`。完整元素引用由两个字段组成：

```text
snapshot_id + element_index
```

默认动作调用可以省略 `snapshot_id`，系统使用当前 app/window 的最新 snapshot。

默认调用：

```json
{
  "app": "TextEdit",
  "element_index": "5",
  "text": "hello"
}
```

等价于：

```text
latest_snapshot_for(TextEdit) + element_index=5
```

精确调用：

```json
{
  "app": "TextEdit",
  "snapshot_id": "snap_000123",
  "element_index": "5",
  "text": "hello"
}
```

这用于多 snapshot 并存、CLI 调试、测试、RPA replay。

## 5. Snapshot Store

每次 `observe` 生成 full snapshot store。它保存在 session 内部，不默认进入模型上下文。

```json
{
  "snapshot_id": "snap_000123",
  "app": {
    "name": "TextEdit",
    "pid": 1234,
    "bundle_id": "com.apple.TextEdit"
  },
  "window": {
    "title": "Untitled",
    "window_id": "w_001",
    "bounds": [0, 0, 900, 700]
  },
  "elements": {
    "5": {
      "element_index": "5",
      "role": "text area",
      "name": "Document",
      "value_preview": "Hello...",
      "bounds": [24, 88, 852, 560],
      "state": ["focused", "settable"],
      "selector": {
        "semantic": {
          "role": "text area",
          "name": "Document"
        },
        "tree": {
          "path_from_window": [0, 1, 0],
          "depth": 2,
          "sibling_index": 0
        },
        "visual": {
          "bounds": [24, 88, 852, 560],
          "region": "main_content"
        },
        "native": {
          "platform": "macos",
          "ax_role": "AXTextArea",
          "ax_identifier": null,
          "ax_title": "Document"
        }
      },
      "available_action_paths": [
        "macos.ax.set_value",
        "macos.cg_event.keyboard"
      ],
      "native_handle": {
        "kind": "AXUIElement",
        "stored_in_process": true
      }
    }
  }
}
```

Windows snapshot store 使用同一外壳，`native` 内容不同：

```json
{
  "native": {
    "platform": "windows",
    "control_type": "Edit",
    "automation_id": "DocumentTextBox",
    "name": "Document",
    "runtime_id": [42, 91, 3],
    "hwnd": "0x00012345"
  }
}
```

## 6. 动作工具解析流程

所有 element-targeted 动作使用同一流程：

```text
action input
  ↓
resolve snapshot
  ↓
resolve element_index
  ↓
load element record from snapshot store
  ↓
validate current target
  ↓
relocate if stale and safe
  ↓
select action_path
  ↓
dispatch
  ↓
verify
  ↓
write action log
```

### 6.1 resolve snapshot

```text
if snapshot_id provided:
  use that snapshot
else:
  use latest snapshot for app/window in current session
```

如果找不到 snapshot：

```json
{
  "error": "missing_snapshot",
  "recovery": "observe"
}
```

### 6.2 resolve element_index

```text
snapshot.elements[element_index]
```

如果找不到 index：

```json
{
  "error": "unknown_element_index",
  "snapshot_id": "snap_000123",
  "element_index": "99",
  "recovery": "observe"
}
```

### 6.3 stale check

动作前检查：

- snapshot 是否过旧。
- app/window 是否仍匹配。
- native handle 是否仍有效。
- role/name/state 是否仍匹配。
- bounds 是否严重漂移。

如果轻微变化，backend 使用 selector 尝试 relocation。

如果 relocation 失败：

```json
{
  "error": "stale_element",
  "snapshot_id": "snap_000123",
  "element_index": "5",
  "recovery": "observe"
}
```

## 7. Selector 的用途

Selector 是系统内部定位线索，不默认返回给 agent。

实时操作中：

```text
element_index → element record → native handle / selector → action
```

RPA 生成中：

```text
action log → selector → Robot locator
```

RPA 回放中：

```text
Robot locator → selector resolver → current element → action
```

Selector 不替代 `element_index`。`element_index` 用于当前交互，selector 用于恢复、生成 RPA 和回放。

## 8. Selector 多匹配处理

Selector 匹配到多个候选时，ADH 不选择第一个。它执行打分和歧义检测。

匹配流程：

```text
1. Collect candidates in same app/window.
2. Filter by hard constraints:
   - role/control type
   - visibility
   - enabled state when required
   - app/window scope
3. Score candidates:
   - native id
   - name/value/label
   - ancestor context
   - nearby text
   - visual proximity
   - tree path similarity
4. If unique high-confidence match, select it.
5. If ambiguous, return ambiguous_selector.
6. If not found, return selector_not_found.
```

歧义返回：

```json
{
  "error": "ambiguous_selector",
  "snapshot_id": "snap_000123",
  "element_index": "5",
  "candidates": [
    {"current_element_index": "8", "name": "Save", "context": "toolbar", "score": 112},
    {"current_element_index": "19", "name": "Save", "context": "dialog footer", "score": 105}
  ],
  "recovery": "observe"
}
```

RPA 生成时遇到歧义，generator 自动增强 selector：

```text
role + name
  → add ancestor
  → add region
  → add near_text
  → add native id
  → add relative position
```

增强失败时，生成 `NEEDS_REVIEW` 注释，不生成会乱点的步骤。

## 9. 日志记录

给 agent 的内容保持精简，但日志必须完整。

动作日志示例：

```json
{
  "event_id": "evt_000042",
  "kind": "action",
  "tool": "type_text",
  "input": {
    "app": "TextEdit",
    "element_index": "5",
    "text_length": 11
  },
  "resolved": {
    "snapshot_id": "snap_000123",
    "element_index": "5",
    "role": "text area",
    "name": "Document",
    "bounds": [24, 88, 852, 560],
    "selector_summary": "role=text area name=Document path=[0,1,0]"
  },
  "stale_check": {
    "status": "fresh",
    "relocated": false
  },
  "dispatch": {
    "action_path": "macos.ax.set_value",
    "path_hint": null,
    "fallback_used": false
  },
  "verification": {
    "strategy": "post_observe",
    "status": "passed"
  }
}
```

日志记录更多信息，但这些信息不进入默认 `observe` 给 agent 的文本。

## 10. observe 截断与本地搜索工具

复杂 app 的完整 tree 很大。`observe` 默认只返回短文本 tree lines；完整 tree 写入本地 artifact。模型需要找被截断的目标元素时，使用系统已有搜索工具搜索 artifact。

第一版不提供：

```text
MCP search tool
adh snapshot search
ADH 内置 regex search 兜底
```

第一版采用：

```text
full tree artifact + local search tools
```

### 10.1 observe 截断返回

当返回内容被截断时，`observe` 文本末尾追加：

```text
[truncated]
raw_nodes=8420 rendered_lines=1200 returned_lines=80

Full searchable tree:
  /Users/me/.adh/sessions/s_001/snapshots/snap_000123/tree.txt

Element JSONL:
  /Users/me/.adh/sessions/s_001/snapshots/snap_000123/elements.jsonl

Search workflow:
  1. Check available search tools.
  2. Prefer ripgrep.
  3. Use grep/awk or PowerShell tools if ripgrep is unavailable.
  4. If no search tool exists, ask the user to install ripgrep.
```

`structuredContent` 增加：

```json
{
  "snapshot_id": "snap_000123",
  "truncated": true,
  "raw_node_count": 8420,
  "rendered_line_count": 1200,
  "returned_line_count": 80,
  "artifacts": {
    "tree": "/Users/me/.adh/sessions/s_001/snapshots/snap_000123/tree.txt",
    "elements_jsonl": "/Users/me/.adh/sessions/s_001/snapshots/snap_000123/elements.jsonl",
    "screenshot": "/Users/me/.adh/sessions/s_001/snapshots/snap_000123/screenshot.png"
  }
}
```

### 10.2 Artifact 文件

每次 `observe` 生成：

```text
~/.adh/sessions/<session_id>/snapshots/<snapshot_id>/
  tree.txt
  elements.jsonl
  snapshot.meta.json
  screenshot.png
```

`tree.txt` 使用和 agent view 一致的文本 tree line 格式，但包含完整渲染结果：

```text
App=com.apple.TextEdit (pid 1234)
Window: "Untitled", App: TextEdit.
0 standard window "Untitled" Frame: x=0, y=0, w=900, h=700
    1 toolbar
        2 button "Share" Frame: x=812, y=12, w=32, h=28
        3 button "Search" Frame: x=852, y=12, w=32, h=28
    4 scroll area
        5 text area "Document" Value: "Hello..." Frame: x=24, y=88, w=852, h=560
```

`elements.jsonl` 每行一个元素，便于字段搜索：

```jsonl
{"i":"2","role":"button","name":"Share","text":"Share","frame":[812,12,32,28],"state":[],"path":"0/1/2"}
{"i":"3","role":"button","name":"Search","text":"Search","frame":[852,12,32,28],"state":[],"path":"0/1/3"}
{"i":"5","role":"text area","name":"Document","text":"Hello...","frame":[24,88,852,560],"state":["focused","settable"],"path":"0/4/5"}
```

### 10.3 macOS / Linux 搜索流程

模型发现 `truncated=true` 后，先检查本机搜索工具：

```bash
command -v rg
command -v grep
command -v awk
```

优先使用 ripgrep：

```bash
rg -n "Save|保存" /Users/me/.adh/sessions/s_001/snapshots/snap_000123/tree.txt
```

没有 `rg` 时使用 `grep`：

```bash
grep -nE "Save|保存" /Users/me/.adh/sessions/s_001/snapshots/snap_000123/tree.txt
```

没有 `grep` 时使用 `awk`：

```bash
awk '/Save|保存/ {print NR ":" $0}' /Users/me/.adh/sessions/s_001/snapshots/snap_000123/tree.txt
```

搜索结果示例：

```text
42:        87 button "Save" Frame: x=1320, y=22, w=64, h=28
221:       344 menu item "Save As..." Frame: x=92, y=210, w=180, h=24
```

随后动作调用：

```json
{
  "app": "TextEdit",
  "snapshot_id": "snap_000123",
  "element_index": "87"
}
```

### 10.4 Windows 搜索流程

Windows 上模型先检查：

```powershell
Get-Command rg
Get-Command Select-String
Get-Command findstr
```

优先使用 ripgrep：

```powershell
rg -n "Save|保存" "C:\Users\me\AppData\Local\ADH\sessions\s_001\snapshots\snap_000123\tree.txt"
```

没有 `rg` 时使用 PowerShell `Select-String`：

```powershell
Select-String -Path "C:\Users\me\AppData\Local\ADH\sessions\s_001\snapshots\snap_000123\tree.txt" -Pattern "Save|保存"
```

再退到 `findstr`：

```powershell
findstr /N /R "Save 保存" "C:\Users\me\AppData\Local\ADH\sessions\s_001\snapshots\snap_000123\tree.txt"
```

如果 `rg`、`grep`、`awk`、`Select-String`、`findstr` 都不可用，模型请求用户安装 ripgrep：

```text
macOS: brew install ripgrep
Windows: winget install BurntSushi.ripgrep.MSVC
Linux: use the distro package manager, for example apt install ripgrep
```

### 10.5 搜索策略

优先搜索 `tree.txt`：

```bash
rg -n "Save|保存|Submit|提交" tree.txt
```

需要按字段搜索时使用 `elements.jsonl`：

```bash
rg -n '"role":"button".*"name":"Save"' elements.jsonl
rg -n '"state":.*"focused"' elements.jsonl
```

搜索策略顺序：

```text
1. 用户可见文案：Save、保存、Submit。
2. role + name：button + Save。
3. state：focused、selected、checked。
4. region/path：toolbar、dialog、menu。
5. 多语言同义词：Save|保存|保存为|Save As。
```

### 10.6 截断策略

`observe` 默认预算：

```text
returned_lines <= 80
text_chars <= 12000
full_artifacts = always
```

返回内容优先级：

```text
1. focused element and ancestors
2. active dialog / sheet
3. top-level window/menu/toolbar
4. visible interactive controls
5. editable controls
6. selected / checked / error state elements
7. first lines until budget is reached
```

完整 artifact 不受 `returned_lines` 限制，但仍遵守敏感信息规则。

### 10.7 敏感信息规则

Full tree artifact 可能包含敏感文本，因此：

- session 目录权限设为当前用户可读写。
- secure text field 永远写成 `[secure]`。
- password manager 等敏感 app 默认阻止 observe。
- 长文本默认截断。
- `show_full_text=true` 才写完整长文本。
- artifact retention 由 session policy 控制。

## 11. 与 open-codex-computer-use 的关系

open-codex-computer-use 的有效模式：

```text
get_app_state
  → text accessibility tree
  → element_index
  → runtime ElementRecord
  → action
```

ADH 采用同样的 agent-facing 模式，并增加内部 snapshot store：

```text
observe
  → text tree lines for agent
  → element_index for action tools
  → full snapshot store for selector / logs / RPA
```

差异：

| 维度 | open-codex-computer-use | ADH |
|---|---|---|
| 给 agent 的状态 | 文本 tree + screenshot | 文本 tree + screenshot |
| 元素引用 | element_index | snapshot_id + element_index |
| 完整元素记录 | 运行时 ElementRecord | snapshot store element record |
| selector | 轻量/隐式 | 显式内部 selector |
| RPA 生成 | 非核心目标 | 核心目标 |
| 日志复盘 | 基础 | 完整 action_path + selector |

## 12. 入口 skill 规则

入口 skill 只教：

```text
1. 先 observe。
2. 从文本 tree 选择 element_index。
3. 调用 click/type_text/set_value/scroll/drag。
4. UI 明显变化后重新 observe。
5. 不要猜旧 element_index。
```

入口 skill 不讲：

```text
selector
native payload
action_path
snapshot store
path_hint
```

这些内容放在 reference 文档。

## 13. 最终定稿

ADH 元素索引系统定稿：

```text
observe 给 agent:
  文本 tree line + screenshot

动作工具默认输入:
  element_index

完整定位:
  snapshot_id + element_index

系统内部:
  snapshot store 保存 selector、native handle、available action paths

日志:
  记录 resolved element、selector summary、stale check、relocation、action_path

RPA:
  使用 selector，不使用旧 element_index
```
