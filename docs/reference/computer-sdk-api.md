# ADH Computer SDK API Reference

状态：随 ADH release 整体发布的设计规范

日期：2026-07-13

本文档是 ADH 面向 agent、CLI adapter、MCP adapter 和 Robot Framework adapter 的公共 API 规范。实现、类型 stub、MCP schema 和测试必须以本文档为准；平台设计文档解释实现路径，不得改变这里的公共语义。

## 1. 范围与版本身份

公共面由三部分组成：

1. Python `adh.sdk.Computer` 同步语义 API；
2. Python code-first execution contract：`CellRequest` / `CellResult`；
3. MCP tools：`start_session` / `run_python` / `reset_python` / `close_session`。

Windows 的 `windows.*` capability、macOS 的 AX/CGEvent capability、daemon command 和 native driver command 是内部或 expert API，不属于 `Computer` 公共面。它们可以随平台实现演进，但必须保持本文档中的 DTO、错误码和动作语义。

Computer API、Python execution、daemon protocol、DoctorReport、event log 和 Robot adapter 不维护独立 contract version。所有调用和返回都携带当前 `adh_version` 与 `runtime_id`；CLI、daemon、driver、worker、SDK、MCP adapter 和 Robot runner 必须两者完全一致，否则在任何桌面动作前拒绝执行。任何 API 或 schema 变化都随新的 ADH release 整体发布。

## 2. 快速开始

在 `adh python` 和 MCP `run_python` 的 worker 中，`computer`、`session` 和 `emit` 已预置：

```python
window = computer.get_window(app="Notepad")
state = computer.observe(window)

editor = state.find(role="text", name="Text editor", exact=False)
computer.click(window, element=editor)
computer.type_text(window, "hello")

for _ in range(5):
    computer.scroll(window, dy=720)

emit(computer.observe(window))
```

通过普通 Python SDK 使用时：

```python
from adh.sdk import Computer

computer = Computer.connect()
window = computer.get_window(app="Notepad")
state = computer.observe(window)
```

`Computer` 是同步 API。一次 Python cell 可以组合多个调用；每个 `computer.*` 动作仍是独立的 policy、dispatch、verification 和 event-log 单元，不构成事务。

worker 预置 globals 的规范类型是：

```python
computer: Computer
session: SessionInfo
emit: Callable[[object], None]
```

`emit` 接受 JSON-compatible value、本文档 DTO 或 `ArtifactRef`。其他对象必须能通过 ADH serializer 转换，否则当前 cell 以 `serialization_failed` 结束。

## 3. 类型约定

以下 Python 定义是规范性伪代码。实际实现应提供等价的 dataclass、Protocol 和类型 stub。

### 3.1 基础别名

```python
from collections.abc import Callable, Mapping, Sequence
from typing import Literal, TypeAlias

JSONScalar: TypeAlias = str | int | float | bool | None
JSONValue: TypeAlias = JSONScalar | list["JSONValue"] | dict[str, "JSONValue"]

Platform: TypeAlias = Literal["windows", "macos"]
DeliveryMode: TypeAlias = Literal["auto", "background", "foreground"]
VerifyMode: TypeAlias = Literal["auto", "tree", "screenshot", "none"]
ResultMode: TypeAlias = Literal["last_expression", "none"]
CellStatus: TypeAlias = Literal["ok", "error", "timeout"]
WindowId: TypeAlias = str | int
PointLike: TypeAlias = "Point" | tuple[float, float]
ConditionSpec: TypeAlias = Mapping[str, JSONValue]
Condition: TypeAlias = ConditionSpec | Callable[["Observation"], bool]
```

`WindowId` 是 opaque value。调用方可以保存和回传，但不能解析、计算或假设跨进程重启稳定。

### 3.2 几何与坐标

```python
@dataclass(frozen=True)
class Point:
    x: float
    y: float

@dataclass(frozen=True)
class Rect:
    x: float
    y: float
    width: float
    height: float

@dataclass(frozen=True)
class ScreenInfo:
    coordinate_space: Literal["window_screenshot"]
    width: int
    height: int
    scale: float
    window_origin: Point | None
```

所有 public `at`、`start`、`end` 和元素 `bounds` 坐标均使用当前窗口截图的实际图像像素：左上角是 `(0, 0)`，向右/向下为正，`ScreenInfo.width/height` 与截图文件的 pixel dimensions 完全一致。public API 不暴露 DPI 虚拟化后的 client logical coordinates；native screen、client、physical pixel 和 DPI 映射只进入平台 metadata 与事件日志。

