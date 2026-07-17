from __future__ import annotations

import json
import threading
import time
from pathlib import Path

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.python_runtime.cell_compiler import compile_cell
from adh.python_runtime.execution_service import PythonExecutionService
from adh.python_runtime.serializer import serialize_value
from adh.python_runtime.worker_manager import CanonicalEventLog, WorkerManager
from adh.sdk.protocol import VersionIdentity


IDENTITY = VersionIdentity("0.1.0", "runtime-test")


def fake_client() -> WindowsPipeClient:
    generation = {"value": 1}

    def handler(payload: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = json.loads(payload)
        method = request["method"]
        if method in {"session.create", "session.attach"}:
            result = {"session_id": "session-test", "platform": "windows", "worker_generation": generation["value"], "status": "ready", "started_at": "2026-01-01T00:00:00Z"}
        elif method == "session.reset":
            generation["value"] += 1
            result = {"session_id": "session-test", "status": "reset", "worker_generation": generation["value"]}
        elif method == "session.close":
            result = {"session_id": "session-test", "status": "closed"}
        elif method == "computer.list_windows":
            result = []
        else:
            raise AssertionError(method)
        return json.dumps({"id": request["id"], "adh_version": IDENTITY.adh_version, "runtime_id": IDENTITY.runtime_id, "ok": True, "result": result, "error": None}).encode()

    return WindowsPipeClient(FakeTransport(handler), IDENTITY)


def service(tmp_path: Path) -> PythonExecutionService:
    manager = WorkerManager(fake_client, CanonicalEventLog(tmp_path / "events.jsonl"))
    return PythonExecutionService(manager)


def test_compiler_last_expression_span_and_serializer() -> None:
    compiled = compile_cell("value = 40\nvalue + 2")
    assert compiled.last_expression_span == (2, 0, 2, 9)
    assert serialize_value({"path": Path("x"), "items": (1, 2)}) == {"path": "x", "items": [1, 2]}


def test_service_persists_globals_emit_and_lifecycle(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    first = current.run_python(code="value = 40\nemit('hello', type='text')\nvalue + 2", session_id=session["session_id"])
    second = current.run_python(code="value += 1\nvalue", session_id=session["session_id"])
    assert first["last_value"] == 42
    assert first["emitted"] == [{"type": "text", "value": "hello"}]
    assert second["last_value"] == 41
    reset = current.reset_python(session["session_id"])
    assert reset["worker_generation"] == 2
    missing = current.run_python(code="'value' in globals()", session_id=session["session_id"])
    assert missing["last_value"] is False
    assert current.close_session(session["session_id"])["status"] == "closed"


def test_timeout_replaces_worker_and_reports_no_false_success(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    result = current.run_python(code="import time; time.sleep(0.1)", session_id=session["session_id"], timeout_ms=10)
    assert result["status"] == "timeout"
    assert result["error"]["code"] == "timeout"
    assert result["partial_effects"] is False


def test_busy_is_immediate_and_never_queued(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    result: list[dict[str, object]] = []
    thread = threading.Thread(
        target=lambda: result.append(current.run_python(
            code="import time; time.sleep(0.08)",
            session_id=session["session_id"],
        ))
    )
    thread.start()
    time.sleep(0.01)
    try:
        current.run_python(code="42", session_id=session["session_id"])
    except Exception as exception:
        assert getattr(exception, "info").code == "session_busy"
    else:
        raise AssertionError("a concurrent cell must fail immediately")
    thread.join()
    assert result[0]["status"] == "ok"


def test_cell_event_chain_is_redacted_ordered_and_durable(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    result = current.run_python(code="computer.list_windows()", session_id=session["session_id"])
    events = [json.loads(line) for line in (tmp_path / "events.jsonl").read_text(encoding="utf-8").splitlines()]
    kinds = [event["kind"] for event in events]
    assert kinds == ["python.cell.start", "observe.end", "python.cell.end"]
    assert all("computer.list_windows()" not in json.dumps(event) for event in events)
    assert result["child_events_resolved"] is True
    assert result["child_event_ids"] == [events[1]["event_id"]]


def test_output_is_bounded_and_serialization_errors_are_structured(tmp_path: Path) -> None:
    current = service(tmp_path)
    session = current.start_session()
    bounded = current.run_python(code="print('x' * 70000)", session_id=session["session_id"])
    unsupported = current.run_python(code="object()", session_id=session["session_id"])
    assert bounded["stdout_truncated"] is True
    assert len(bounded["stdout"]) == 64 * 1024
    assert unsupported["status"] == "error"
    assert unsupported["error"]["code"] == "serialization_failed"


def test_lifecycle_operations_attach_an_existing_daemon_session(tmp_path: Path) -> None:
    first = service(tmp_path)
    session_id = first.start_session()["session_id"]
    second = service(tmp_path)
    result = second.run_python(code="6 * 7", session_id=session_id)
    assert result["last_value"] == 42
    assert second.reset_python(session_id)["worker_generation"] == 2
    assert second.close_session(session_id)["status"] == "closed"
