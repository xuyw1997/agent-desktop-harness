from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any, Mapping

from .errors import ADHError, ErrorInfo
from .models import (
    ActionResult,
    AppRef,
    ArtifactRef,
    CellRequest,
    CellResult,
    DoctorIssue,
    DoctorReport,
    DesktopObservation,
    DisplayRef,
    ElementRef,
    ElementSummary,
    EmitItem,
    InstallIdentity,
    JSONValue,
    LaunchResult,
    Observation,
    Point,
    Rect,
    ScreenInfo,
    SecondaryAction,
    SessionInfo,
    SessionLeaseResult,
    WindowRef,
    WorkerCapabilityContext,
    WorkerCellRequest,
    WorkerChildRequest,
    WorkerChildResult,
)


class ProtocolDecodeError(ValueError):
    pass


@dataclass(frozen=True)
class VersionIdentity:
    adh_version: str
    runtime_id: str

    def validate_peer(self, peer: "VersionIdentity") -> None:
        if self.adh_version != peer.adh_version:
            raise ADHError(ErrorInfo(
                code="version_mismatch",
                message=f"Expected ADH {self.adh_version}, got {peer.adh_version}.",
                recovery="reinstall",
                retryable=False,
                details={"expected": self.adh_version, "actual": peer.adh_version},
            ))
        if self.runtime_id != peer.runtime_id:
            raise ADHError(ErrorInfo(
                code="runtime_identity_mismatch",
                message=f"Expected runtime {self.runtime_id}, got {peer.runtime_id}.",
                recovery="repair_python_runtime",
                retryable=False,
                details={"expected": self.runtime_id, "actual": peer.runtime_id},
            ))


@dataclass(frozen=True)
class RequestEnvelope:
    id: str
    adh_version: str
    runtime_id: str
    method: str
    params: Mapping[str, JSONValue]

    def model_dump(self) -> dict[str, JSONValue]:
        return {
            "id": self.id,
            "adh_version": self.adh_version,
            "runtime_id": self.runtime_id,
            "method": self.method,
            "params": dict(self.params),
        }


@dataclass(frozen=True)
class ResponseEnvelope:
    id: str
    adh_version: str
    runtime_id: str
    ok: bool
    result: JSONValue
    error: ErrorInfo | None

    def __post_init__(self) -> None:
        if self.ok and self.error is not None:
            raise ProtocolDecodeError("successful response cannot contain error")
        if not self.ok and self.error is None:
            raise ProtocolDecodeError("failed response must contain error")


def encode_json(value: Any, *, canonical: bool = False) -> bytes:
    if hasattr(value, "model_dump"):
        value = value.model_dump()
    separators = (",", ":") if canonical else (",", ": ")
    return json.dumps(value, ensure_ascii=False, sort_keys=canonical, separators=separators).encode("utf-8")


def decode_json(data: bytes | str) -> JSONValue:
    try:
        value = json.loads(data)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ProtocolDecodeError("malformed UTF-8 JSON") from exc
    return value


