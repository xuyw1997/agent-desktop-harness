# browser-harness 调研笔记

日期：2026-07-06

调研对象：`browser-use/browser-harness` 本地 clone。

本文只沉淀 browser-harness 的接口设计和 agent 调用方式。它是 browser/CDP harness，不是通用 desktop harness；对 ADH 的意义主要是：学习“极薄核心 + skill 渐进式披露”的形态、browser/CDP 场景下参数如何传递，并明确 agent 可编辑 helper 不进入 ADH 第一版。

## 1. 一句话结论

browser-harness 不是 MCP tool server，也不是一组固定 JSON tools。它的主入口是：

```bash
browser-harness <<'PY'
print(page_info())
PY
```

agent 把一段 Python 代码通过 stdin 传给 `browser-harness`。CLI 启动或复用 daemon，预导入 `helpers.py` 里的浏览器 helper，然后 `exec(code, globals())`。

这意味着它给 agent 的不是“10 个固定工具”，而是一个受约束的 Python browser automation REPL：

```text
agent
  → writes Python snippet
  → browser-harness CLI
  → ensure_daemon()
  → daemon holds CDP websocket
  → helpers call CDP through IPC
  → Chrome / cloud browser
```

## 2. 架构形态

核心文件：

```text
SKILL.md
  agent 日常使用说明。

browser-harness
  本地 checkout 的 dev launcher。

src/browser_harness/run.py
  CLI 入口，解析 doctor/auth/skill/reload/update，普通调用从 stdin 读 Python code。

src/browser_harness/helpers.py
  agent 可直接调用的 browser helpers。

src/browser_harness/daemon.py
  长驻 CDP websocket holder，连接 Chrome 或 Browser Use cloud browser。

src/browser_harness/_ipc.py
  CLI/helper 与 daemon 之间的 IPC。
  POSIX 使用 AF_UNIX socket，Windows 使用 127.0.0.1 TCP + token。

agent-workspace/agent_helpers.py
  agent 可编辑的任务专属 helper。
```

连接模型：

```text
local default:
  自动发现本机 Chrome / Chromium 的 DevToolsActivePort 或 9222/9223。

explicit local/remote CDP:
  BU_CDP_URL=http://127.0.0.1:9333
  BU_CDP_WS=ws://...

named daemon:
  BU_NAME=r7k2

cloud browser:
  start_remote_daemon("r7k2", ...)
  BU_NAME=r7k2 browser-harness ...
```

## 3. Agent 实际怎么调用

### 3.1 最小状态读取

agent 发给 shell 的内容：

```bash
browser-harness <<'PY'
print(page_info())
PY
```

实际参数：

```text
CLI args: none
stdin: Python code string
env:
  BU_NAME default 为 "default"
  BU_CDP_URL / BU_CDP_WS 可选
```

`page_info()` 内部调用：

```text
pending_dialog check:
  _send({"meta": "pending_dialog"})

JS evaluate:
  cdp("Runtime.evaluate",
      expression="JSON.stringify({...})",
      returnByValue=True,
      awaitPromise=False)
```

返回形态：

```python
{
  "url": "https://example.com/",
  "title": "Example Domain",
  "w": 1280,
  "h": 720,
  "sx": 0,
  "sy": 0,
  "pw": 1280,
  "ph": 720
}
```

如果有原生 JS dialog，返回：

```python
{
  "dialog": {
    "type": "alert",
    "message": "..."
  }
}
```

### 3.2 打开新页面

```bash
browser-harness <<'PY'
new_tab("https://example.com")
wait_for_load()
print(page_info())
PY
```

传参：

```python
new_tab(url="https://example.com")
wait_for_load(timeout=15.0)
```

内部动作：

```text
Target.createTarget(url="about:blank")
Target.attachToTarget(targetId=..., flatten=True)
Page.navigate(url="https://example.com")
Runtime.evaluate(document.readyState)
```

注意：skill 明确说首次导航用 `new_tab(url)`，不是 `goto_url(url)`。

### 3.3 DOM 读取 / 抽取

```bash
browser-harness <<'PY'
new_tab("https://example.com")
wait_for_load()
title = js("document.title")
links = js("""
return Array.from(document.querySelectorAll('a')).map(a => ({
  text: a.innerText,
  href: a.href
}))
""")
print({"title": title, "links": links})
PY
```

传参：