`ScreenInfo.scale` 只是 capture metadata，表示截图像素与平台 logical coordinate 的比例；调用方不得用它预先缩放 public point/element bounds。

### 3.3 应用与窗口

```python
@dataclass(frozen=True)
class AppRef:
    id: str
    name: str
    platform: Platform
    is_running: bool
    pid: int | None
    windows: tuple["WindowRef", ...]

@dataclass(frozen=True)
class WindowRef:
    app: str
    id: WindowId
    title: str | None
    pid: int | None

@dataclass(frozen=True)
class LaunchResult:
    app: AppRef
    started: bool
    windows: tuple[WindowRef, ...]

@dataclass(frozen=True)
class SessionInfo:
    id: str
    platform: Platform
    started_at: str
```

`SessionInfo.started_at` 使用 UTC RFC 3339 时间字符串。

`AppRef.id` 是 `list_apps()` 返回的 canonical identifier。Windows 可以映射到 executable/AUMID identity；macOS 可以映射到 bundle identity。`WindowRef` 不包含 HWND、AXUIElement handle 或 screen-space window bounds；窗口在桌面上的 logical/physical bounds 只能作为平台 metadata/diagnostics。需要可操作坐标时先 `observe`，使用其 screenshot pixel space。

### 3.4 元素与 observation

```python
@dataclass(frozen=True)
class ElementRef:
    snapshot_id: str
    element_index: int

@dataclass(frozen=True)
class SecondaryAction:
    id: str
    label: str

@dataclass(frozen=True)
class ElementSummary:
    element_index: int
    role: str
    name: str | None
    value: JSONValue
    bounds: Rect | None
    states: tuple[str, ...]
    actions: tuple[SecondaryAction, ...]

@dataclass(frozen=True)
class ArtifactRef:
    id: str
    kind: Literal["image", "tree", "jsonl", "text", "file"]
    media_type: str | None
    path: str | None
    size_bytes: int | None = None
    sha256: str | None = None
    redacted: bool = False
    truncated: bool = False

@dataclass(frozen=True)
class Observation:
    session_id: str
    snapshot_id: str
    platform: Platform
    window: WindowRef
    screen: ScreenInfo | None
    tree: str | None
    elements: tuple[ElementSummary, ...]
    element_count: int
    raw_node_count: int
    text_truncated: bool
    artifacts: tuple[ArtifactRef, ...]

    def element(self, index: int) -> ElementRef: ...
    def find(
        self,
        *,
        role: str | None = None,
        name: str | None = None,
        value: str | None = None,
        contains: str | None = None,
        enabled: bool | None = None,
        visible: bool | None = True,
        exact: bool = True,
    ) -> ElementRef: ...
```

`Observation.elements` 只包含 compact summaries。完整 tree、element store、selector 和 native handle 保存在 session snapshot store 中，不默认进入模型上下文。

`Observation.element(index)` 只要求 `index` 是非负整数。它创建绑定当前 `snapshot_id` 的延迟验证 `ElementRef`，不要求 index 出现在 compact `Observation.elements` 中，也不在 worker 中保存 native handle。元素存在性、窗口作用域、stale 状态和 relocation 统一在 daemon 执行动作时根据完整 snapshot store 验证；失败时动作抛出 `unknown_element_index`、`stale_element` 等标准异常。

active snapshot 默认 TTL 30 分钟、每个 desktop session 最多 128 个并按 LRU 淘汰；daemon 已接受的 action 在完成前临时 pin 对应 snapshot。TTL/LRU eviction 后 ElementRef 抛 `missing_snapshot`。artifact retention 与 active store 独立，默认 30 天。

`Observation.find(...)` 只搜索当前 observation；完整匹配大小写不敏感，`contains` 对 name、value 和 tree line 做包含匹配。无结果返回 `selector_not_found`；多个同分最高候选返回 `ambiguous_selector`，不得默认取第一个。

### 3.5 结果与错误

```python
@dataclass(frozen=True)
class ErrorInfo:
    code: str
    message: str
    recovery: str | None
    retryable: bool
    details: Mapping[str, JSONValue]

class ADHError(RuntimeError):
    info: ErrorInfo

@dataclass(frozen=True)
class ActionResult:
    ok: bool

class ADHActionError(ADHError):
    result: ActionResult

@dataclass(frozen=True)
class VerificationResult:
    ok: bool
    matched: bool
    attempts: int
    last_snapshot_id: str | None
    duration_ms: int
    error: ErrorInfo | None
```

动作成功时只返回 `ActionResult(ok=True)`。任何桌面动作失败都抛出 `ADHActionError`；异常的 `result` 固定为 `ActionResult(ok=False)`，具体错误码、消息、恢复建议和 details 位于继承的 `info: ErrorInfo`。未捕获异常会立即终止当前 Python cell；agent 可以显式使用 `try/except ADHActionError` 检查错误并决定是否继续。