def _object(value: Any, context: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ProtocolDecodeError(f"{context} must be an object")
    return value


def decode_request(data: bytes | str) -> RequestEnvelope:
    value = _object(decode_json(data), "request")
    try:
        params = _object(value.get("params", {}), "request.params")
        return RequestEnvelope(
            id=str(value["id"]),
            adh_version=str(value["adh_version"]),
            runtime_id=str(value["runtime_id"]),
            method=str(value["method"]),
            params=params,
        )
    except KeyError as exc:
        raise ProtocolDecodeError(f"request missing field {exc.args[0]}") from exc


def error_info(value: Mapping[str, Any]) -> ErrorInfo:
    try:
        return ErrorInfo(
            code=str(value["code"]),
            message=str(value["message"]),
            recovery=None if value.get("recovery") is None else str(value["recovery"]),
            retryable=bool(value["retryable"]),
            details=_object(value.get("details", {}), "error.details"),
        )
    except KeyError as exc:
        raise ProtocolDecodeError(f"error missing field {exc.args[0]}") from exc


def decode_response(data: bytes | str) -> ResponseEnvelope:
    value = _object(decode_json(data), "response")
    try:
        raw_error = value.get("error")
        return ResponseEnvelope(
            id=str(value["id"]),
            adh_version=str(value["adh_version"]),
            runtime_id=str(value["runtime_id"]),
            ok=bool(value["ok"]),
            result=value.get("result"),
            error=error_info(_object(raw_error, "response.error")) if raw_error is not None else None,
        )
    except KeyError as exc:
        raise ProtocolDecodeError(f"response missing field {exc.args[0]}") from exc


def point(value: Mapping[str, Any]) -> Point:
    return Point(x=float(value["x"]), y=float(value["y"]))


def rect(value: Mapping[str, Any]) -> Rect:
    return Rect(x=float(value["x"]), y=float(value["y"]), width=float(value["width"]), height=float(value["height"]))


def window_ref(value: Mapping[str, Any]) -> WindowRef:
    window_id = value["id"]
    if isinstance(window_id, bool) or not isinstance(window_id, (str, int)):
        raise ProtocolDecodeError("window.id must be a string or integer")
    return WindowRef(
        app=str(value["app"]), id=window_id,
        title=None if value.get("title") is None else str(value["title"]),
        pid=None if value.get("pid") is None else int(value["pid"]),
        bounds=(
            rect(_object(value["bounds"], "window.bounds"))
            if value.get("bounds") is not None else None
        ),
        dpi=None if value.get("dpi") is None else int(value["dpi"]),
        visible=None if value.get("visible") is None else bool(value["visible"]),
        minimized=None if value.get("minimized") is None else bool(value["minimized"]),
        maximized=None if value.get("maximized") is None else bool(value["maximized"]),
    )


def display_ref(value: Mapping[str, Any]) -> DisplayRef:
    return DisplayRef(
        id=str(value["id"]),
        name=str(value["name"]),
        primary=bool(value["primary"]),
        bounds=rect(_object(value["bounds"], "display.bounds")),
        work_area=rect(_object(value["work_area"], "display.work_area")),
        scale=float(value["scale"]),
        topology_generation=str(value["topology_generation"]),
    )


def app_ref(value: Mapping[str, Any]) -> AppRef:
    return AppRef(
        id=str(value["id"]), name=str(value["name"]), platform=value["platform"],
        is_running=bool(value["is_running"]),
        pid=None if value.get("pid") is None else int(value["pid"]),
        windows=tuple(window_ref(_object(item, "window")) for item in value.get("windows", [])),
    )


def artifact_ref(value: Mapping[str, Any]) -> ArtifactRef:
    return ArtifactRef(
        id=str(value["id"]), kind=value["kind"],
        media_type=None if value.get("media_type") is None else str(value["media_type"]),
        path=None if value.get("path") is None else str(value["path"]),
        size_bytes=None if value.get("size_bytes") is None else int(value["size_bytes"]),
        sha256=None if value.get("sha256") is None else str(value["sha256"]),
        redacted=bool(value.get("redacted", False)), truncated=bool(value.get("truncated", False)),
    )


def element_summary(value: Mapping[str, Any]) -> ElementSummary:
    raw_bounds = value.get("bounds")
    return ElementSummary(
        element_index=int(value["element_index"]),
        parent_index=(
            None if value.get("parent_index") is None else int(value["parent_index"])
        ),
        depth=int(value.get("depth", 0)),
        role=str(value["role"]),
        name=None if value.get("name") is None else str(value["name"]), value=value.get("value"),
        automation_id=(
            None if value.get("automation_id") is None else str(value["automation_id"])
        ),
        class_name=None if value.get("class_name") is None else str(value["class_name"]),
        bounds=rect(_object(raw_bounds, "element.bounds")) if raw_bounds is not None else None,
        states=tuple(str(item) for item in value.get("states", [])),
        actions=tuple(SecondaryAction(id=str(item["id"]), label=str(item["label"])) for item in value.get("actions", [])),
    )


def observation(value: Mapping[str, Any]) -> Observation:
    raw_screen = value.get("screen")
    screen = None
    if raw_screen is not None:
        raw_screen = _object(raw_screen, "observation.screen")
        raw_origin = raw_screen.get("window_origin")
        screen = ScreenInfo(
            coordinate_space=raw_screen["coordinate_space"], width=int(raw_screen["width"]),
            height=int(raw_screen["height"]), scale=float(raw_screen["scale"]),
            window_origin=point(_object(raw_origin, "screen.window_origin")) if raw_origin is not None else None,
            display_origin=(
                point(_object(raw_screen["display_origin"], "screen.display_origin"))
                if raw_screen.get("display_origin") is not None else None
            ),
        )
    return Observation(
        session_id=str(value["session_id"]), snapshot_id=str(value["snapshot_id"]),
        platform=value["platform"], window=window_ref(_object(value["window"], "observation.window")),
        screen=screen, tree=None if value.get("tree") is None else str(value["tree"]),
        elements=tuple(element_summary(_object(item, "element")) for item in value.get("elements", [])),
        element_count=int(value["element_count"]), raw_node_count=int(value["raw_node_count"]),
        text_truncated=bool(value["text_truncated"]),
        artifacts=tuple(artifact_ref(_object(item, "artifact")) for item in value.get("artifacts", [])),
        structure_stable=(
            None if value.get("structure_stable") is None else bool(value["structure_stable"])
        ),
        capture_attempts=int(value.get("capture_attempts", 0)),
        capture_scope=str(value.get("capture_scope", "window")),
        capture_failures=tuple(
            dict(_object(item, "observation.capture_failure"))
            for item in value.get("capture_failures", [])
        ),
    )


def desktop_observation(value: Mapping[str, Any]) -> DesktopObservation:
    raw_screen = _object(value["screen"], "desktop_observation.screen")
    raw_origin = raw_screen.get("display_origin")
    return DesktopObservation(
        session_id=str(value["session_id"]),
        snapshot_id=str(value["snapshot_id"]),
        platform=value["platform"],
        display=display_ref(_object(value["display"], "desktop_observation.display")),
        screen=ScreenInfo(
            coordinate_space=raw_screen["coordinate_space"],
            width=int(raw_screen["width"]),
            height=int(raw_screen["height"]),
            scale=float(raw_screen["scale"]),
            window_origin=None,
            display_origin=(
                point(_object(raw_origin, "screen.display_origin"))
                if raw_origin is not None else None
            ),
        ),
        artifacts=tuple(
            artifact_ref(_object(item, "artifact")) for item in value.get("artifacts", [])
        ),
        capture_scope=str(value.get("capture_scope", "display")),
        foreground_window=(
            None
            if value.get("foreground_window") is None
            else window_ref(_object(value["foreground_window"], "foreground_window"))
        ),
    )


def cell_request(value: Mapping[str, Any]) -> CellRequest:
    return CellRequest(
        code=value["code"], session_id=value.get("session_id"), timeout_ms=int(value.get("timeout_ms", 30_000)),
        entry_adapter=value.get("entry_adapter", "cli"),
    )


def worker_capability_context(value: Mapping[str, Any]) -> WorkerCapabilityContext:
    return WorkerCapabilityContext(
        session_id=str(value["session_id"]),
        worker_generation=int(value["worker_generation"]),
        cell_id=str(value["cell_id"]),
        capability_token=str(value["capability_token"]),
    )


def worker_cell_request(value: Mapping[str, Any]) -> WorkerCellRequest:
    return WorkerCellRequest(
        request=cell_request(_object(value["request"], "worker_cell_request.request")),
        capability=worker_capability_context(
            _object(value["capability"], "worker_cell_request.capability")
        ),
    )


def worker_child_request(value: Mapping[str, Any]) -> WorkerChildRequest:
    return WorkerChildRequest(
        id=str(value["id"]),
        session_id=str(value["session_id"]),
        worker_generation=int(value["worker_generation"]),
        cell_id=str(value["cell_id"]),
        capability_token=str(value["capability_token"]),
        method=str(value["method"]),
        params=_object(value.get("params", {}), "worker_child_request.params"),
    )


def worker_child_result(value: Mapping[str, Any]) -> WorkerChildResult:
    raw_error = value.get("error")
    return WorkerChildResult(
        id=str(value["id"]),
        ok=bool(value["ok"]),
        result=value.get("result"),
        error=error_info(_object(raw_error, "worker_child_result.error"))
        if raw_error is not None
        else None,
        event_id=None if value.get("event_id") is None else str(value["event_id"]),
        is_action=bool(value.get("is_action", False)),
    )


def cell_result(value: Mapping[str, Any]) -> CellResult:
    raw_error = value.get("error")
    return CellResult(
        adh_version=str(value["adh_version"]), runtime_id=str(value["runtime_id"]),
        entry_adapter=value["entry_adapter"], session_id=str(value["session_id"]),
        worker_generation=int(value["worker_generation"]), cell_id=str(value["cell_id"]), status=value["status"],
        completed_action_count=int(value["completed_action_count"]), has_side_effects=bool(value["has_side_effects"]),
        partial_effects=bool(value["partial_effects"]),
        emitted=tuple(EmitItem(type=item["type"], value=item.get("value")) for item in value.get("emitted", [])),
        emitted_truncated=bool(value.get("emitted_truncated", False)),
        emitted_bytes=int(value.get("emitted_bytes", 2)),
        emitted_original_bytes=int(value.get("emitted_original_bytes", value.get("emitted_bytes", 2))),
        emitted_dropped_count=int(value.get("emitted_dropped_count", 0)),
        emitted_duplicate_count=int(value.get("emitted_duplicate_count", 0)),
        emitted_limit_bytes=int(value.get("emitted_limit_bytes", 32 * 1024)),
        emitted_preview=None if value.get("emitted_preview") is None else str(value["emitted_preview"]),
        emitted_overflow_artifact_id=None if value.get("emitted_overflow_artifact_id") is None else str(value["emitted_overflow_artifact_id"]),
        emitted_overflow_artifact_error=None if value.get("emitted_overflow_artifact_error") is None else str(value["emitted_overflow_artifact_error"]),
        stdout=str(value["stdout"]), stderr=str(value["stderr"]),
        stdout_truncated=bool(value["stdout_truncated"]), stderr_truncated=bool(value["stderr_truncated"]),
        child_event_ids=tuple(str(item) for item in value.get("child_event_ids", [])),
        artifacts=tuple(artifact_ref(_object(item, "artifact")) for item in value.get("artifacts", [])),
        duration_ms=int(value["duration_ms"]),
        error=error_info(_object(raw_error, "cell_result.error")) if raw_error is not None else None,
    )


def session_info(value: Mapping[str, Any]) -> SessionInfo:
    return SessionInfo(
        session_id=str(value["session_id"]),
        platform=value["platform"],
        worker_generation=None
        if value.get("worker_generation") is None
        else int(value["worker_generation"]),
        status=value["status"],
        started_at=str(value["started_at"]),
    )


def session_lease_result(value: Mapping[str, Any]) -> SessionLeaseResult:
    return SessionLeaseResult(
        session_id=str(value["session_id"]),
        lease_id=str(value["lease_id"]),
        owner=value["owner"],
    )


def doctor_report(value: Mapping[str, Any]) -> DoctorReport:
    install = _object(value["install"], "doctor.install")
    return DoctorReport(
        adh_version=str(value["adh_version"]), platform=value["platform"], mode=value["mode"], ready=bool(value["ready"]),
        issues=tuple(DoctorIssue(
            code=str(item["code"]), severity=item["severity"], message=str(item["message"]),
            recovery=None if item.get("recovery") is None else str(item["recovery"]),
        ) for item in value.get("issues", [])),
        next_action=None if value.get("next_action") is None else str(value["next_action"]),
        install=InstallIdentity(
            install_channel=install["install_channel"], install_root=str(install["install_root"]),
            runtime_id=str(install["runtime_id"]),
        ),
        platform_details=_object(value.get("platform_details", {}), "doctor.platform_details"),
    )


__all__ = [
    "ProtocolDecodeError", "RequestEnvelope", "ResponseEnvelope", "VersionIdentity", "decode_json",
    "decode_request", "decode_response", "encode_json", "observation", "desktop_observation",
    "display_ref", "cell_request", "cell_result",
    "worker_capability_context", "worker_cell_request", "worker_child_request", "worker_child_result",
    "session_info", "session_lease_result", "doctor_report",
]
