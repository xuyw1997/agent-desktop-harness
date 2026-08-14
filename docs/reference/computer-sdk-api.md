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

在 CLI/MCP `run_python` 的 worker 中，`computer`、`session` 和 `emit` 已预置：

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
    coordinate_space: Literal["window_screenshot", "display_screenshot"]
    width: int
    height: int
    scale: float
    window_origin: Point | None
    display_origin: Point | None
```

Desktop observations use `display_screenshot`: `(0, 0)` is the selected display's screenshot origin. `display_origin` records that display's physical-pixel origin in the Windows virtual screen and can be negative for a monitor placed left of or above the primary display. Agents use display-local coordinates; the driver performs the virtual-screen conversion.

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
    bounds: Rect | None = None
    dpi: int | None = None
    visible: bool | None = None
    minimized: bool | None = None
    maximized: bool | None = None

@dataclass(frozen=True)
class DisplayRef:
    id: str
    name: str
    primary: bool
    bounds: Rect
    work_area: Rect
    scale: float
    topology_generation: str

@dataclass(frozen=True)
class DesktopRegion:
    display: DisplayRef
    rect: Rect

@dataclass(frozen=True)
class DesktopObservation:
    session_id: str
    snapshot_id: str
    platform: Platform
    display: DisplayRef
    screen: ScreenInfo
    artifacts: tuple[ArtifactRef, ...]
    capture_scope: Literal["display"] = "display"
    foreground_window: WindowRef | None = None

@dataclass(frozen=True)
class LaunchResult:
    app: AppRef
    started: bool
    windows: tuple[WindowRef, ...]

@dataclass(frozen=True)
class SessionInfo:
    session_id: str
    platform: Platform
    worker_generation: int | None
    status: Literal["ready"]
    started_at: str
```

`SessionInfo.started_at` 使用 UTC RFC 3339 时间字符串。

`worker_generation=None` 表示该 session 由 Robot/direct Computer SDK 使用且尚未启动 agent Python worker；`start_session` 创建的 execution session 必须返回非空 generation。一个 session 在任一时刻最多一个 worker。

`AppRef.id` 是 `list_apps()` 返回的 canonical identifier。Windows 可以映射到 executable/AUMID identity；macOS 可以映射到 bundle identity。`WindowRef.id` 是 opaque window identity，不暴露 HWND 或 AXUIElement handle。其可选 `bounds`、`dpi`、`visible`、`minimized` 和 `maximized` 是接口返回时的状态快照；后端不支持某项时为 `None`。Windows `bounds` 使用屏幕物理像素中的 extended-frame rectangle。需要最新状态时调用 `get_window(window)` 重新解析。窗口动作坐标仍必须来自 `observe` 的 screenshot pixel space，不得把 screen-space `bounds` 直接用于窗口相对点击。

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
    parent_index: int | None = None
    depth: int = 0
    automation_id: str | None = None
    class_name: str | None = None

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
    structure_stable: bool | None = None
    capture_attempts: int = 0
    capture_scope: Literal["window"] = "window"
    capture_failures: tuple[Mapping[str, JSONValue], ...] = ()

    def element(self, index: int) -> ElementRef: ...
    def element_summary(self, element: ElementRef | int) -> ElementSummary: ...
    def parent(self, element: ElementRef | int) -> ElementSummary | None: ...
    def ancestors(self, element: ElementRef | int) -> tuple[ElementSummary, ...]: ...
    def candidate_details(self, element: ElementRef | int, *, ancestor_limit: int = 4) -> dict[str, JSONValue]: ...
    def element_details(self, element: ElementRef | int) -> dict[str, JSONValue]: ...
    def descendants(
        self,
        element: ElementRef | int,
        *,
        role: str | None = None,
        name: str | None = None,
        value: str | None = None,
        automation_id: str | None = None,
        class_name: str | None = None,
        enabled: bool | None = None,
        visible: bool | None = None,
        exact: bool = True,
    ) -> tuple[ElementSummary, ...]: ...
    def element_bounds(self, element: ElementRef | int) -> Rect: ...
    def element_center(self, element: ElementRef | int) -> Point: ...
    def find(
        self,
        *,
        role: str | None = None,
        name: str | None = None,
        value: str | None = None,
        automation_id: str | None = None,
        class_name: str | None = None,
        contains: str | None = None,
        enabled: bool | None = None,
        visible: bool | None = True,
        exact: bool = True,
    ) -> ElementRef: ...
