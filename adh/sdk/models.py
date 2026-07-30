from __future__ import annotations

from dataclasses import asdict, dataclass, fields, is_dataclass
from typing import Any, Literal, Mapping, TypeAlias

JSONScalar: TypeAlias = str | int | float | bool | None
JSONValue: TypeAlias = JSONScalar | list["JSONValue"] | dict[str, "JSONValue"]
Platform: TypeAlias = Literal["windows", "macos"]
WindowId: TypeAlias = str | int
EntryAdapter: TypeAlias = Literal["cli", "mcp"]
CellStatus: TypeAlias = Literal["ok", "error", "timeout"]
LeaseOwner: TypeAlias = Literal["sdk", "robot"]


def _json_value(value: Any) -> JSONValue:
    if is_dataclass(value) and not isinstance(value, type):
        return {item.name: _json_value(getattr(value, item.name)) for item in fields(value)}
    if isinstance(value, Mapping):
        return {str(key): _json_value(item) for key, item in value.items()}
    if isinstance(value, (tuple, list)):
        return [_json_value(item) for item in value]
    if value is None or isinstance(value, (str, int, float, bool)):
        return value
    raise TypeError(f"{type(value).__name__} is not JSON-compatible")


class ModelMixin:
    def model_dump(self, *, mode: str = "python") -> dict[str, JSONValue]:
        del mode
        value = _json_value(self)
        if not isinstance(value, dict):
            raise TypeError("DTO must serialize to a JSON object")
        return value


def _require_literal(name: str, value: str, allowed: tuple[str, ...]) -> None:
    if value not in allowed:
        raise ValueError(f"{name} must be one of {allowed!r}")


@dataclass(frozen=True)
class Point(ModelMixin):
    x: float
    y: float


@dataclass(frozen=True)
class Rect(ModelMixin):
    x: float
    y: float
    width: float
    height: float


@dataclass(frozen=True)
class ScreenInfo(ModelMixin):
    coordinate_space: Literal["window_screenshot", "display_screenshot"]
    width: int
    height: int
    scale: float
    window_origin: Point | None
    display_origin: Point | None = None

    def __post_init__(self) -> None:
        _require_literal("coordinate_space", self.coordinate_space, ("window_screenshot", "display_screenshot"))
        if self.width < 0 or self.height < 0:
            raise ValueError("screen dimensions cannot be negative")
        if self.coordinate_space == "window_screenshot" and self.display_origin is not None:
            raise ValueError("window screenshots cannot have display_origin")
        if self.coordinate_space == "display_screenshot" and self.window_origin is not None:
            raise ValueError("display screenshots cannot have window_origin")


@dataclass(frozen=True)
class DisplayRef(ModelMixin):
    id: str
    name: str
    primary: bool
    bounds: Rect
    work_area: Rect
    scale: float
    topology_generation: str

    def __post_init__(self) -> None:
        if not self.id or not self.topology_generation:
            raise ValueError("display identity cannot be empty")
        if self.bounds.width <= 0 or self.bounds.height <= 0:
            raise ValueError("display bounds must be positive")
        if self.scale <= 0:
            raise ValueError("display scale must be positive")


@dataclass(frozen=True)
class DesktopRegion(ModelMixin):
    display: DisplayRef
    rect: Rect

    def __post_init__(self) -> None:
        if self.rect.width <= 0 or self.rect.height <= 0:
            raise ValueError("desktop region must be positive")


@dataclass(frozen=True)
class DesktopObservation(ModelMixin):
    session_id: str
    snapshot_id: str
    platform: Platform
    display: DisplayRef
    screen: ScreenInfo
    artifacts: tuple[ArtifactRef, ...]

    def __post_init__(self) -> None:
        _require_literal("platform", self.platform, ("windows", "macos"))
        if self.screen.coordinate_space != "display_screenshot":
            raise ValueError("desktop observation requires display_screenshot coordinates")


@dataclass(frozen=True)
class WindowRef(ModelMixin):
    app: str
    id: WindowId
    title: str | None
    pid: int | None

    def __post_init__(self) -> None:
        if isinstance(self.id, bool) or not isinstance(self.id, (str, int)):
            raise TypeError("window id must be a string or integer")