参数形状错误使用 Python `TypeError`/`ValueError`。发现、连接、序列化或 observation 失败抛出普通 `ADHError`。dispatch path、fallback、foreground、cursor、verification 和 artifact 等详细信息只写 event log，v1 public `ActionResult` 不承诺这些字段。

## 4. `Computer` 完整接口

```python
class Computer(Protocol):
    @classmethod
    def connect(
        cls,
        *,
        session_id: str | None = None,
    ) -> "Computer": ...

    def list_apps(self) -> list[AppRef]: ...

    def list_windows(self, app: AppRef | str | None = None) -> list[WindowRef]: ...

    def get_window(
        self,
        window: WindowRef | WindowId | None = None,
        *,
        app: AppRef | str | None = None,
        title_contains: str | None = None,
        pid: int | None = None,
    ) -> WindowRef: ...

    def launch_app(
        self,
        app: AppRef | str | None = None,
        *,
        bundle_id: str | None = None,
        aumid: str | None = None,
        args: Sequence[str] | None = None,
        wait_for_window: float = 10.0,
    ) -> LaunchResult: ...

    def focus_window(self, window: WindowRef) -> ActionResult: ...

    def observe(
        self,
        window: WindowRef,
        *,
        include_screenshot: bool = True,
        include_tree: bool = True,
        include_actions: bool = False,
    ) -> Observation: ...

    def click(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def double_click(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def perform_secondary(
        self,
        window: WindowRef,
        *,
        element: ElementRef,
        action: str,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def type_text(
        self,
        window: WindowRef,
        text: str,
        *,
        element: ElementRef | None = None,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def set_value(
        self,
        window: WindowRef,
        value: str,
        *,
        element: ElementRef,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def press_key(
        self,
        window: WindowRef,
        key: str | None = None,
        *,
        keys: Sequence[str] | None = None,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def scroll(
        self,
        window: WindowRef,
        *,
        dy: float = 0,
        dx: float = 0,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        delivery: DeliveryMode = "auto",
    ) -> ActionResult: ...

    def drag(
        self,
        window: WindowRef,
        *,
        start: PointLike,
        end: PointLike,
        delivery: DeliveryMode = "auto",
        verify: VerifyMode = "auto",
    ) -> ActionResult: ...

    def verify(self, window: WindowRef, condition: Condition) -> VerificationResult: ...
```

## 5. 应用、窗口与观察 API

### 5.0 `Computer.connect(session_id=None)`

连接本机 ADH daemon 并返回同步 `Computer` client。endpoint 和 runtime identity 从正式安装或 dev profile 解析，不接受任意远程地址。

- `session_id=None`：创建或复用当前 adapter session。
- 指定 `session_id`：连接已有 session；不存在时抛 `session_not_found`。
- 主要错误：`daemon_unavailable`、`version_mismatch`、`runtime_identity_mismatch`、`session_not_found`。

### 5.1 `list_apps()`

返回可发现应用及其当前 targetable windows。列表可以包含未运行但可启动的应用。

- 参数：无。
- 返回：`list[AppRef]`，running first、最近使用优先、最后按 name/id 排序。
- 副作用：无，不激活窗口。
- 主要错误：`daemon_unavailable`、`driver_unavailable`。

### 5.2 `list_windows(app=None)`

返回当前打开且可被 ADH 定位的窗口。

- `app`：`AppRef`、canonical app id 或名称；省略时返回所有窗口。
- 返回：`list[WindowRef]`。
- 副作用：无，不激活或恢复窗口。
- 无匹配应用时返回空列表。

### 5.3 `get_window(...)`

把 opaque window id、旧 `WindowRef` 或查询条件解析成唯一的当前 `WindowRef`。

解析优先级：`window` 优先，否则使用 `app`、`pid`、`title_contains` 的交集。至少提供一个条件。匹配为零时抛 `window_not_found`；匹配多个时抛 `window_ambiguous` 并在 `details.candidates` 返回摘要。不得默认取第一个。

该方法不激活窗口。stale handle 恢复也必须通过此方法，不得手工构造 `WindowRef`。

### 5.4 `launch_app(...)`

启动应用，并在 `wait_for_window` 秒内轮询第一个 targetable window。