```

`parent_index` 仅引用同一个 Observation 内的 `element_index`，`depth` 是结构化层级，
调用方不得再解析展示用 `tree` 的缩进来恢复父子关系。`parent()` 返回直接父元素；
`ancestors()` 按从直接父元素到根的顺序返回；`descendants()` 只查询当前 Observation，
不会重新读取 live UIA。

`element_bounds()` 和 `element_center()` 只使用传入 Observation 已保存的截图像素坐标。
它们会校验 snapshot 绑定、element index、非空正尺寸 bounds 以及截图边界，不进行
role/name relocation。无法安全计算时抛出 `ADHError`，稳定错误码为
`element_bounds_unavailable`，具体原因位于 `details.reason`。

`ElementSummary.states` 只包含值为 true 的 UIA provider 状态，固定映射如下：

- `enabled`：`UIA_IsEnabled=true`，表示 provider 认为元素当前启用；
- `visible`：`UIA_IsOffscreen=false`，只表示 provider 没有把元素标记为 offscreen；
- `keyboard_focusable`：`UIA_IsKeyboardFocusable=true`；
- `focused`：`UIA_HasKeyboardFocus=true`。

状态缺失表示对应 provider 值为 false 或无法读取。特别是 `visible` 不是截图几何结论，
不能证明 bounds 与截图相交、完整位于截图内或适合坐标点击。截图几何安全性只由
`element_bounds()`、`element_center()` 和 Observation 绑定动作校验。请求截图与否不得
改变同一次 tree capture 的元素层级、states、bounds 或结构稳定性协议。

`Observation.elements` 只包含 compact summaries。完整 tree、element store、selector 和 native handle 保存在 session snapshot store 中，不默认进入模型上下文。

`Observation.element(index)` 只要求 `index` 是非负整数。它创建绑定当前 `snapshot_id` 的延迟验证 `ElementRef`，不要求 index 出现在 compact `Observation.elements` 中，也不在 worker 中保存 native handle。元素存在性、窗口作用域、stale 状态和 relocation 统一在 daemon 执行动作时根据完整 snapshot store 验证；失败时动作抛出 `unknown_element_index`、`stale_element` 等标准异常。

active snapshot 默认 TTL 30 分钟、每个 desktop session 最多 128 个并按 LRU 淘汰；daemon 已接受的 action 在完成前临时 pin 对应 snapshot。TTL/LRU eviction 后 ElementRef 抛 `missing_snapshot`。artifact retention 与 active store 独立，默认 30 天。

`Observation.find(...)` 只搜索当前 observation；完整匹配大小写不敏感，`contains` 对 name、value 和 tree line 做包含匹配。无结果返回 `selector_not_found`；多个同分最高候选返回 `ambiguous_selector`，不得默认取第一个。歧义错误中的有界 `candidates` 直接包含 `automation_id`、`class_name`、父级/深度、bounds、states 和祖先摘要；调用方可用这些事实增加 selector 条件。`candidate_details()` 和 `element_details()` 只读取当前 Observation，不访问 live UIA，也不会扩大所有元素的默认投影。

`Observation` 在 worker 内始终保留完整 `elements`。整体对象传给 `emit` 时使用 agent projection：省略 `elements`，保留 `tree`、`element_count`、snapshot/window identity 和 artifact references，并增加 `elements_omitted=true` 与 `element_filter_hint`。显式 emit 过滤后的 `ElementSummary`、字段字典或列表时不省略。tree 中的 index 可直接交给同一 observation 的 `element(index)`；需要 element metadata 或 secondary action 时先筛选 `observation.elements`。

Windows `Observation` 还包含 `structure_stable: bool | None`、`capture_attempts: int` 与 `capture_failures`。请求 tree 时，driver 使用 CUIAutomation8 Raw View cache 并有界比较结构拓扑；连续两轮一致时 `structure_stable=true`，最多三轮仍变化时返回最后一轮完整树并设置为 `false`。UIA provider/cache 采集失败最多额外重试一次；成功恢复时，原始 attempt、stage、provider message 和可提取的 HRESULT 保留在 `capture_failures`，最终仍失败时通过 `uia_observation_provider_failed` 返回同样的事实。未请求 tree 时一致性字段分别为 `None`、`0` 和空列表。该标记不因播放进度、name/value 或 bounds 等非结构属性变化而变为 false。

`Observation.capture_scope="window"` 表示截图像素只属于目标窗口的窗口截图坐标系，不承诺包含遮挡在该窗口上方的其他顶层窗口或系统覆盖层。`DesktopObservation.capture_scope="display"` 表示截图属于指定 display；同时保留 display identity、topology generation、DPI、屏幕区域和采集时的 `foreground_window`。Windows Text Extractor 读取的是最终合成的桌面像素，因此 Window Observation 不能证明目标区域在桌面上未被其他窗口遮挡；需要验证全局可见像素时应显式使用 Desktop Observation。Robot Library 直接返回同一 SDK DTO，不定义另一套 capture scope 语义。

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

    def list_displays(self) -> list[DisplayRef]: ...

    def get_display(
        self,
        display: DisplayRef | str | None = None,
        *,
        primary: bool = False,
        window: WindowRef | None = None,
    ) -> DisplayRef: ...

    def list_windows(self, app: AppRef | str | None = None) -> list[WindowRef]: ...

    def get_window(
        self,
        window: WindowRef | WindowId | None = None,
        *,
        app: AppRef | str | None = None,
        title_contains: str | None = None,
        pid: int | None = None,
        exclude_ids: WindowRef | WindowId | Iterable[WindowRef | WindowId] | None = None,
        timeout: float = 0.0,
        interval: float = 0.2,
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

    def observe_desktop(self, display: DisplayRef) -> DesktopObservation: ...

    def project_to_desktop(
        self,
        window_observation: Observation,
        rect: Rect,
    ) -> DesktopRegion: ...

    def click(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        observation: Observation | None = None,
        max_age_ms: int = 5000,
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

    def hover(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        observation: Observation | None = None,
        max_age_ms: int = 5000,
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

    def press_global_key(
        self,
        key: str,
        *,
        expected_foreground: WindowRef | None = None,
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

    def drag_desktop(
        self,
        observation: DesktopObservation,
        *,
        start: PointLike,
        end: PointLike,
    ) -> ActionResult: ...

    def verify(self, window: WindowRef, condition: Condition) -> VerificationResult: ...
```

