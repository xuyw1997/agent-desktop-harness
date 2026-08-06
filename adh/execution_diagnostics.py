from __future__ import annotations

import json
import os
from collections.abc import Iterable, Mapping
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


DEFAULT_EVENT_LIMIT = 8
DEFAULT_READ_LIMIT_BYTES = 8 * 1024 * 1024
PAGED_READ_LIMIT_BYTES = 64 * 1024 * 1024


def daemon_event_log_root() -> Path:
    configured = os.environ.get("ADH_DATA_ROOT")
    if configured:
        return Path(configured).expanduser().resolve() / "logs" / "events"
    local = os.environ.get("LOCALAPPDATA")
    if local:
        return Path(local).resolve() / "ADH" / "logs" / "events"
    return Path.cwd().resolve() / ".adh" / "logs" / "events"


def partitioned_event_log_path(root: Path, at: datetime | None = None) -> Path:
    instant = datetime.now(timezone.utc) if at is None else at.astimezone(timezone.utc)
    return (
        root.resolve()
        / f"{instant.year:04}"
        / f"{instant.month:02}"
        / f"{instant.day:02}"
        / f"events-{instant:%Y%m%d}.jsonl"
    )


def daemon_event_log_path(at: datetime | None = None) -> Path:
    return partitioned_event_log_path(daemon_event_log_root(), at)


def daemon_event_log_paths() -> list[Path]:
    root = daemon_event_log_root()
    if not root.is_dir():
        return []
    return sorted(path.resolve() for path in root.glob("*/*/*/events-*.jsonl") if path.is_file())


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


def read_event_page(
    path: Path,
    *,
    execution_id: str | None = None,
    event_id: str | None = None,
    parent_event_id: str | None = None,
    cursor: int | None = None,
    limit: int = 20,
) -> dict[str, Any]:
    """Read one bounded, chronological page of unchanged canonical events.

    Pages move backwards from the end of the filtered event sequence. Pass the
    returned ``previous_cursor`` to retrieve the next older page.
    """
    resolved = path.expanduser().resolve(strict=True)
    if not resolved.is_file() or resolved.suffix.casefold() != ".jsonl":
        raise ValueError("log path must identify an existing .jsonl file")
    if isinstance(limit, bool) or not 1 <= limit <= 50:
        raise ValueError("limit must be an integer between 1 and 50")
    if cursor is not None and (isinstance(cursor, bool) or cursor < 0):
        raise ValueError("cursor must be a non-negative integer")

    file_size = resolved.stat().st_size
    events = read_events(resolved, max_bytes=PAGED_READ_LIMIT_BYTES)

    def matches(event: Mapping[str, Any]) -> bool:
        if execution_id is not None and not (
            event.get("execution_id") == execution_id
            or event.get("run_id") == execution_id
            or event.get("cell_id") == execution_id
        ):
            return False
        if event_id is not None and event.get("event_id") != event_id:
            return False
        if parent_event_id is not None and event.get("parent_event_id") != parent_event_id:
            return False
        return True

    filtered = [event for event in events if matches(event)]
    end = len(filtered) if cursor is None else min(cursor, len(filtered))
    start = max(0, end - limit)
    return {
        "ok": True,
        "path": str(resolved),
        "filters": {
            "execution_id": execution_id,
            "event_id": event_id,
            "parent_event_id": parent_event_id,
        },
        "events": filtered[start:end],
        "page": {
            "start": start,
            "end": end,
            "total_matches": len(filtered),
            "previous_cursor": start if start > 0 else None,
            "has_older": start > 0,
        },
        "source_truncated": file_size > PAGED_READ_LIMIT_BYTES,
    }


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


def _failure_message(event: Mapping[str, Any]) -> str:
    payload = event.get("payload")
    if not isinstance(payload, Mapping):
        return ""
    message = payload.get("message")
    error = payload.get("error")
    if message is None and isinstance(error, Mapping):
        message = error.get("message")
    return str(message or "").strip()