- `app`：推荐使用 `AppRef` 或 canonical id；也可使用明确的 executable path/name。
- `bundle_id`：仅 macOS。
- `aumid`：仅 Windows packaged/UWP app。
- `args`：原样参数序列，不通过 shell 解释。
- `wait_for_window=0`：只启动，不等待窗口。
- 返回：`LaunchResult`；应用已经运行时 `started=False`。
- 主要错误：`invalid_argument`、`app_not_found`、`launch_failed`、`platform_not_supported`。

`app`、`bundle_id`、`aumid` 必须且只能提供一种身份。

### 5.5 `focus_window(window)`

请求恢复并激活指定窗口。它是显式 escape hatch；其他输入方法仅在 dispatch policy 选择 foreground path 时处理激活。

- 成功返回：`ActionResult(ok=True)`。
- 主要失败：`window_not_found`、`foreground_swap_failed`、`policy_denied`。
- 成功也必须记录 foreground before/after。

### 5.6 `observe(...)`

获取一次 point-in-time observation，不激活窗口。

- `include_screenshot=True`：采集截图、生成 image artifact 并填充 `screen`；为 `False` 时不采集截图、不生成 image artifact，`screen=None`。
- `include_tree=True`：遍历 accessibility tree，返回 compact tree/elements，并保存完整可搜索 tree artifact；为 `False` 时不遍历 tree、不生成 tree/elements artifact，`tree=None`、`elements=()`、两个 node count 均为 `0`。
- `include_actions=True`：在 element summaries 中采集并披露 secondary actions；它要求 `include_tree=True`，否则抛 `ValueError`。
- 返回：新的 `Observation` 和 `snapshot_id`。
- 主要错误：`window_not_found`、`permission_denied`、`capture_unavailable`、`observation_failed`。

每次调用仍生成新的 metadata `snapshot_id`，但 snapshot store 只保存本次 flags 明确要求采集的数据。tree 被截断时，`text_truncated=True`，`raw_node_count` 保留原始数量，`artifacts` 必须包含完整 tree 或 elements JSONL。截断不得改变 element index，也不阻止通过 `state.element(index)` 创建延迟引用。

## 6. 动作 API

### 6.1 公共规则

元素目标必须使用 `ElementRef`：

```python
state = computer.observe(window)
computer.click(window, element=state.element(12))
```

Python facade 不接受裸 `element_index`。`ElementRef.snapshot_id` 必须存在，并与目标 app/window 相符。

`delivery`：

| 值 | 语义 |
|---|---|
| `auto` | 优先 semantic/background；不可用、疑似 no-op 或验证失败时按 policy 尝试 foreground |
| `background` | 禁止改变前台状态；需要 foreground 时抛出 `background_unavailable` |
| `foreground` | 直接请求 foreground rung；激活失败时不得注入输入 |

`verify`：

| 值 | 语义 |
|---|---|
| `auto` | backend 选择最便宜的可靠验证 |
| `tree` | 用新 UI tree/state 验证 |
| `screenshot` | 用新截图/视觉差异验证 |
| `none` | 不做效果验证；不影响 policy 和日志 |

以下所有动作成功时返回 `ActionResult(ok=True)`；任何失败都抛 `ADHActionError`。因此未捕获失败会自动终止后续 Python 语句，显式 `try/except` 才表示 agent 有意继续。

### 6.2 `click(...)`

- `element` 与 `at` 必须且只能提供一个。
- 元素优先使用 Invoke/Press/Toggle/SelectionItem 等 semantic action。
- 坐标先做 hit-test，再选择 background 或 foreground path。
- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`missing_snapshot`、`unknown_element_index`、`stale_element`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.3 `double_click(...)`

参数互斥规则与 `click` 相同。semantic backend 没有明确 double-click contract 时，不得把两个 Invoke 当成双击；应选择支持 click count 的 pointer path，或抛出 `unsupported_action`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：与 `click` 相同，另包括 `unsupported_action`。

### 6.4 `perform_secondary(...)`

执行 `observe(include_actions=True)` 披露的 secondary action。`action` 匹配 `SecondaryAction.id` 或大小写不敏感 label。未披露或已失效的 action 抛出 `unsupported_action` 或 `stale_element`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`missing_snapshot`、`stale_element`、`unsupported_action`、`verification_failed`。

### 6.5 `type_text(...)`

- 提供 `element` 时先解析元素，再选择 ValuePattern/AX set-value、定向键盘或 foreground keyboard。
- 省略 `element` 时使用当前 focused element；没有可编辑焦点时抛出 `element_not_found`。
- `text` 是字面文本；Enter、Tab、Escape 和快捷键使用 `press_key`。
- 成功返回 `ActionResult(ok=True)`。

### 6.6 `set_value(...)`