### 4.1 Windows first-usable readiness

Windows alpha 保留上述完整 Python 类型表面。23 个公共方法均为 ready；readiness 随当前 `adh_version` 整体发布，不引入独立 profile version 或 `contract_version`：

```text
connect
list_apps
list_displays
get_display
list_windows
get_window
launch_app
focus_window
observe
observe_desktop
project_to_desktop
click
double_click
hover
perform_secondary
type_text
set_value
press_key
press_global_key
scroll
drag
drag_desktop
verify
```

#### 2026-07-30 global desktop and multi-display update

- `press_global_key` sends a chord to the current input desktop without focusing a normal window. When `expected_foreground` is supplied, a mismatch fails with `foreground_mismatch`.
- `observe_desktop` captures exactly one `DisplayRef` and uses `display_screenshot` pixels.
- `drag_desktop` accepts display-local screenshot pixels; the Windows driver maps negative virtual-screen origins and mixed-DPI layouts internally.
- `topology_generation` binds display geometry and work areas. Display removal or rearrangement makes an old reference fail with `stale_display_topology`.
- `project_to_desktop` projects a window-observation rectangle onto one display. A region spanning displays fails with `cross_display_region`; cross-display drag is intentionally deferred.
- No fixed wait method is added. Agent-authored RPA uses `time.sleep()` plus repeated `observe_desktop()` for bounded polling and verification.

#### 2026-07-31 observation-guarded transient point update

- No public `click_live(role/name)` selector is added. Stable controls continue to use fresh semantic selectors and `ElementRef` actions.
- A transient control that first fails with `stale_element` may use `click(at=..., observation=...)` or `hover(at=..., observation=...)`. The point is bound to the screenshot-bearing observation that produced it.
- The observation is valid for at most `max_age_ms` (default and maximum 5000 ms). The daemon and driver recheck session/window ownership, screenshot bounds, window geometry and DPI, display identity/topology, and the current foreground window immediately before dispatch.
- A failed guard returns `stale_observation` and performs no pointer action. The caller must observe again and recalculate the point; exploration-time coordinates must never be persisted into reusable RPA source.

首版 Windows 语义：

- `list_apps` 和 `launch_app` 共享 native installed-app inventory；`launch_app` 支持显示名、executable name、绝对路径、canonical app id、Windows `aumid` 和不经 shell 解释的 `args`。
- `observe` 支持 `include_tree/include_screenshot`；`include_actions=True` 会采集可执行的 UIA secondary actions，并要求 `include_tree=True`。
- `click` 支持 `ElementRef` 和窗口截图实际像素坐标。
- `double_click` 使用带双击时序的 foreground pointer path，不把两次 semantic invoke 伪装成双击。
- `hover` 只移动指针，不发送鼠标按下或释放；支持元素、坐标和 Observation 绑定坐标。
- `perform_secondary` 只执行当前 snapshot 通过 `include_actions=True` 披露的 action id/label。
- `type_text` 优先 UIA ValuePattern，必要时使用受审计 foreground keyboard。
- `set_value` 只使用 UIA ValuePattern 直接替换，不退化为逐字符键盘输入。
- `press_key` 支持单键、chord 和 key sequence；Windows first usable 不承诺 background keyboard injection。
- `scroll` 支持 UIA ScrollPattern 或 foreground wheel，可在一个 Python cell 中用有界循环调用。
- `drag` 使用窗口截图坐标执行一段连续的 foreground mouse-down/move/up 动作。
- `focus_window` 显式恢复并激活窗口；`verify` 只观察一次并返回结构化匹配结果。
- `delivery="auto"` 优先可靠 UIA semantic path，必要时进入受审计 foreground SendInput；`delivery="foreground"` 强制受审计 foreground path。
- `delivery="background"` 尚未 ready，稳定抛 `background_unavailable`；首版不以 PostMessage background path 作为 ready 条件。
- action 的 `verify="auto"` 与 `verify="none"` ready；显式 `verify="tree"` / `"screenshot"` 尚未 ready，返回 `platform_not_supported`。`auto` 可以在内部选择已实现的 UIA 或 screenshot verification，不承诺调用方指定 verification backend。
- `click/hover` ready forms 为 element、point 或 observation-guarded point，`double_click` ready forms 为 element 或 point；`perform_secondary/set_value` 要求 element；`type_text` ready forms 为 element 或当前窗口目标；`press_key` ready forms 为单键/chord `key` 或 sequence `keys`；`scroll` ready forms 为 element、point 或默认窗口中心；`drag` 要求不同的 start/end point。

`delivery="background"` 和显式 `verify="tree"/"screenshot"` 仍按上述稳定错误失败。daemon 的 capability registry 同时生成 method 与 option readiness metadata；调用方不得根据 CLI help、方法是否存在或一次偶然成功来推断 readiness。

## 5. 应用、窗口与观察 API

### 5.0 `Computer.connect(session_id=None)`

连接本机 ADH daemon 并返回同步 `Computer` client。endpoint 和 runtime identity 从正式安装或 dev profile 解析，不接受任意远程地址。