def _keyword_depth(event: Mapping[str, Any], by_id: Mapping[str, Mapping[str, Any]]) -> int:
    payload = event.get("payload")
    if isinstance(payload, Mapping) and isinstance(payload.get("parent_keywords"), list):
        return len(payload["parent_keywords"])
    depth = 0
    parent_id = event.get("parent_event_id")
    visited: set[str] = set()
    while parent_id:
        identifier = str(parent_id)
        if identifier in visited:
            break
        visited.add(identifier)
        parent = by_id.get(identifier)
        if parent is None:
            break
        depth += 1
        parent_id = parent.get("parent_event_id")
    return depth


def _run_status(events: list[dict[str, Any]]) -> str | None:
    for event in reversed(events):
        if event_kind(event) != "robot.run.summary":
            continue
        payload = event.get("payload")
        if isinstance(payload, Mapping) and payload.get("status") is not None:
            return str(payload["status"]).casefold()
    return None


def build_diagnostics(
    events: Iterable[Mapping[str, Any]],
    *,
    execution_id: str | None = None,
    session_id: str | None = None,
    cell_id: str | None = None,
    child_event_ids: Iterable[str] = (),
    log_path: Path | None = None,
    log_paths: Iterable[Path] = (),
    limit: int = DEFAULT_EVENT_LIMIT,
    prescoped: bool = False,
) -> dict[str, Any]:
    child_ids = {str(value) for value in child_event_ids}
    relevant = [
        dict(event)
        for event in events
        if prescoped
        or _matches_execution(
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
    order = {
        str(event.get("event_id") or f"ordinal-{index}"): index
        for index, event in enumerate(relevant)
    }
    priorities: dict[str, tuple[int, dict[str, Any]]] = {}

    def include(event: Mapping[str, Any], priority: int) -> None:
        identifier = str(event.get("event_id") or f"ordinal-{len(priorities)}")
        previous = priorities.get(identifier)
        if previous is None or previous[0] < priority:
            priorities[identifier] = (priority, dict(event))

    def include_chain(event: Mapping[str, Any], priority: int, max_depth: int = 5) -> None:
        current: Mapping[str, Any] | None = event
        depth = 0
        while current is not None and depth < max_depth:
            include(current, priority - depth)
            parent_id = current.get("parent_event_id")
            current = by_id.get(str(parent_id)) if parent_id else None
            depth += 1

    terminal_failure = None if _run_status(relevant) == "passed" else (
        None if not failures else failures[-1]
    )
    diagnostic_failures: list[dict[str, Any]] = []
    if terminal_failure is not None:
        diagnostic_failures.append(terminal_failure)
        recent = failures[-20:]
        deepest = max(
            recent,
            key=lambda item: (_keyword_depth(item, by_id), order.get(str(item.get("event_id")), -1)),
            default=None,
        )
        if deepest is not None and deepest not in diagnostic_failures:
            diagnostic_failures.append(deepest)
        terminal_message = _failure_message(terminal_failure)
        distinct = next(
            (
                item
                for item in reversed(recent)
                if _failure_message(item)
                and _failure_message(item) != terminal_message
            ),
            None,
        )
        if distinct is not None and distinct not in diagnostic_failures:
            diagnostic_failures.append(distinct)
        last_action_error = next(
            (item for item in reversed(recent) if event_kind(item) == "action.error"),
            None,
        )
        if last_action_error is not None and last_action_error not in diagnostic_failures:
            diagnostic_failures.append(last_action_error)

    for index, failure in enumerate(diagnostic_failures):
        include_chain(failure, 100 - index * 3)

    last_evidence = next(
        (
            event
            for event in reversed(relevant)
            if event_kind(event) == "robot.failure.evidence"
        ),
        None,
    )
    evidence_paths: set[str] = set()
    if last_evidence is not None and terminal_failure is not None:
        include_chain(last_evidence, 94, max_depth=3)
        evidence_paths.update(
            str(item.get("path"))
            for item in _event_artifacts(last_evidence)
            if item.get("path")
        )

    for event in relevant:
        kind = event_kind(event)
        if kind == "artifact.created" and evidence_paths:
            paths = {
                str(item.get("path"))
                for item in _event_artifacts(event)
                if item.get("path")
            }
            if paths & evidence_paths:
                include(event, 88)
        elif kind == "robot.cleanup.window":
            include(event, 70)

    task_end = next(
        (
            event
            for event in reversed(relevant)
            if event_kind(event) == "robot.task.end"
            and isinstance(event.get("payload"), Mapping)
            and event["payload"].get("status") == "FAIL"
        ),
        None,
    )
    if task_end is not None and terminal_failure is not None:
        include(task_end, 92)

    anchor_index = (
        len(relevant) - 1 if terminal_failure is None else order.get(
            str(terminal_failure.get("event_id")), len(relevant) - 1
        )
    )
    latest_observation = next(
        (
            event
            for event in reversed(relevant[: anchor_index + 1])
            if event_kind(event) in {"observe", "observe.desktop"}
        ),
        None,
    )
    if latest_observation is not None:
        include(latest_observation, 82)
    last_completed_action = next(
        (
            event
            for event in reversed(relevant[: anchor_index + 1])
            if event_kind(event) == "action.end"
        ),
        None,
    )
    if last_completed_action is not None:
        include_chain(last_completed_action, 78, max_depth=2)

    if not priorities:
        for event in relevant[-limit:]:
            include(event, 1)

    bounded_limit = max(1, min(limit, 50))
    chosen = sorted(
        priorities.items(),
        key=lambda item: (item[1][0], order.get(item[0], -1)),
        reverse=True,
    )[:bounded_limit]
    excerpt = sorted(
        (item[1][1] for item in chosen),
        key=lambda item: order.get(str(item.get("event_id")), -1),
    )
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
        "failure_event_id": (
            None if terminal_failure is None else terminal_failure.get("event_id")
        ),
        "event_excerpt": excerpt,
        "artifacts": artifacts,
    }
    references = [path.resolve() for path in log_paths]
    if log_path is not None and log_path.resolve() not in references:
        references.append(log_path.resolve())
    if len(references) == 1:
        result["log_ref"] = {
            "kind": "jsonl",
            "media_type": "application/x-ndjson",
            "path": str(references[0]),
        }
    elif references:
        result["log_ref"] = {
            "kind": "jsonl_segments",
            "media_type": "application/x-ndjson",
            "paths": [str(path) for path in references],
        }
    return {key: value for key, value in result.items() if value not in (None, [], {})}


def diagnostics_for_cell(result: Mapping[str, Any]) -> dict[str, Any]:
    cell_id = str(result.get("cell_id") or "") or None
    session_id = str(result.get("session_id") or "") or None
    child_ids = {str(value) for value in result.get("child_event_ids", [])}
    events: list[dict[str, Any]] = []
    matched_paths: list[Path] = []
    found_partition = False
    prescoped = False
    for path in reversed(daemon_event_log_paths()):
        partition = read_events(path)
        has_match = any(
            (cell_id is not None and event.get("cell_id") == cell_id)
            or str(event.get("event_id") or "") in child_ids
            for event in partition
        )
        if has_match:
            found_partition = True
            events[0:0] = partition
            matched_paths.insert(0, path)
            continue
        if found_partition:
            break
    if cell_id is not None and events:
        boundaries = [index for index, event in enumerate(events) if event.get("cell_id") == cell_id]
        if boundaries:
            events = [
                event
                for event in events[min(boundaries) : max(boundaries) + 1]
                if session_id is None or event.get("session_id") == session_id
            ]
            prescoped = True
    return build_diagnostics(
        events,
        execution_id=cell_id,
        session_id=session_id,
        cell_id=cell_id,
        child_event_ids=child_ids,
        log_paths=matched_paths,
        prescoped=prescoped,
    )


def diagnostics_for_rpa(output_dir: Path, run_id: str) -> dict[str, Any]:
    path = output_dir / "adh-rpa-events.jsonl"
    return build_diagnostics(
        read_events(path),
        execution_id=run_id,
        log_path=path if path.is_file() else None,
    )