直接替换结构化可编辑元素的值。`element` 必填，只使用 ValuePattern、AX settable value 等结构化路径，不得静默退化为逐字符输入；不支持时抛出 `unsupported_action`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`stale_element`、`element_not_found`、`unsupported_action`、`verification_failed`。

### 6.7 `press_key(...)`

- `key` 与 `keys` 必须且只能提供一个。
- `key="Control_L+s"` 表示一个 chord。
- `keys=["Alt", "h", "f", "s", "12", "Return"]` 表示依次发送的键/文本 token。
- key name 使用稳定 keysym vocabulary；平台 alias 在进入 daemon 前归一化。
- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.8 `scroll(...)`

目标优先级是 `element`、`at`、窗口 client area 中心。`element` 与 `at` 不能同时提供。`dy > 0` 向下，`dx > 0` 向右；两者不能同时为零。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`stale_element`、`background_unavailable`、`foreground_swap_failed`。

### 6.9 `drag(...)`

从 `start` 拖到 `end`，两点均为窗口截图的实际图像像素。drag 是一个连续动作，不拆成 public mouse-down/move/up API。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.10 `verify(...)`

只观察一次。条件不匹配是正常结果：`VerificationResult(ok=True, matched=False)`。observation 失败才产生错误。

### 6.11 Python 等待循环

等待、重试、deadline 和退避直接使用 Python 标准库表达，不进入 `Computer` 公共方法面：

```python
import time

deadline = time.monotonic() + 10.0
while True:
    state = computer.observe(
        window,
        include_screenshot=False,
        include_tree=True,
    )
    if state.find(role="button", name="Submit"):
        break
    if time.monotonic() >= deadline:
        raise TimeoutError("Submit button did not appear")
    time.sleep(0.25)
```

循环中的 `observe` flags 直接控制实际采集，因此轻量等待应关闭不需要的 screenshot。

### 6.12 Condition mapping

v1 支持以下单键 condition：

```python
{"text_visible": "Submitted"}
{"tree_contains": "Save"}
{"window_title_contains": "Invoice"}
{"element_exists": {"role": "button", "name": "Submit"}}
{"element_enabled": {"role": "button", "name": "Submit"}}
{"element_focused": {"role": "text", "name": "Editor"}}
```

一个 mapping 必须只有一个顶层 condition key。组合逻辑使用 Python callable；未来加入 declarative 组合需要升级 contract。

## 7. 序列化 contract

所有 DTO 使用 snake_case JSON 字段。tuple/Sequence 序列化为 array，dataclass 为 object，`None` 为 `null`。

DTO 不得包含 live native handle、Python object repr、未声明二进制数据或完整 screenshot base64；MCP image content 除外。

`Observation` JSON 示例：

```json
{
  "session_id": "s_001",
  "snapshot_id": "snap_000123",
  "platform": "windows",
  "window": {
    "app": "notepad.exe",
    "id": 5678,
    "title": "Untitled - Notepad",
    "pid": 1234,
    "bounds": {"x": 0, "y": 0, "width": 900, "height": 700}
  },
  "screen": {
    "coordinate_space": "window_screenshot",
    "width": 900,
    "height": 700,
    "scale": 1.5,
    "window_origin": {"x": 100, "y": 80}
  },
  "tree": "Window: ...\n[1] button Save",
  "elements": [
    {
      "element_index": 1,
      "role": "button",
      "name": "Save",
      "value": null,
      "bounds": {"x": 20, "y": 40, "width": 80, "height": 30},
      "states": ["enabled", "visible"],
      "actions": []
    }
  ],
  "element_count": 1,
  "raw_node_count": 842,
  "text_truncated": true,
  "artifacts": [
    {
      "id": "img_000123",
      "kind": "image",
      "media_type": "image/png",
      "path": "artifacts/snap_000123.png",
      "truncated": false
    }
  ]
}
```

## 8. 错误模型

标准结构：

```json
{
  "code": "stale_element",
  "message": "Element 5 no longer matches snapshot snap_000123",
  "recovery": "observe",
  "retryable": true,
  "details": {"snapshot_id": "snap_000123", "element_index": 5}
}
```

调用方必须根据 `code` 分支，不得解析 `message`。