- `session_id=None`：创建或复用当前 adapter session。
- 指定 `session_id`：连接已有 session；不存在时抛 `session_not_found`。
- 主要错误：`daemon_unavailable`、`version_mismatch`、`runtime_identity_mismatch`、`session_not_found`。

### 5.1 `list_apps()`

返回可发现应用及其当前 targetable windows。Windows inventory 使用原生 API 合并 Start Menu shortcuts、App Paths registry、packaged app entries 和当前可见窗口；不得调用 PowerShell、`Get-StartApps`、`cmd` 或通过 shell 猜测路径。列表可以包含未运行但可启动的应用。

- 参数：无。
- 返回：`list[AppRef]`，running first，然后按 name/id 稳定排序。
- `AppRef.id` 是可直接传给 `launch_app` 的 canonical id：`exe:<absolute-path>` 或 `aumid:<AUMID>`。
- 副作用：无，不激活窗口。
- 主要错误：`daemon_unavailable`、`driver_unavailable`。

### 5.2 `list_windows(app=None)`

返回当前打开且可被 ADH 定位的窗口。

- `app`：`AppRef`、canonical app id 或名称；省略时返回所有窗口。
- 返回：`list[WindowRef]`。
- 每个 `WindowRef` 包含枚举时的窗口 bounds、DPI、可见、最小化和最大化状态快照（后端不支持时为 `None`）。
- 副作用：无，不激活或恢复窗口。
- 无匹配应用时返回空列表。

### 5.3 `get_window(...)`

把 opaque window id、旧 `WindowRef` 或查询条件解析成唯一的当前 `WindowRef`。

解析优先级：`window` 优先，否则使用 `app`、`pid`、`title_contains` 的交集。至少提供一个条件。匹配为零时抛 `window_not_found`；匹配多个时抛 `window_ambiguous` 并在 `details.candidates` 返回摘要。不得默认取第一个。

`timeout=0` 保持即时查询。大于零时，SDK 使用无截图、无 UIA tree 的 `list_windows()` 快照按 `interval` 有界轮询；`exclude_ids` 排除动作前已经存在的窗口，适合等待点击或快捷键异步创建的原生打开/保存对话框。等待过程中一旦出现多个未排除匹配，立即返回 `window_ambiguous`；超时返回包含查询、排除集合和实际等待时长的 `window_not_found`。

该方法不激活窗口。stale handle 恢复也必须通过此方法，不得手工构造 `WindowRef`。
它同时刷新 `WindowRef` 中的窗口状态快照；窗口移动、缩放或 show state 变化后应再次调用。

#### 2026-08-13 原生对话框延迟等待更新

动作成功只证明输入已派发，不证明新顶层窗口已创建并进入 EnumWindows。调用方应在动作前保存窗口 id 集合，并用 `get_window(..., exclude_ids=before_ids, timeout=..., interval=...)` 等待新窗口；不得在一次即时枚举为空后断言对话框不存在。返回目标后仍须 focus + observe，并验证文件名字段等对话框内容标记。

### 5.4 `launch_app(...)`

启动应用，并在 `wait_for_window` 秒内轮询第一个 targetable window。

- `app`：推荐使用 `AppRef` 或 canonical id；也可使用显示名、executable name 或绝对 executable path。
- `bundle_id`：仅 macOS。
- `aumid`：仅 Windows packaged/UWP app。
- `args`：原样参数序列，不通过 shell 解释。
- `wait_for_window=0`：只启动，不等待窗口。
- 返回：`LaunchResult`；应用已经运行时 `started=False`。
- 主要错误：`invalid_argument`、`app_not_found`、`launch_failed`、`platform_not_supported`。

`app`、`bundle_id`、`aumid` 必须且只能提供一种身份。

Windows resolver 按 canonical id/target、executable filename、stem、显示名、包含匹配的顺序解析；同一优先级出现多个候选时返回 `app_ambiguous`，不得默认取第一个。PATH executable 通过原生 `SearchPathW` 解析；Start Menu、App Paths 和 packaged app identity 来自 `list_apps` 的同一 inventory。`exe:` 目标必须是绝对 `.exe` 路径，命令串不作为 executable 解析。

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
- 主要错误：`window_not_found`、`permission_denied`、`capture_unavailable`、`observation_failed`、`uia_observation_provider_failed`。

每次调用仍生成新的 metadata `snapshot_id`，但 snapshot store 只保存本次 flags 明确要求采集的数据。tree 被截断时，`text_truncated=True`，`raw_node_count` 保留原始数量，`artifacts` 必须包含完整 tree 或 elements JSONL。截断不得改变 element index，也不阻止通过 `state.element(index)` 创建延迟引用。

### 5.7 Observation fixture 导出与加载

```python
from adh.sdk import export_observation_fixture, load_observation_fixture

manifest_path = export_observation_fixture(state, "fixtures/smoke", output_root=authorized_root)
fixture = load_observation_fixture(manifest_path)
```

`export_observation_fixture(observation, destination, *, output_root)` 是纯文件操作，只使用传入 Observation 及其已有 artifact，不重新 observe、不重新遍历 UIA、不重新截图。相对 destination 以 output_root 为基准；destination 必须位于显式授权的 output_root 下且不能已存在。导出目录包含 `observation.fixture.json` 和复制后的 `artifacts/`，完整 tree artifact 中的 elements 会写入 manifest，所有 artifact 使用相对路径、实际大小和 SHA-256，因此不再依赖 daemon 的 30 天 retention。