@dataclass(frozen=True)
class AppRef(ModelMixin):
    id: str
    name: str
    platform: Platform
    is_running: bool
    pid: int | None
    windows: tuple[WindowRef, ...]

    def __post_init__(self) -> None:
        _require_literal("platform", self.platform, ("windows", "macos"))

    def model_dump_for_emit(self) -> dict[str, JSONValue]:
        """Return the compact agent projection used by list_apps emits."""
        value: dict[str, JSONValue] = {
            "id": self.id,
            "name": self.name,
            "is_running": self.is_running,
        }
        if self.platform != "windows":
            value["platform"] = self.platform
        if self.pid is not None:
            value["pid"] = self.pid
        if self.windows:
            windows: list[JSONValue] = []
            for window in self.windows:
                item: dict[str, JSONValue] = {"id": window.id}
                if window.title is not None:
                    item["title"] = window.title
                if window.pid is not None:
                    item["pid"] = window.pid
                windows.append(item)
            value["windows"] = windows
        return value


@dataclass(frozen=True)
class LaunchResult(ModelMixin):
    app: AppRef
    started: bool
    windows: tuple[WindowRef, ...]


@dataclass(frozen=True)
class SessionInfo(ModelMixin):
    session_id: str
    platform: Platform
    worker_generation: int | None
    status: Literal["ready"]
    started_at: str

    def __post_init__(self) -> None:
        _require_literal("platform", self.platform, ("windows", "macos"))
        _require_literal("status", self.status, ("ready",))
        if self.worker_generation is not None and self.worker_generation < 0:
            raise ValueError("worker_generation cannot be negative")


@dataclass(frozen=True)
class ElementRef(ModelMixin):
    snapshot_id: str
    element_index: int

    def __post_init__(self) -> None:
        if isinstance(self.element_index, bool) or self.element_index < 0:
            raise ValueError("element_index must be a non-negative integer")


@dataclass(frozen=True)
class SecondaryAction(ModelMixin):
    id: str
    label: str


@dataclass(frozen=True)
class ElementSummary(ModelMixin):
    element_index: int
    role: str
    name: str | None
    value: JSONValue
    bounds: Rect | None
    states: tuple[str, ...]
    actions: tuple[SecondaryAction, ...]

    def __post_init__(self) -> None:
        if self.element_index < 0:
            raise ValueError("element_index cannot be negative")


@dataclass(frozen=True)
class ArtifactRef(ModelMixin):
    id: str
    kind: Literal["image", "tree", "jsonl", "text", "file"]
    media_type: str | None
    path: str | None
    size_bytes: int | None = None
    sha256: str | None = None
    redacted: bool = False
    truncated: bool = False

    def __post_init__(self) -> None:
        _require_literal("kind", self.kind, ("image", "tree", "jsonl", "text", "file"))
        if self.size_bytes is not None and self.size_bytes < 0:
            raise ValueError("size_bytes cannot be negative")


@dataclass(frozen=True)
class Observation(ModelMixin):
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

    def __post_init__(self) -> None:
        _require_literal("platform", self.platform, ("windows", "macos"))
        if self.element_count < 0 or self.raw_node_count < 0:
            raise ValueError("observation counts cannot be negative")
        if self.capture_attempts < 0:
            raise ValueError("capture_attempts cannot be negative")
        if self.tree is None and (self.structure_stable is not None or self.capture_attempts != 0):
            raise ValueError("tree consistency metadata requires a captured tree")
        if self.tree is not None and (self.structure_stable is None or self.capture_attempts <= 0):
            raise ValueError("captured tree requires consistency metadata")

    def model_dump_for_emit(self) -> dict[str, JSONValue]:
        """Return the tree-first agent projection without the full element array."""
        value = self.model_dump(mode="json")
        value.pop("elements", None)
        value["elements_omitted"] = True
        value["element_filter_hint"] = (
            "Elements are omitted from whole-observation output. Use a tree index with the "
            "in-session observation.element(index) for element-targeted actions, or filter "
            "observation.elements by index, role, name, or value and emit only matching fields."
        )
        return value

    def element(self, index: int) -> ElementRef:
        return ElementRef(snapshot_id=self.snapshot_id, element_index=index)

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
    ) -> ElementRef:
        from .errors import ADHError, ErrorInfo

        def equal(actual: str | None, expected: str) -> bool:
            actual = actual or ""
            return actual.casefold() == expected.casefold() if exact else expected.casefold() in actual.casefold()

        matches: list[ElementSummary] = []
        for item in self.elements:
            if role is not None and not equal(item.role, role):
                continue
            if name is not None and not equal(item.name, name):
                continue
            if value is not None and not equal(None if item.value is None else str(item.value), value):
                continue
            if enabled is not None and (("enabled" in item.states) != enabled):
                continue
            if visible is not None and (("visible" in item.states) != visible):
                continue
            if contains is not None:
                haystack = "\n".join((item.name or "", "" if item.value is None else str(item.value), self.tree or ""))
                if contains.casefold() not in haystack.casefold():
                    continue
            matches.append(item)

        if len(matches) != 1:
            code = "selector_not_found" if not matches else "ambiguous_selector"
            raise ADHError(ErrorInfo(
                code=code,
                message="No element matched the selector." if not matches else "Multiple elements matched the selector.",
                recovery="modify_selector",
                retryable=True,
                details={"candidate_count": len(matches)},
            ))
        return self.element(matches[0].element_index)