| code | 含义 | 推荐恢复 |
|---|---|---|
| `invalid_argument` | 参数组合或值非法 | 修正调用 |
| `app_not_found` | 找不到应用 | `list_apps` |
| `app_ambiguous` | 应用查询匹配多个候选 | 使用 canonical id |
| `window_not_found` | 找不到窗口 | `list_windows` / `get_window` |
| `window_ambiguous` | 窗口匹配多个候选 | 增加查询条件 |
| `launch_failed` | 应用启动失败 | 检查 identity/path/权限 |
| `session_not_found` | 指定 ADH session 不存在 | 创建新 session |
| `context_not_found` | 指定 Python execution context 不存在或已关闭 | `start_session` |
| `context_busy` | context 有 running/queued cell，不能 reset/close | 等待 idle 或新建 session |
| `version_mismatch` | 组件 `adh_version` 不完全一致 | upgrade/reinstall 全部组件 |
| `runtime_identity_mismatch` | 组件 `runtime_id` 不完全一致 | repair/reinstall 完整 runtime |
| `missing_snapshot` | ElementRef 的 snapshot 不存在 | `observe` |
| `unknown_element_index` | snapshot 中无该 index | `observe` |
| `stale_element` | 元素变化且不能安全 relocation | `observe` |
| `element_not_found` | 目标或焦点元素不存在 | `observe` / 聚焦 |
| `selector_not_found` | find/relocation 无候选 | 修改条件 |
| `ambiguous_selector` | 多个近似候选 | 增强条件 |
| `unsupported_action` | 目标/平台不支持动作 | 换方法或 delivery |
| `action_failed` | dispatch 已尝试但未能完成动作，且没有更具体错误码 | `observe` 后决定是否重试 |
| `background_unavailable` | background-only 无路径 | 改为 `auto`/`foreground` |
| `foreground_swap_failed` | 未确认切到目标窗口 | 重新取得窗口/检查权限 |
| `verification_failed` | 动作效果未确认 | `observe` 后决策 |
| `permission_denied` | OS/TCC/UIAccess 权限不足 | doctor/permissions flow |
| `policy_denied` | policy 拒绝桌面动作 | 改变任务或配置 |
| `desktop_locked` | 桌面不可交互 | 请用户解锁 |
| `capture_unavailable` | 窗口不能截图 | 检查权限/恢复窗口 |
| `observation_failed` | observation 失败 | 重新取得窗口并重试一次 |
| `timeout` | cell 或动作超时 | 检查 partial effects |
| `action_budget_exceeded` | cell 达到 max_actions | 拆分 cell |
| `daemon_unavailable` | adhd 不可连接 | doctor/restart |
| `driver_unavailable` | platform driver 不可连接 | doctor/repair |
| `worker_crashed` | Python worker 异常退出 | reset context |
| `serialization_failed` | 结果不能安全序列化 | emit 可序列化 DTO |
| `platform_not_supported` | 当前平台不支持参数/能力 | 使用平台支持项 |

普通 trusted Python 的 `open()`、`subprocess`、`socket`、import 等失败使用 Python/OS 原生异常。只有 `computer.*` 进入 ADH 错误模型。

## 9. Python Execution Service

Python execution context 与桌面 ADH session 是两个不同的身份域：

- `context_id` 标识一个类似 Jupyter kernel session 的 Python context、worker、globals 和串行 cell queue；
- `desktop_session_id` 标识 daemon 中保存 observation、artifact 和 action event 的桌面 session；
- 一个 context 创建时绑定一个 desktop session，生命周期内不得切换；
- 一个 context 只拥有一个 worker，同一 context 的 cell 按到达顺序串行执行，不并行修改 globals；
- 不同 context 可以并行，由各自 worker、budget 和 timeout 管理；
- `reset_python` 只在指定 context idle 时重建 worker；`close_session` 只在 idle 时释放 context 和 worker。二者都不取消 running/queued cell。

### 9.1 Session lifecycle DTO

```python
@dataclass(frozen=True)
class StartSessionRequest:
    desktop_session_id: str | None = None
    entry_adapter: Literal["cli", "mcp"] = "cli"

@dataclass(frozen=True)
class PythonSessionInfo:
    context_id: str
    desktop_session_id: str
    worker_generation: int
    status: Literal["ready"]
    started_at: str

@dataclass(frozen=True)
class CloseSessionResult:
    context_id: str
    status: Literal["closed"]
```

`start_session()` 创建 context、启动 ADH 自带 runtime 的 worker，并创建或绑定一个 desktop session。v1 不提供用户 cancellation：当 context 正在执行或仍有 queued cell 时，`close_session()` 返回 `context_busy`；只允许关闭 idle context。关闭成功后终止 worker/descendants、清空 Python globals，但不删除 desktop session、event log、artifact，也不回滚任何副作用。timeout、进程崩溃和宿主进程退出仍触发内部强制清理，但不是用户可调用的 cancel contract。

### 9.2 `CellRequest`

```python
@dataclass(frozen=True)
class CellRequest:
    code: str
    context_id: str | None = None
    timeout_ms: int = 30_000
    max_actions: int = 100
    result_mode: ResultMode = "last_expression"
    entry_adapter: Literal["cli", "mcp"] = "cli"
```