fixture schema v1 固定包含 `$schema=https://adh.local/schemas/observation-fixture-v1.schema.json`、`schema_version=1`、`fixture_type=adh.observation` 和 `actionable=false`。`load_observation_fixture(path)` 校验 schema、相对路径、文件大小和 SHA-256，只返回普通历史 JSON 数据，不创建 `Observation` 或 `ElementRef`；fixture 中的 session、snapshot、element index 和坐标不得用于 Computer action。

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
- `observation` 只能与 `at` 一起使用，并且必须是同一 session、同一窗口、包含窗口截图的当前 `Observation`；`max_age_ms` 必须在 1 到 5000 之间。
- 受保护坐标在 dispatch 前重新检查观察年龄、截图边界、窗口位置/尺寸/DPI、显示器 id/拓扑和前台窗口。任何检查失败均不发送输入，抛出 `stale_observation` 或 `foreground_mismatch`。
- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`missing_snapshot`、`unknown_element_index`、`stale_element`、`stale_observation`、`foreground_mismatch`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.3 `double_click(...)`

参数互斥规则与 `click` 相同。semantic backend 没有明确 double-click contract 时，不得把两个 Invoke 当成双击；应选择支持 click count 的 pointer path，或抛出 `unsupported_action`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：与 `click` 相同，另包括 `unsupported_action`。

### 6.4 `hover(...)`

- `element` 与 `at` 必须且只能提供一个；元素目标移动到当前 snapshot bounds 的中心。
- 该动作只移动鼠标指针，不发送 mouse-down、mouse-up 或 click。
- `observation`、`max_age_ms` 与受保护坐标规则和 `click` 相同，可用于瞬态 hover 目标。
- hover 可能显示 tooltip、菜单、预览等瞬态 UI；调用方必须在动作后重新 `observe` 并验证期望状态，指针移动成功本身不证明 UI 已出现。
- 主要失败：`missing_snapshot`、`unknown_element_index`、`stale_element`、`stale_observation`、`foreground_mismatch`、`foreground_swap_failed`、`verification_failed`。

### 6.5 `perform_secondary(...)`

执行 `observe(include_actions=True)` 披露的 secondary action。`action` 匹配 `SecondaryAction.id` 或大小写不敏感 label。未披露或已失效的 action 抛出 `unsupported_action` 或 `stale_element`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`missing_snapshot`、`stale_element`、`unsupported_action`、`verification_failed`。

### 6.6 `type_text(...)`

- 提供 `element` 时先解析元素，再选择 ValuePattern/AX set-value、定向键盘或 foreground keyboard。
- 省略 `element` 时使用当前 focused element；没有可编辑焦点时抛出 `element_not_found`。
- `text` 是字面文本；Enter、Tab、Escape 和快捷键使用 `press_key`。
- 成功返回 `ActionResult(ok=True)`。

### 6.7 `set_value(...)`

直接替换结构化可编辑元素的值。`element` 必填，只使用 ValuePattern、AX settable value 等结构化路径，不得静默退化为逐字符输入；不支持时抛出 `unsupported_action`。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`stale_element`、`element_not_found`、`unsupported_action`、`verification_failed`。

### 6.8 `press_key(...)`

- `key` 与 `keys` 必须且只能提供一个。
- `key="Control_L+s"` 表示一个 chord。
- `keys=["Alt", "h", "f", "s", "12", "Return"]` 表示依次发送的键/文本 token。
- chord 中的加号是 token 分隔符；要发送加号键，使用 `PLUS`、`EQUALS` 或
  `NUMPAD_ADD`，例如 `key="CTRL+PLUS"`。减号键使用 `MINUS` 或
  `NUMPAD_SUBTRACT`。`key="CTRL++"` 含空 token，属于非法输入。
- 单独的 `key="+"` 或 `keys=["+", "12"]` 保持为字面加号/顺序输入。
- key name 使用稳定 keysym vocabulary；平台 alias 在进入 daemon 前归一化。
- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.9 `scroll(...)`

目标优先级是 `element`、`at`、窗口 client area 中心。`element` 与 `at` 不能同时提供。`dy > 0` 向下，`dx > 0` 向右；两者不能同时为零。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`stale_element`、`background_unavailable`、`foreground_swap_failed`。

### 6.10 `drag(...)`

从 `start` 拖到 `end`，两点均为窗口截图的实际图像像素。drag 是一个连续动作，不拆成 public mouse-down/move/up API。

- 成功返回 `ActionResult(ok=True)`。
- 主要失败：`invalid_argument`、`background_unavailable`、`foreground_swap_failed`、`verification_failed`。

### 6.11 `verify(...)`

只观察一次。条件不匹配是正常结果：`VerificationResult(ok=True, matched=False)`。observation 失败才产生错误。

### 6.12 Python 等待循环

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