```python
js(expression: str, target_id: str | None = None)
```

内部 CDP：

```python
cdp(
  "Runtime.evaluate",
  session_id=None or iframe_session,
  expression=expression,
  returnByValue=True,
  awaitPromise=True
)
```

设计细节：

- `js("document.title")` 原样执行。
- 如果表达式出现顶层 `return` 导致 `Illegal return statement`，自动包成 `(function(){ ... })()` 重试。
- 可以通过 `target_id` 在 iframe target 里执行 JS。

### 3.4 坐标点击

```bash
browser-harness <<'PY'
capture_screenshot("/tmp/shot.png", max_dim=1800)
click_at_xy(320, 210)
wait_for_load()
print(page_info())
PY
```

传参：

```python
capture_screenshot(path="/tmp/shot.png", full=False, max_dim=1800)
click_at_xy(x=320, y=210, button="left", clicks=1)
```

内部 CDP：

```python
cdp("Page.captureScreenshot",
    format="png",
    captureBeyondViewport=False)

cdp("Input.dispatchMouseEvent",
    type="mousePressed",
    x=320,
    y=210,
    button="left",
    clickCount=1)

cdp("Input.dispatchMouseEvent",
    type="mouseReleased",
    x=320,
    y=210,
    button="left",
    clickCount=1)
```

关键约束：

- `click_at_xy` 的坐标是 CSS pixel，不是截图 PNG 的 device pixel。
- 2x display 上截图尺寸可能是 CSS viewport 的 2 倍。
- 如果从截图读坐标，需要除以 `window.devicePixelRatio`。

### 3.5 输入文本

简单文本输入：

```bash
browser-harness <<'PY'
click_at_xy(400, 300)
type_text("hello world")
PY
```

传参：

```python
type_text(text: str)
```

内部 CDP：

```python
cdp("Input.insertText", text="hello world")
```

框架型输入框推荐：

```bash
browser-harness <<'PY'
new_tab("https://example.com/form")
wait_for_element("input[name=email]", visible=True)
fill_input("input[name=email]", "a@example.com")
PY
```

传参：

```python
fill_input(
  selector: str,
  text: str,
  clear_first: bool = True,
  timeout: float = 0.0
)
```

内部动作：

```text
querySelector(selector)
focus()
Cmd/Ctrl+A
Backspace
逐字符 press_key(ch)
dispatch input/change events
```

它这么做是为了兼容 React/Vue/Ember 这类受控输入框。`Input.insertText` 可能改变 DOM value，但框架状态没有更新，按钮仍然 disabled。

### 3.6 按键和组合键

```bash
browser-harness <<'PY'
press_key("Enter")
press_key("f", modifiers=4)
PY
```

传参：

```python
press_key(key: str, modifiers: int = 0)
```

`modifiers` bitfield：

```text
1 = Alt
2 = Ctrl
4 = Meta / Cmd
8 = Shift
```

内部 CDP：

```python
cdp("Input.dispatchKeyEvent",
    type="keyDown",
    key="f",
    code="KeyF",
    modifiers=4,
    windowsVirtualKeyCode=70,
    nativeVirtualKeyCode=70)

cdp("Input.dispatchKeyEvent",
    type="keyUp",
    key="f",
    code="KeyF",
    modifiers=4,
    windowsVirtualKeyCode=70,
    nativeVirtualKeyCode=70)
```

注意：browser-harness 没有 `mod+f` 字符串抽象，agent 需要传 bitfield。ADH 可以借鉴其底层 bitfield，但上层应提供更友好的 `mod+f`。

### 3.7 滚动

```bash
browser-harness <<'PY'
scroll(500, 500, dy=-600)
PY
```

传参：

```python
scroll(x: int, y: int, dy: int = -300, dx: int = 0)
```

内部 CDP：

```python
cdp("Input.dispatchMouseEvent",
    type="mouseWheel",
    x=500,
    y=500,
    deltaX=0,
    deltaY=-600)
```

### 3.8 等待

页面加载：

```python
wait_for_load(timeout=15.0)
```

元素出现：

```python
wait_for_element("button[type=submit]", timeout=10.0, visible=True)
```

网络空闲：

```python
wait_for_network_idle(timeout=10.0, idle_ms=500)
```

固定等待：

```python
wait(seconds=1.0)
```

参数意义：