`code` 必填；`timeout_ms` 和 `max_actions` 必须大于零；server 可以降低 budget。相同 `context_id` 复用 globals 和 worker generation，并通过该 context 已绑定的 desktop session 调用 `computer.*`。MCP 的 `context_id=None` 使用 connection-scoped default context，并在第一次调用时按 `start_session` 语义惰性创建；需要多个独立状态或显式释放资源的 agent 应调用 `start_session` / `close_session`。

### 9.3 `CellResult`

```python
@dataclass(frozen=True)
class EmitItem:
    type: Literal["text", "json", "image", "artifact"]
    value: JSONValue

@dataclass(frozen=True)
class CellResult:
    adh_version: str
    runtime_id: str
    entry_adapter: Literal["cli", "mcp"]
    context_id: str
    worker_generation: int
    cell_id: str
    desktop_session_id: str
    status: CellStatus
    completed_action_count: int
    has_side_effects: bool
    partial_effects: bool
    last_value: JSONValue
    emitted: tuple[EmitItem, ...]
    stdout: str
    stderr: str
    stdout_truncated: bool
    stderr_truncated: bool
    child_event_ids: tuple[str, ...]
    artifacts: tuple[ArtifactRef, ...]
    duration_ms: int
    error: ErrorInfo | None

@dataclass(frozen=True)
class ResetResult:
    context_id: str
    status: Literal["reset"]
    worker_generation: int
```

- `has_side_effects=True`：至少一个桌面动作开始执行。
- `partial_effects=True`：cell 失败或超时，但此前至少一个动作已完成。
- 成功完成全部动作时 `partial_effects=False`。
- `completed_action_count` 只统计有 completed child event 的 `computer.*` 动作。
- `last_value` 是最后 expression 的安全 JSON 序列化。
- partial effects 后必须重新 observe，不能自动重跑整个 cell。
- 未被 Python `try/except` 捕获的 `ADHActionError` 令 `status="error"`，并把异常的 `ErrorInfo` 写入 `CellResult.error`；已经完成的动作决定 `has_side_effects` 和 `partial_effects`。
- 被 agent 显式捕获的动作异常按普通 Python 控制流处理，cell 可以继续；失败 child event 仍保留在 session event log，但不增加 `completed_action_count`。

## 10. MCP API

MCP 默认只广告四个 execution tools。桌面操作仍通过 `run_python` 内的 `computer.*` 完成，不为每个动作创建独立 tool。

### 10.1 `start_session`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "desktop_session_id": {"type": ["string", "null"]}
  },
  "additionalProperties": false
}
```

返回 `PythonSessionInfo`。未指定 `desktop_session_id` 时创建或复用 adapter 的当前 desktop session，但新建独立 Python context。

### 10.2 `run_python`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "code": {"type": "string", "minLength": 1},
    "context_id": {"type": ["string", "null"]},
    "timeout_ms": {"type": "integer", "minimum": 1, "default": 30000},
    "max_actions": {"type": "integer", "minimum": 1, "default": 100},
    "result_mode": {
      "type": "string",
      "enum": ["last_expression", "none"],
      "default": "last_expression"
    }
  },
  "required": ["code"],
  "additionalProperties": false
}
```

返回：

- `content`：由 `print`、`emit`、最后 expression 和 image/artifact adapter 生成的 MCP content blocks；
- `structuredContent`：完整 `CellResult` JSON；
- tool transport error 仅用于 MCP 协议/服务完全不可用；未捕获的 Python 异常或 `ADHActionError` 返回 `structuredContent.status="error"` 和标准 `ErrorInfo`。

### 10.3 `reset_python`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "context_id": {"type": ["string", "null"]}
  },
  "additionalProperties": false
}
```

`context_id=null` 表示当前 MCP connection 的默认 context。返回：

```json
{
  "context_id": "ctx_01",
  "status": "reset",
  "worker_generation": 4
}
```

返回 JSON 是 `ResetResult` 的序列化形式。

reset 只允许在 context idle 时执行；存在 running/queued cell 时返回 `context_busy`。成功时终止旧 worker/descendants并清空 globals 和输出 buffer，但不清空 session、event log 或 artifacts，不回滚桌面或普通 Python 副作用。旧 `WindowRef`、`Observation` 和 `ElementRef` 不保证跨 generation 有效。

### 10.4 `close_session`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "context_id": {"type": ["string", "null"]}
  },
  "additionalProperties": false
}
```