### 6.13 Condition mapping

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
  "capture_scope": "window",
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
  "structure_stable": true,
  "capture_attempts": 3,
  "capture_failures": [
    {
      "attempt": 1,
      "stage": "build_updated_cache",
      "message": "provider cache failed (0x80004005)",
      "hresult": "0x80004005"
    }
  ],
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
| `session_busy` | session 已有一个 running cell，不能接受新 cell、reset 或 close | 等待当前 cell 结束或新建 session |
| `version_mismatch` | 组件 `adh_version` 不完全一致 | upgrade/reinstall 全部组件 |
| `runtime_identity_mismatch` | 组件 `runtime_id` 不完全一致 | repair/reinstall 完整 runtime |
| `missing_snapshot` | ElementRef 的 snapshot 不存在 | `observe` |
| `unknown_element_index` | snapshot 中无该 index | `observe` |
| `stale_element` | 元素变化且不能安全 relocation | `observe` |
| `stale_observation` | 受保护坐标所绑定的截图已过期、越界或与当前窗口/显示器状态不一致 | 重新 `observe` 并计算坐标 |
| `element_not_found` | 目标或焦点元素不存在 | `observe` / 聚焦 |
| `selector_not_found` | find/relocation 无候选 | 修改条件 |
| `ambiguous_selector` | 多个近似候选 | 增强条件 |
| `unsupported_action` | 目标/平台不支持动作 | 换方法或 delivery |
| `action_failed` | dispatch 已尝试但未能完成动作，且没有更具体错误码 | `observe` 后决定是否重试 |
| `background_unavailable` | background-only 无路径 | 改为 `auto`/`foreground` |
| `foreground_swap_failed` | 未确认切到目标窗口 | 重新取得窗口/检查权限 |
| `verification_failed` | 动作效果未确认 | `observe` 后决策 |
| `permission_denied` | OS/TCC/UIAccess 权限不足 | doctor/permissions flow |
| `sandbox_ipc_denied` | 受限 host token 无法打开当前用户/session 的 ADH pipe | 使用已注册 MCP，或在 host sandbox 外运行 CLI；不得放宽 ACL |
| `policy_denied` | policy 拒绝桌面动作 | 改变任务或配置 |
| `desktop_locked` | 桌面不可交互 | 请用户解锁 |
| `capture_unavailable` | 窗口不能截图 | 检查权限/恢复窗口 |
| `observation_failed` | observation 失败 | 重新取得窗口并重试一次 |
| `uia_observation_provider_failed` | UIA provider/cache 在有界重试后仍无法提供完整 tree | 读取 `details.capture_attempts` 与 `details.provider_failures` 后决定是否重新观察 |
| `timeout` | cell 或动作超时 | 检查 partial effects |
| `daemon_unavailable` | adhd 不可连接 | doctor/restart |
| `driver_unavailable` | platform driver 不可连接 | doctor/repair |
| `control_indicator_unavailable` | Windows 可信桌面操控提示层无法显示 | restart ADH；提示恢复前不执行桌面副作用 |
| `worker_crashed` | Python worker 异常退出 | reset session |
| `serialization_failed` | 结果不能安全序列化 | emit 可序列化 DTO |
| `platform_not_supported` | 当前平台不支持参数/能力 | 使用平台支持项 |

`app_ambiguous`、`window_ambiguous`、`app_not_found` 和 `window_not_found` 的 `details` 使用 compact recovery contract：`candidates` 最多 8 项，每个决策字符串最多 160 字符，同时返回真实 `candidate_count`、`candidates_truncated`、原始 `query` 和 `retry_same_query=false`。应用解析错误还返回 `resolution_stage`。调用方应选择 canonical id 或增加条件，不得以相同 query 盲目重跑完整 workflow。预期的 `ADHError` 只写入 `CellResult.error`，不在 stderr 重复 Python traceback。

普通 trusted Python 的 `open()`、`subprocess`、`socket`、import 等失败使用 Python/OS 原生异常。只有 `computer.*` 进入 ADH 错误模型。

## 9. Python Execution Service

ADH 只使用一个统一的 session 身份域，不再定义独立 Python execution context：

- `session_id` 同时标识 observation、snapshot、artifact、action event、Python worker 和持久 globals；
- 每个 session 最多一个 `adh-python-worker.exe`，worker 只拥有该 session 的 globals/interpreter；
- `adhd.exe` 是 session registry、session → worker mapping、worker generation、top-level execution lease 和 lifecycle 的唯一事实源；
- `PythonExecutionService` 是 transport-neutral facade/client，不在 adapter 内保存另一套 session 状态；
- 同一 session 同一时刻最多持有一个 top-level execution lease，不提供 FIFO queue；
- 不同 session 可以各自在独立 worker 中执行；
- `reset_python` 和 `close_session` 只允许作用于 idle session，不取消 running cell。

Top-level execution lease 是统一互斥边界：`run_python` 在整个 cell 生命周期内持有 lease；该 cell 的 `computer.*` child call 只有携带 daemon 发放的 capability、`cell_id` 和 correlation id 时才允许在 lease 内受控重入。外部 Computer SDK/Robot 调用、第二个 cell、reset 和 close 在 lease 已占用时立即返回 `session_busy`。Direct SDK/Robot 的每个顶层 Computer call 也只在该次调用期间短暂持有同一 lease，结束后立即释放；任何路径都不排队。

显式创建的 session 不设自动 TTL，只在 `close_session` 或 daemon shutdown 时关闭。daemon restart 后旧 `session_id` 返回 `session_not_found`，并清理 orphan worker/descendants。MCP connection 可以拥有一个 default session；CLI `--code/--file` 使用一次性 session，CLI REPL 在 REPL 生命周期内使用一个 persistent session。