- `timeout`: 最长等待秒数。
- `visible`: 是否要求元素可见。
- `idle_ms`: 连续多少毫秒没有 inflight request / Network events 才算 idle。

### 3.9 Tab 管理

```bash
browser-harness <<'PY'
print(list_tabs(include_chrome=False))
tab = current_tab()
print(tab)
new_tab("https://example.com")
close_tab()
PY
```

函数和参数：

```python
list_tabs(include_chrome=True)
current_tab()
switch_tab(target)
new_tab(url="about:blank")
close_tab(target=None)
ensure_real_tab()
```

`target` 可以是 raw `targetId`，也可以是 `list_tabs()` / `current_tab()` 返回的 dict。

典型 tab dict：

```python
{
  "targetId": "...",
  "target_id": "...",
  "title": "Example",
  "url": "https://example.com/"
}
```

注意：CDP target order 不等于 Chrome 可见 tab-strip 顺序。

### 3.10 iframe

```bash
browser-harness <<'PY'
tid = iframe_target("stripe.com")
print(js("document.body.innerText", target_id=tid))
PY
```

传参：

```python
iframe_target(url_substr: str)
js(expression: str, target_id: str | None = None)
```

内部：

- `iframe_target` 遍历 `Target.getTargets` 中 type 为 `iframe` 的 target。
- `js(..., target_id=tid)` 对该 iframe target attach 后执行 Runtime.evaluate。

### 3.11 文件上传

```bash
browser-harness <<'PY'
upload_file("input[type=file]", "/tmp/report.pdf")
PY
```

传参：

```python
upload_file(selector: str, path: str | list[str])
```

内部 CDP：

```python
DOM.getDocument(depth=-1)
DOM.querySelector(nodeId=root, selector="input[type=file]")
DOM.setFileInputFiles(nodeId=nid, files=["/tmp/report.pdf"])
```

要求：

- path 应是绝对路径。
- 多文件上传传 list。

### 3.12 Raw CDP

```bash
browser-harness <<'PY'
print(cdp("DOM.getDocument", depth=1))
print(cdp("Runtime.evaluate", expression="document.title", returnByValue=True))
PY
```

传参：

```python
cdp(method: str, session_id: str | None = None, **params)
```

发给 daemon 的 IPC request：

```json
{
  "method": "Runtime.evaluate",
  "params": {
    "expression": "document.title",
    "returnByValue": true
  },
  "session_id": null
}
```

daemon 再调用 CDP websocket：

```text
CDPClient.send_raw(method, params, session_id=sid)
```

### 3.13 HTTP 直取

```bash
browser-harness <<'PY'
html = http_get("https://example.com", timeout=20.0)
print(html[:200])
PY
```

传参：

```python
http_get(url: str, headers: dict | None = None, timeout: float = 20.0)
```

如果环境里有 `BROWSER_USE_API_KEY` 且安装了 `fetch_use`，它会走 fetch-use proxy；否则用本地 `urllib`。

### 3.14 云浏览器

启动 cloud browser：

```bash
browser-harness <<'PY'
start_remote_daemon(
  "r7k2",
  proxyCountryCode="us",
  timeout=60,
  browserScreenWidth=1280,
  browserScreenHeight=720,
  enableRecording=True
)
PY
```

随后使用这个 named daemon：

```bash
BU_NAME=r7k2 browser-harness <<'PY'
new_tab("https://example.com")
print(page_info())
PY
```

停止：

```bash
browser-harness <<'PY'
stop_remote_daemon("r7k2")
PY
```

`start_remote_daemon` 参数：

```python
start_remote_daemon(
  name: str = "remote",
  profileName: str | None = None,
  **create_kwargs
)
```

`create_kwargs` 透传到 Browser Use Cloud `POST /browsers`，典型字段：

```text
profileId
profileName
proxyCountryCode
timeout
customProxy
browserScreenWidth
browserScreenHeight
allowResizing
enableRecording
```

返回完整 browser dict，包含 `id`、`cdpUrl`、`liveUrl` 等。实现会把 `cdpUrl` 解析成 `BU_CDP_WS`，然后启动对应 daemon。

## 4. Agent workspace 与自我扩展

browser-harness 的核心设计不是把所有能力做进 core，而是让 agent 在任务过程中补 helper：

```text
${XDG_CONFIG_HOME:-~/.config}/browser-harness/agent-workspace/agent_helpers.py
```