`context_id=null` 表示当前 MCP connection 的 default context。返回 `CloseSessionResult`。关闭后再次使用同一个显式 `context_id` 返回 `context_not_found`；default context 可以在下一次 `run_python` 时重新惰性创建。

## 11. CLI、MCP 与 Robot 映射

CLI 和 MCP 是 execution service 的对等 code-first adapters。CLI 不提供单动作桌面命令；Robot 是 `Computer` 的直接 adapter。任何 adapter 都不得通过启动另一个 adapter 的 subprocess 来复用。

最小动作结果映射：

```text
Python success       → ActionResult(ok=True)
Python failure       → raise ADHActionError(result.ok=False, info=ErrorInfo)
CLI Python cell      → CellResult + stdout/stderr + process exit code
Robot                → success 或 keyword failure（message/code 来自 ErrorInfo）
unhandled MCP cell   → CellResult.status="error", error=ErrorInfo
```

dispatch path、fallback 和 foreground 细节只进入 event log/expert diagnostics，不进入上述 v1 public result。

| Python API | CLI | Robot keyword | MCP |
|---|---|---|---|
| `list_apps` | `adh python` cell | `List Apps` | `run_python` |
| `list_windows` | `adh python` cell | `List Windows` | `run_python` |
| `get_window` | `adh python` cell | `Get Window` | `run_python` |
| `launch_app` | `adh python` cell | `Open Target App` | `run_python` |
| `focus_window` | `adh python` cell | `Focus Window` | `run_python` |
| `observe` | `adh python` cell | `Observe Window` | `run_python` |
| `click` | `adh python` cell | `Click Element` / `Click Point` | `run_python` |
| `double_click` | `adh python` cell | `Double Click Element` / `Double Click Point` | `run_python` |
| `perform_secondary` | `adh python` cell | `Perform Secondary Action` | `run_python` |
| `type_text` | `adh python` cell | `Type Text` | `run_python` |
| `set_value` | `adh python` cell | `Set Field Value` | `run_python` |
| `press_key` | `adh python` cell | `Press Key` / `Hotkey` | `run_python` |
| `scroll` | `adh python` cell | `Scroll` | `run_python` |
| `drag` | `adh python` cell | `Drag` | `run_python` |
| `verify` | `adh python` cell | `Verify Text Visible` 等 | `run_python` |

## 12. 平台差异

| Contract | Windows | macOS |
|---|---|---|
| App/window discovery | UIA/Win32/Shell | NSWorkspace/AX |
| Window screenshot | WGC/PrintWindow | ScreenCaptureKit |
| Structured tree | UIA/MSAA | Accessibility AX |
| `bundle_id` launch | `platform_not_supported` | supported |
| `aumid` launch | supported | `platform_not_supported` |
| Background delivery | UIA/HWND/synthetic | AX/directed event |
| Foreground delivery | SetForegroundWindow + SendInput | foreground assist + HID/CGEvent |

某个平台只有在通过 code-first worker、permission、capture、action 和 adapter-parity gates 后，才能广告 `adh python` / MCP `run_python`。API contract 一致不代表底层 action path 一致。

## 13. 安全与审计边界

`adh python` 与 `run_python` 默认提供 trusted/full Python。ADH 不限制普通 Python 的文件、网络、subprocess、ctypes、import 或工作区外访问；这些行为由 agent host、OS 和企业 policy 管理，并且不进入 ADH desktop action log。

只有 `computer.*`：

- 经过 daemon policy；
- 写入 child event；
- 记录真实 action path、fallback、foreground 和 cursor 状态；
- 产生可供 Robot/RPA generator 使用的审计轨迹。

调用者不能用 `delivery="foreground"` 或 Python control flow 绕过 policy。ADH v1 不提供 approval 或用户 cancellation API；policy 只能直接允许或拒绝动作。失败或 timeout 后 CellResult 必须如实报告 partial effects。

## 14. 实现与测试要求

实现必须提供：

1. 与本文件一致的 `adh/sdk/models.py` 和 `adh/sdk/computer.py` 类型；
2. `py.typed` 或等价 type checker metadata；
3. MCP input JSON Schema；
4. DTO JSON round-trip tests；
5. 每个 public method 的参数互斥和默认值 tests；
6. 每个标准错误码至少一个 contract test 或 unreachable justification；
7. CLI/MCP `CellResult` parity tests；
8. Python cell/Robot/MCP 对同一 action 的 DTO 与 child-event parity tests；
9. Windows/macOS platform conformance suite；
10. API reference 与 runtime method inventory 的自动 diff gate。

实现可以增加内部字段和平台 metadata，但公共 serializer 只能输出本文档字段或向后兼容的可选扩展字段。