Windows trusted control indicator（更新：2026-08-14 15:51:57 +08:00）由 daemon 自动管理，不进入 public `Computer` API。session 第一个有副作用的 desktop action 显示基于 DirectComposition、Direct2D 和 DirectWrite 的蓝色 per-monitor 提示层，并跨后续 Python cells、observe/discovery 和推理间隔保持；`close_session` 或 daemon/process teardown 隐藏。提示层顶层窗口使用 `WS_EX_LAYERED | WS_EX_TRANSPARENT` 实现跨进程鼠标穿透，不能仅依赖只对同线程下层窗口有保证的 `HTTRANSPARENT`；显示后必须对提示条和可见边框位置执行命中穿透验证。提示层设置并回读验证 `WDA_EXCLUDEFROMCAPTURE`，避免进入受支持的系统截图路径。daemon 以 monotonic activity 维护 5 分钟 idle watchdog：只有 session 不存在 active cell/top-level lease 且连续 5 分钟无 activity 时才隐藏；该超时不关闭 session、不终止 worker、不清空 globals，也不改变本节“显式 session 不设自动 TTL”的合同。新的 action 可以开始新的 control episode。提示层渲染、输入穿透验证或截图排除无法建立时返回 `control_indicator_unavailable`，不得继续桌面副作用。

### 9.1 Session lifecycle DTO

```python
@dataclass(frozen=True)
class StartSessionRequest:
    entry_adapter: Literal["cli", "mcp"] = "cli"

@dataclass(frozen=True)
class CloseSessionResult:
    session_id: str
    status: Literal["closed"]
```

`start_session()` 创建唯一 session identity，并启动 ADH 自带 runtime 的 worker。v1 不提供用户 cancellation：session 正在执行 cell 时，`close_session()` 返回 `session_busy`。关闭成功后终止 worker/descendants、清空 active snapshot store 和 Python globals；已写入 event log/artifact retention store 的记录仍按 retention policy 保留，且不回滚任何副作用。

### 9.2 `CellRequest`

```python
@dataclass(frozen=True)
class CellRequest:
    code: str
    session_id: str | None = None
    timeout_ms: int = 30_000
    entry_adapter: Literal["cli", "mcp"] = "cli"
```

`code` 必填，`timeout_ms` 必须大于零。相同 `session_id` 复用 globals、worker generation、snapshot/artifact/event state；无法原子取得 session execution lease 时立即返回 `session_busy`，不得排队。MCP 的 `session_id=None` 使用 connection-scoped default session，并在第一次调用时按 `start_session` 语义惰性创建。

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
    session_id: str
    worker_generation: int
    cell_id: str
    status: CellStatus
    completed_action_count: int
    has_side_effects: bool
    partial_effects: bool
    emitted: tuple[EmitItem, ...]
    emitted_truncated: bool
    emitted_bytes: int
    emitted_original_bytes: int
    emitted_dropped_count: int
    emitted_duplicate_count: int
    emitted_limit_bytes: int
    emitted_preview: str | None
    emitted_overflow_artifact_id: str | None
    emitted_overflow_artifact_error: str | None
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
    session_id: str
    status: Literal["reset"]
    worker_generation: int
```

- `has_side_effects=True`：至少一个桌面动作开始执行。
- `partial_effects=True`：cell 失败或超时，但此前至少一个动作已完成。
- 成功完成全部动作时 `partial_effects=False`。
- `completed_action_count` 只统计有 completed `action.end` child event 的有副作用方法；discovery 与 `observe` 不计入。
- `emit(value)` 是唯一的 cell 结果通道；末尾 expression 会正常执行，但其值被丢弃。
- `emitted` 只包含显式 `emit(...)` 的安全 JSON 序列化结果；完全相同的 JSON 值只保留第一次出现，顺序不变。
- 整个 compact JSON `emitted` 数组受 `emitted_limit_bytes=32768` 的 UTF-8 硬预算约束。超出预算的完整 item 不进入 MCP 上下文，后续较小 item 仍可进入结果，不生成非法半截 JSON。worker 通过 daemon 私有能力把完整 emitted 数组写成注册 Artifact；MCP 返回最多 2 KiB 的 `emitted_preview`、原始大小和 `complete_output_artifact_id`。Artifact 写入失败不改变 cell 的业务状态，但会返回 `complete_output_artifact_error`。
- `emitted_bytes` 是最终数组字节数，`emitted_original_bytes` 是去重前所有 item 的 compact JSON 字节总量；`emitted_duplicate_count` 记录去重数，`emitted_dropped_count` 记录预算丢弃数，且 `emitted_truncated == (emitted_dropped_count > 0)`。
- partial effects 后必须重新 observe，不能自动重跑整个 cell。
- 未被 Python `try/except` 捕获的 `ADHActionError` 令 `status="error"`，并把异常的 `ErrorInfo` 写入 `CellResult.error`；已经完成的动作决定 `has_side_effects` 和 `partial_effects`。
- 被 agent 显式捕获的动作异常按普通 Python 控制流处理，cell 可以继续；失败 child event 仍保留在 session event log，但不增加 `completed_action_count`。

## 10. MCP API

MCP 广告八个工具：四个 session/Python 工具、三个 RPA 工具和一个原始日志分页工具。桌面操作仍通过 `run_python` 内的 `computer.*` 完成，不为每个动作创建独立 tool。

### 10.1 `start_session`

输入 schema：

```json
{
  "type": "object",
  "properties": {},
  "additionalProperties": false
}
```

返回统一 `SessionInfo`。一个 session 同时承载桌面状态与唯一 Python worker，不再维护第二套 execution-session DTO。

### 10.2 `run_python`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "code": {"type": "string", "minLength": 1},
    "session_id": {"type": ["string", "null"]},
    "timeout_ms": {"type": "integer", "minimum": 1, "default": 30000}
  },
  "required": ["code"],
  "additionalProperties": false
}
```