@dataclass(frozen=True)
class ActionResult(ModelMixin):
    ok: bool


@dataclass(frozen=True)
class ErrorInfo(ModelMixin):
    code: str
    message: str
    recovery: str | None
    retryable: bool
    details: Mapping[str, JSONValue]


@dataclass(frozen=True)
class VerificationResult(ModelMixin):
    ok: bool
    matched: bool
    attempts: int
    last_snapshot_id: str | None
    duration_ms: int
    error: "ErrorInfo | None"


@dataclass(frozen=True)
class StartSessionRequest(ModelMixin):
    entry_adapter: EntryAdapter = "cli"
    set_current: bool = False

    def __post_init__(self) -> None:
        _require_literal("entry_adapter", self.entry_adapter, ("cli", "mcp"))


@dataclass(frozen=True)
class CloseSessionResult(ModelMixin):
    session_id: str
    status: Literal["closed"]

    def __post_init__(self) -> None:
        _require_literal("status", self.status, ("closed",))


@dataclass(frozen=True)
class CellRequest(ModelMixin):
    code: str
    session_id: str | None = None
    timeout_ms: int = 30_000
    entry_adapter: EntryAdapter = "cli"

    def __post_init__(self) -> None:
        if not isinstance(self.code, str):
            raise TypeError("code must be a string")
        if isinstance(self.timeout_ms, bool) or self.timeout_ms <= 0:
            raise ValueError("timeout_ms must be greater than zero")
        if self.entry_adapter not in ("cli", "mcp"):
            raise ValueError("invalid entry_adapter")


@dataclass(frozen=True)
class WorkerCapabilityContext(ModelMixin):
    """Daemon-issued internal capability for exactly one worker cell."""

    session_id: str
    worker_generation: int
    cell_id: str
    capability_token: str

    def __post_init__(self) -> None:
        if not self.session_id or not self.cell_id or not self.capability_token:
            raise ValueError("worker capability identity must not be empty")
        if self.worker_generation <= 0:
            raise ValueError("worker_generation must be greater than zero")


@dataclass(frozen=True)
class WorkerCellRequest(ModelMixin):
    """Internal daemon-to-worker execution envelope."""

    request: CellRequest
    capability: WorkerCapabilityContext

    def __post_init__(self) -> None:
        if self.request.session_id not in (None, self.capability.session_id):
            raise ValueError("cell request and capability session_id must match")


@dataclass(frozen=True)
class WorkerChildRequest(ModelMixin):
    id: str
    session_id: str
    worker_generation: int
    cell_id: str
    capability_token: str
    method: str
    params: Mapping[str, JSONValue]

    def __post_init__(self) -> None:
        if not self.id or not self.session_id or not self.cell_id or not self.capability_token:
            raise ValueError("worker child request identity must not be empty")
        if self.worker_generation <= 0:
            raise ValueError("worker_generation must be greater than zero")
        if not self.method.startswith("computer."):
            raise ValueError("worker child request must target computer.*")


@dataclass(frozen=True)
class WorkerChildResult(ModelMixin):
    id: str
    ok: bool
    result: JSONValue
    error: "ErrorInfo | None"
    event_id: str | None
    is_action: bool

    def __post_init__(self) -> None:
        if not self.id:
            raise ValueError("worker child result id must not be empty")
        if self.ok and self.error is not None:
            raise ValueError("successful worker child result cannot contain error")
        if not self.ok and self.error is None:
            raise ValueError("failed worker child result must contain error")


