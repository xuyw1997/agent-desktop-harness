from __future__ import annotations

import io
import json
import os
import struct

import pytest

from adh.python_runtime.bindings import AdhBindings
from adh.python_runtime.environment import (
    EnvironmentSwitchRejected,
    reject_environment_switch,
    sanitize_environment,
)
from adh.python_runtime.worker import TrustedWorker, WorkerProtocolError, serve
from adh.sdk.models import CellRequest, WorkerCapabilityContext, WorkerCellRequest


def worker() -> TrustedWorker:
    return TrustedWorker(
        adh_version="0.1.10",
        runtime_id="adh-runtime-test",
        session_id="session-test",
        generation=1,
    )


def test_worker_persists_namespace_and_returns_only_emitted_values() -> None:
    current = worker()
    first = current.execute(CellRequest("value = 40\nemit(value + 2)"))
    second = current.execute(CellRequest("value += 1\nemit(value)"))
    assert first["emitted"] == [{"type": "json", "value": 42}]
    assert second["emitted"] == [{"type": "json", "value": 41}]
    assert "last_value" not in first
    assert "last_value" not in second
    assert first["cell_id"] != second["cell_id"]
    assert first["worker_generation"] == second["worker_generation"] == 1
    assert first["status"] == second["status"] == "ok"


def test_emitted_output_is_deduplicated_and_has_a_utf8_byte_budget() -> None:
    current = worker()
    result = current.execute(CellRequest(
        "emit({'same': '值'})\n"
        "emit({'same': '值'})\n"
        "emit('大' * 70000, type='text')\n"
        "emit({'tail': 42})"
    ))
    assert result["status"] == "ok"
    assert result["emitted"] == [
        {"type": "json", "value": {"same": "值"}},
        {"type": "json", "value": {"tail": 42}},
    ]
    assert result["emitted_duplicate_count"] == 1
    assert result["emitted_dropped_count"] == 1
    assert result["emitted_truncated"] is True
    assert result["emitted_bytes"] <= result["emitted_limit_bytes"] == 32 * 1024
    assert result["emitted_original_bytes"] > result["emitted_limit_bytes"]
    assert result["emitted_preview"].startswith("[")
    assert len(json.dumps(result, ensure_ascii=False).encode("utf-8")) < 16 * 1024 * 1024


def test_oversized_emitted_json_is_preserved_as_a_daemon_artifact() -> None:
    class ArtifactCapability:
        completed_action_count = 0
        child_event_ids: list[str] = []

        def __init__(self) -> None:
            self.artifacts: list[dict[str, object]] = []
            self.value: object = None

        def call(self, method: str, params: dict[str, object]) -> dict[str, object]:
            assert method == "artifact.write_worker_json"
            self.value = params["value"]
            artifact = {
                "id": "artifact-emitted",
                "kind": "file",
                "media_type": "application/json",
                "path": r"C:\ADH\artifacts\artifact-emitted.json",
            }
            self.artifacts.append(artifact)
            return {"artifacts": [artifact]}

    capability = ArtifactCapability()
    current = TrustedWorker(
        adh_version="0.1.10",
        runtime_id="adh-runtime-test",
        session_id="session-test",
        generation=1,
        capability=capability,  # type: ignore[arg-type]
    )

    result = current.execute(CellRequest("emit({'tree': '大' * 40000})"))

    assert result["status"] == "ok"
    assert result["emitted"] == []
    assert result["emitted_overflow_artifact_id"] == "artifact-emitted"
    assert result["artifacts"] == capability.artifacts
    assert capability.value == [{"type": "json", "value": {"tree": "大" * 40000}}]


def test_worker_prebinds_adh_and_serializes_failures() -> None:
    current = worker()
    emitted = current.execute(CellRequest("adh.emit({'answer': 42})\n'complete'"))
    failed = current.execute(CellRequest("raise ValueError('bad cell')"))
    assert emitted["emitted"] == [{"type": "json", "value": {"answer": 42}}]
    assert failed["status"] == "error"
    assert failed["error"]["code"] == "cell_execution_failed"
    assert failed["error"]["details"]["exception_type"] == "ValueError"
    assert "ValueError: bad cell" in failed["stderr"]
    recovered = current.execute(CellRequest("emit(42)"))
    assert recovered["status"] == "ok"
    assert recovered["worker_generation"] == failed["worker_generation"]


def test_control_channel_is_not_user_stdout() -> None:
    request = json.dumps(WorkerCellRequest(
        request=CellRequest("import os\nos.write(1, b'user-bytes')\nemit(7)", session_id="session-test"),
        capability=WorkerCapabilityContext(
            session_id="session-test",
            worker_generation=1,
            cell_id="cell-test",
            capability_token="token-test",
        ),
    ).model_dump()).encode()
    reader = io.BytesIO(struct.pack(">I", len(request)) + request)
    writer = io.BytesIO()
    serve(reader, writer, worker())
    framed = writer.getvalue()
    size = struct.unpack(">I", framed[:4])[0]
    result = json.loads(framed[4 : 4 + size])
    assert result["emitted"] == [{"type": "json", "value": 7}]
    assert "last_value" not in result
    assert result["cell_id"] == "cell-test"
    assert len(framed) == size + 4


def test_worker_rejects_partial_and_oversized_frames() -> None:
    with pytest.raises(WorkerProtocolError, match="EOF"):
        serve(io.BytesIO(b"\x00\x00"), io.BytesIO(), worker())
    with pytest.raises(WorkerProtocolError, match="too large"):
        serve(io.BytesIO(struct.pack(">I", 17 * 1024 * 1024)), io.BytesIO(), worker())


def test_environment_is_hermetic_and_switching_is_rejected() -> None:
    sanitized = sanitize_environment(
        {
            "PATH": "untrusted",
            "PYTHONPATH": "C:/outside",
            "PythonHome": "C:/system-python",
            "VIRTUAL_ENV": "C:/venv",
        }
    )
    assert sanitized["PATH"] == "untrusted"
    assert "PYTHONPATH" not in sanitized
    assert "PythonHome" not in sanitized
    assert "VIRTUAL_ENV" not in sanitized
    assert sanitized["PYTHONNOUSERSITE"] == "1"
    with pytest.raises(EnvironmentSwitchRejected):
        reject_environment_switch(python="C:/Python312/python.exe")


def test_unbound_capability_is_explicitly_unavailable() -> None:
    with pytest.raises(RuntimeError, match="no capability channel"):
        AdhBindings().computer.observe(session_id="session-test")


def test_fake_daemon_capability_is_prebound_to_computer() -> None:
    class FakeCapability:
        def call(self, method: str, params: dict[str, object]) -> object:
            assert method == "computer.list_windows"
            assert params == {"app": None, "session_id": "session-test"}
            return []

    current = TrustedWorker(
        adh_version="0.1.10",
        runtime_id="adh-runtime-test",
        session_id="session-test",
        generation=1,
        capability=FakeCapability(),  # type: ignore[arg-type]
    )
    result = current.execute(
        CellRequest("emit(adh.computer.list_windows())")
    )
    assert result["status"] == "ok"
    assert result["emitted"] == [{"type": "json", "value": []}]