返回：

- `content`：第一个 text block 是紧凑 JSON，始终包含 `status` 和 `emitted`；非默认动作计数、partial effects、stdout/stderr、error、truncation 与未被 emitted/image 引用的 artifacts 仅在相关时出现；
- MCP 不再重复返回 `structuredContent`；完整 `CellResult` 仍是 daemon/service 内部的 transport-neutral DTO；
- tool transport error 仅用于 MCP 协议/服务完全不可用；未捕获的 Python 异常或 `ADHActionError` 在 JSON text content 中返回 `status="error"` 和标准 `ErrorInfo`。

当 cell 创建 screenshot artifact 时，`content` 最多追加最后一个非 redacted screenshot image block。Windows screenshot artifact 原生保存为 `image/png`，adapter 直接复用其 bytes；旧版 `image/bmp` artifact 仍会在 adapter 中兼容转换为 PNG。image bytes 只存在于 image block，不得复制进 JSON text content。block `_meta` 携带同一 `artifact_id`，若 emitted observation 可确定 snapshot，则同时携带 `snapshot_id`。读取、转换或大小检查失败不会改变成功 cell 的 `status`，而是返回 textual tree fallback。

CLI-only host 使用 `adh artifact get <id>` 获取 daemon 校验后的 `ArtifactRef`，使用 `adh artifact export <id> --output <path> [--force]` 原子导出并获得 size/SHA-256。artifact id 是 opaque identity，不接受路径；默认拒绝覆盖。

### 10.3 `reset_python`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "session_id": {"type": ["string", "null"]}
  },
  "additionalProperties": false
}
```

`session_id=null` 表示当前 MCP connection 的默认 session。返回：

```json
{
  "session_id": "s_001",
  "status": "reset",
  "worker_generation": 4
}
```

返回 JSON 是 `ResetResult` 的序列化形式。

reset 只允许在 session idle 时执行；存在 running cell 时返回 `session_busy`。成功时终止旧 worker/descendants并清空 globals 和输出 buffer，但保留 session identity、event log 和 retained artifacts，不回滚桌面或普通 Python 副作用。旧 `WindowRef`、`Observation` 和 `ElementRef` 不保证跨 generation 有效。

### 10.4 `close_session`

输入 schema：

```json
{
  "type": "object",
  "properties": {
    "session_id": {"type": ["string", "null"]}
  },
  "additionalProperties": false
}
```

`session_id=null` 表示当前 MCP connection 的 default session。返回 `CloseSessionResult`。关闭后再次使用同一个显式 `session_id` 返回 `session_not_found`；default session 可以在下一次 `run_python` 时重新惰性创建。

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
| `list_apps` | CLI `run_python` cell | `List Apps` | `run_python` |
| `list_windows` | CLI `run_python` cell | `List Windows` | `run_python` |
| `get_window` | CLI `run_python` cell | `Get Window` | `run_python` |
| `launch_app` | CLI `run_python` cell | `Open Target App` | `run_python` |
| `focus_window` | CLI `run_python` cell | `Focus Window` | `run_python` |
| `observe` | CLI `run_python` cell | `Observe Window` | `run_python` |
| `click` | CLI `run_python` cell | `Click Element` / `Click Point` / `Click Observed Point` | `run_python` |
| `double_click` | CLI `run_python` cell | `Double Click Element` / `Double Click Point` | `run_python` |
| `hover` | CLI `run_python` cell | `Hover Element` / `Hover Point` / `Hover Observed Point` | `run_python` |
| `perform_secondary` | CLI `run_python` cell | `Perform Secondary Action` | `run_python` |
| `type_text` | CLI `run_python` cell | `Type Text` | `run_python` |
| `set_value` | CLI `run_python` cell | `Set Field Value` | `run_python` |
| `press_key` | CLI `run_python` cell | `Press Key` / `Hotkey` | `run_python` |
| `scroll` | CLI `run_python` cell | `Scroll` | `run_python` |
| `drag` | CLI `run_python` cell | `Drag` | `run_python` |
| `verify` | CLI `run_python` cell | `Verify Text Visible` 等 | `run_python` |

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

某个平台只有在通过 code-first worker、permission、capture、action 和 adapter-parity gates 后，才能广告 CLI/MCP `run_python`。API contract 一致不代表底层 action path 一致。

## 13. 安全与审计边界

CLI/MCP `run_python` 默认提供 trusted/full Python。ADH 不限制普通 Python 的文件、网络、subprocess、ctypes、import 或工作区外访问；这些行为由 agent host、OS 和企业 policy 管理，并且不进入 ADH desktop action log。

只有 `computer.*`：

- 经过 daemon policy；
- 写入 child event；
- 记录真实 action path、fallback、foreground 和 cursor 状态；
- 产生可供 Robot runner、agent RPA debugging 和审计使用的 canonical 轨迹。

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