`helpers.py` 启动时会加载这个文件，把其中不以下划线开头的函数注入全局 namespace。

典型流程：

```text
agent 发现某站点需要特殊处理
  → 在 agent_helpers.py 写 helper
  → 再次 browser-harness <<'PY' 调用 helper
  → 任务完成后可沉淀 domain skill
```

domain skills 默认关闭。设置：

```bash
BH_DOMAIN_SKILLS=1
```

`goto_url(url)` 会在返回里附带当前 host 最多 10 个 skill 文件名：

```python
{
  "frameId": "...",
  "domain_skills": ["checkout.md", "login.md"]
}
```

## 5. IPC 参数形态

普通 CDP 调用：

```json
{
  "method": "Page.navigate",
  "params": {"url": "https://example.com"},
  "session_id": null
}
```

meta 调用：

```json
{"meta": "ping"}
{"meta": "current_tab"}
{"meta": "set_session", "session_id": "...", "target_id": "..."}
{"meta": "pending_dialog"}
{"meta": "drain_events"}
{"meta": "shutdown"}
```

Windows 上 IPC 是 loopback TCP，本地任何进程理论上都能连，所以 `_ipc.py` 会给每个请求加 token：

```json
{
  "method": "Runtime.evaluate",
  "params": {"expression": "document.title"},
  "token": "<random-hex>"
}
```

POSIX 上使用 0600 Unix socket 作为边界。

## 6. 对 ADH 的借鉴

### 值得借鉴

1. **thin core + 可沉淀经验**
   - core 保持短小。
   - 复杂经验不要塞进核心工具面。
   - browser-harness 用 agent workspace/domain skill 沉淀经验；ADH 第一版改由 Robot task 和 Robot library 沉淀经验。

2. **stdin code as progressive disclosure**
   - agent 不需要记住大量 CLI 子命令。
   - ADH 可以借鉴“入口短、reference 深”的信息结构，但不采用 stdin 任意代码作为 desktop core 接口。

3. **daemon named instance**
   - `BU_NAME` 很适合支持多个隔离 browser session。
   - ADH 可以借鉴成 `ADH_DEV_NAME` / session profile，但不要给普通用户暴露太多。

4. **raw escape hatch**
   - `cdp(method, **params)` 是 expert escape hatch。
   - ADH 也需要 `path_hint` / debug inspect，但不进入入口 skill。

5. **skill 指令短**
   - 日常 skill 只讲工作流。
   - iframe、上传、下载、截图等复杂机制拆到 interaction skills。

### 不适合直接照搬

1. **stdin Python 不适合 ADH 的 MCP 顶层**
   - browser-harness 面向 coding agent，很自然。
   - ADH 的 MCP public tools 仍应保持结构化、少量、稳定。

2. **坐标点击优先不适合 desktop core**
   - browser 场景 CDP compositor 坐标能穿 iframe/shadow/cross-origin。
   - desktop 场景应优先 element/action path。

3. **没有 element_index/snapshot 协议**
   - browser-harness 靠 screenshot、DOM selector、JS、CDP target。
   - ADH 需要 `snapshot_id + element_index`，否则 native app 多窗口和 tree/action 联动会弱。

4. **agent editable helper 不作为 ADH 第一版能力**
   - 如果 helper 只组合 `observe/click/type/verify`，它和 RPA/Robot task 功能重复。
   - 如果 helper 允许任意代码，安全和产品复杂度会显著增加。
   - ADH 第一版把复用闭环收口到 session log → Robot task。

5. **Chrome remote debugging 授权成本**
   - local Chrome 需要 `chrome://inspect/#remote-debugging` 和 Allow popup。
   - ADH 第一阶段已经决定 CDP 为 P2，不进入 desktop core。

## 7. 对 ADH 的设计建议

保持当前 ADH 分层：

```text
MCP public tools:
  结构化工具，面向普通 agent。

CLI / skill:
  渐进式披露。

Robot/RPA:
  负责复用、参数化、验证和长期回放。

P2 browser plugin:
  如果未来做 CDP，可借鉴 browser-harness 的 daemon/BU_NAME/interaction-skill 模型。
```

未来如果做 ADH browser plugin，可以考虑：

```bash
adh browser <<'PY'
print(page_info())
PY
```

但不要让它影响 ADH desktop core 的工具面。
