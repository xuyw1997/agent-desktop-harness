from __future__ import annotations

import json
import os
from collections.abc import Iterable, Mapping
from pathlib import Path
from typing import Any


DEFAULT_EVENT_LIMIT = 12
DEFAULT_READ_LIMIT_BYTES = 8 * 1024 * 1024


def daemon_event_log_path() -> Path:
    configured = os.environ.get("ADH_DATA_ROOT")
    if configured:
        return Path(configured).expanduser().resolve() / "logs" / "events-stage2.jsonl"
    local = os.environ.get("LOCALAPPDATA")
    if local:
        return Path(local).resolve() / "ADH" / "logs" / "events-stage2.jsonl"
    return Path.cwd().resolve() / ".adh" / "logs" / "events-stage2.jsonl"


def read_events(
    path: Path, *, max_bytes: int = DEFAULT_READ_LIMIT_BYTES
) -> list[dict[str, Any]]:
    if not path.is_file():
        return []
    events: list[dict[str, Any]] = []
    try:
        with path.open("rb") as stream:
            size = path.stat().st_size
            if size > max_bytes:
                stream.seek(size - max_bytes)
                stream.readline()  # discard the partial first JSONL record
            for raw_line in stream:
                try:
                    value = json.loads(raw_line.decode("utf-8"))
                except (TypeError, UnicodeDecodeError, json.JSONDecodeError):
                    continue
                if isinstance(value, dict):
                    events.append(value)
    except OSError:
        return []
    return events


def event_kind(event: Mapping[str, Any]) -> str:
    return str(event.get("kind") or event.get("event") or "")


def _event_artifacts(event: Mapping[str, Any]) -> list[dict[str, Any]]:
    artifacts = event.get("artifacts")
    if not isinstance(artifacts, list):
        payload = event.get("payload")
        artifacts = payload.get("artifacts") if isinstance(payload, dict) else None
    if not isinstance(artifacts, list):
        return []
    return [dict(item) for item in artifacts if isinstance(item, dict)]


def _matches_execution(
    event: Mapping[str, Any],
    *,
    execution_id: str | None,
    session_id: str | None,
    cell_id: str | None,
    child_event_ids: set[str],
) -> bool:
    if execution_id is not None and (
        event.get("execution_id") == execution_id or event.get("run_id") == execution_id
    ):
        return True
    if cell_id is not None and event.get("cell_id") == cell_id:
        return True
    if str(event.get("event_id") or "") in child_event_ids:
        return True
    return session_id is not None and event.get("session_id") == session_id and cell_id is None


def build_diagnostics(
    events: Iterable[Mapping[str, Any]],
    *,
    execution_id: str | None = None,
    session_id: str | None = None,
    cell_id: str | None = None,
    child_event_ids: Iterable[str] = (),
    log_path: Path | None = None,
    limit: int = DEFAULT_EVENT_LIMIT,
) -> dict[str, Any]:
    child_ids = {str(value) for value in child_event_ids}
    relevant = [
        dict(event)
        for event in events
        if _matches_execution(
            event,
            execution_id=execution_id,
            session_id=session_id,
            cell_id=cell_id,
            child_event_ids=child_ids,
        )
    ]
    by_id = {
        str(event["event_id"]): event
        for event in relevant
        if isinstance(event.get("event_id"), str)
    }
    failures = [
        event
        for event in relevant
        if event_kind(event).endswith((".error", ".timeout"))
        or event_kind(event) in {"policy.denied", "verification.failed"}
    ]
    selected: dict[str, dict[str, Any]] = {}

    def include(event: Mapping[str, Any]) -> None:
        identifier = str(event.get("event_id") or f"ordinal-{len(selected)}")
        selected[identifier] = dict(event)

    for failure in failures[-3:]:
        current: Mapping[str, Any] | None = failure
        depth = 0
        while current is not None and depth < 8:
            include(current)
            parent_id = current.get("parent_event_id")
            current = by_id.get(str(parent_id)) if parent_id else None
            depth += 1
    for event in relevant:
        kind = event_kind(event)
        if kind in {
            "action.end",
            "artifact.created",
            "robot.cleanup.window",
            "robot.failure.evidence",
        }:
            include(event)
    if not selected:
        for event in relevant[-limit:]:
            include(event)

    order = {
        str(event.get("event_id") or f"ordinal-{index}"): index
        for index, event in enumerate(relevant)
    }
    excerpt = sorted(selected.values(), key=lambda item: order.get(str(item.get("event_id")), -1))
    excerpt = excerpt[-max(1, min(limit, 50)) :]
    artifacts: list[dict[str, Any]] = []
    seen_artifacts: set[tuple[str, str]] = set()
    for event in excerpt:
        for artifact in _event_artifacts(event):
            key = (str(artifact.get("id") or ""), str(artifact.get("path") or ""))
            if key not in seen_artifacts:
                seen_artifacts.add(key)
                artifacts.append(artifact)

    result: dict[str, Any] = {
        "execution_id": execution_id or cell_id,
        "session_id": session_id,
        "cell_id": cell_id,
        "failure_event_id": None if not failures else failures[-1].get("event_id"),
        "event_excerpt": excerpt,
        "artifacts": artifacts,
    }
    if log_path is not None:
        result["log_ref"] = {
            "kind": "jsonl",
            "media_type": "application/x-ndjson",
            "path": str(log_path.resolve()),
        }
    return {key: value for key, value in result.items() if value not in (None, [], {})}


def diagnostics_for_cell(result: Mapping[str, Any]) -> dict[str, Any]:
    path = daemon_event_log_path()
    events = read_events(path)
    cell_id = str(result.get("cell_id") or "") or None
    session_id = str(result.get("session_id") or "") or None
    if cell_id is not None:
        boundaries = [
            index for index, event in enumerate(events) if event.get("cell_id") == cell_id
        ]
        if boundaries:
            scoped: list[dict[str, Any]] = []
            for event in events[min(boundaries) : max(boundaries) + 1]:
                if session_id is None or event.get("session_id") == session_id:
                    item = dict(event)
                    item.setdefault("execution_id", cell_id)
                    scoped.append(item)
            events = scoped
    return build_diagnostics(
        events,
        execution_id=cell_id,
        session_id=session_id,
        cell_id=cell_id,
        child_event_ids=[str(value) for value in result.get("child_event_ids", [])],
        log_path=path if path.is_file() else None,
    )


def diagnostics_for_rpa(output_dir: Path, run_id: str) -> dict[str, Any]:
    path = output_dir / "adh-rpa-events.jsonl"
    return build_diagnostics(
        read_events(path),
        execution_id=run_id,
        log_path=path if path.is_file() else None,
    )