@dataclass(frozen=True)
class EmitItem(ModelMixin):
    type: Literal["text", "json", "image", "artifact"]
    value: JSONValue

    def __post_init__(self) -> None:
        _require_literal("type", self.type, ("text", "json", "image", "artifact"))


@dataclass(frozen=True)
class CellResult(ModelMixin):
    adh_version: str
    runtime_id: str
    entry_adapter: EntryAdapter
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
    stdout: str
    stderr: str
    stdout_truncated: bool
    stderr_truncated: bool
    child_event_ids: tuple[str, ...]
    artifacts: tuple[ArtifactRef, ...]
    duration_ms: int
    error: "ErrorInfo | None"

    def __post_init__(self) -> None:
        _require_literal("entry_adapter", self.entry_adapter, ("cli", "mcp"))
        _require_literal("status", self.status, ("ok", "error", "timeout"))
        if self.worker_generation < 0 or self.completed_action_count < 0 or self.duration_ms < 0:
            raise ValueError("cell result counters cannot be negative")
        if min(
            self.emitted_bytes,
            self.emitted_original_bytes,
            self.emitted_dropped_count,
            self.emitted_duplicate_count,
            self.emitted_limit_bytes,
        ) < 0:
            raise ValueError("emitted result counters cannot be negative")
        if self.emitted_bytes > self.emitted_limit_bytes:
            raise ValueError("emitted bytes cannot exceed the result limit")
        if self.emitted_truncated != (self.emitted_dropped_count > 0):
            raise ValueError("emitted_truncated must match emitted_dropped_count")
        if self.status == "ok" and self.partial_effects:
            raise ValueError("successful CellResult cannot report partial_effects")
        if self.partial_effects and (not self.has_side_effects or self.completed_action_count == 0):
            raise ValueError("partial_effects requires at least one completed side effect")


@dataclass(frozen=True)
class ResetResult(ModelMixin):
    session_id: str
    status: Literal["reset"]
    worker_generation: int

    def __post_init__(self) -> None:
        _require_literal("status", self.status, ("reset",))
        if self.worker_generation < 0:
            raise ValueError("worker_generation cannot be negative")


@dataclass(frozen=True)
class SessionLeaseResult(ModelMixin):
    session_id: str
    lease_id: str
    owner: LeaseOwner

    def __post_init__(self) -> None:
        _require_literal("owner", self.owner, ("sdk", "robot"))
        if not self.session_id or not self.lease_id:
            raise ValueError("session_id and lease_id must not be empty")


@dataclass(frozen=True)
class DoctorIssue(ModelMixin):
    code: str
    severity: Literal["info", "warning", "error"]
    message: str
    recovery: str | None

    def __post_init__(self) -> None:
        _require_literal("severity", self.severity, ("info", "warning", "error"))


@dataclass(frozen=True)
class InstallIdentity(ModelMixin):
    install_channel: Literal[
        "windows_zip", "windows_npm", "windows_installer", "macos_app", "homebrew_cask", "macos_npm", "dev"
    ]
    install_root: str
    runtime_id: str

    def __post_init__(self) -> None:
        _require_literal(
            "install_channel",
            self.install_channel,
            ("windows_zip", "windows_npm", "windows_installer", "macos_app", "homebrew_cask", "macos_npm", "dev"),
        )


@dataclass(frozen=True)
class DoctorReport(ModelMixin):
    adh_version: str
    platform: Platform
    mode: Literal["dev", "release"]
    ready: bool
    issues: tuple[DoctorIssue, ...]
    next_action: str | None
    install: InstallIdentity
    platform_details: Mapping[str, JSONValue]

    def __post_init__(self) -> None:
        _require_literal("platform", self.platform, ("windows", "macos"))
        _require_literal("mode", self.mode, ("dev", "release"))
        has_error = any(issue.severity == "error" for issue in self.issues)
        if self.ready and has_error:
            raise ValueError("ready DoctorReport cannot contain an error issue")
        if not self.ready and not has_error:
            raise ValueError("unready DoctorReport must contain an error issue")

__all__ = [name for name, value in tuple(globals().items()) if isinstance(value, type) and value.__module__ == __name__]
