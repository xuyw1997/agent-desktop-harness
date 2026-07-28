from __future__ import annotations

import json
import struct
import subprocess
from pathlib import Path
from types import SimpleNamespace

import pytest

from adh.ipc.windows_client import NamedPipeTransport
from adh.ipc.windows_locator import dev_pipe_name, pipe_name
from adh.platforms.windows import WindowsBackend
from adh.smoke_registry import SmokeRegistry
from adh.smoke_runner import (
    CanonicalSmokeExecutor,
    RunnerProbeExecutor,
    _child_event_diagnostics,
    _smoke_cell_source,
    _smoke_data_root,
)


def test_dev_pipe_identity_contains_sid_and_terminal_session() -> None:
    first = dev_pipe_name("S-1-5-21-100", 1)
    second = dev_pipe_name("S-1-5-21-100", 2)
    assert first == r"\\.\pipe\adh-dev-session-S-1-5-21-100-1"
    assert first != second
    with pytest.raises(ValueError):
        dev_pipe_name("not-a-sid", 1)


def test_release_pipe_identity_is_distinct_from_dev() -> None:
    release = pipe_name("S-1-5-21-100", 1, development=False)
    assert release == r"\\.\pipe\adh-session-S-1-5-21-100-1"
    assert release != dev_pipe_name("S-1-5-21-100", 1)


def test_named_pipe_transport_uses_length_prefixed_framing(monkeypatch: pytest.MonkeyPatch) -> None:
    transport = NamedPipeTransport(r"\\.\pipe\adh-dev-session-S-1-5-21-100-1")
    written: list[bytes] = []
    reads = iter([struct.pack(">I", 2), b"{}"])
    monkeypatch.setattr(transport, "_open", lambda timeout_ms: 123)
    monkeypatch.setattr(transport, "_write_all", lambda handle, payload: written.append(payload))
    monkeypatch.setattr(transport, "_read_exact", lambda handle, size: next(reads))
    monkeypatch.setattr(transport, "_close", lambda handle: None)
    assert transport.exchange(b'{"id":"x"}', 1000) == b"{}"
    assert written == [struct.pack(">I", len(b'{"id":"x"}')) + b'{"id":"x"}']


def test_windows_backend_projects_real_protocol_methods() -> None:
    class FakeClient:
        def request(self, method: str):
            if method == "daemon.status":
                return {"pid": 123}
            if method == "driver.status":
                return {"pid": 456, "ready": True}
            raise AssertionError(method)

    backend = WindowsBackend(FakeClient())  # type: ignore[arg-type]
    assert backend.status() == {"pid": 123}
    assert backend.driver_status()["ready"] is True


def test_runner_probe_executes_canonical_s0_02(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    registry = SmokeRegistry.load()
    case = registry.get("S0-02")
    executor = RunnerProbeExecutor(registry)
    doctor = {
        "adh_version": "0.1.0",
        "platform": "windows",
        "install": {"runtime_id": "runtime-a"},
        "platform_details": {
            "ipc": {"reachable": True},
            "runtime": {"daemon_pid": 123, "driver_pid": 456, "arch": "x64"},
        },
    }
    monkeypatch.setattr(executor, "_installed_adh", lambda: Path("adh.exe"))

    def fake_run_json(command: list[str], timeout: float) -> dict[str, object]:
        del timeout
        return {"adh_version": "0.1.0"} if "--version" in command else doctor

    monkeypatch.setattr("adh.smoke_runner._run_json", fake_run_json)

    def fake_run(*args, **kwargs):
        environment = kwargs["env"]
        assert json.loads(environment["ADH_SMOKE_DOCTOR_REPORT"]) == doctor
        assert environment["ADH_SMOKE_CLI_VERSION"] == "0.1.0"
        assert environment["ADH_SMOKE_RUNTIME_ID"] == "runtime-a"
        return SimpleNamespace(
            returncode=0,
            stdout='{"daemon_pid": 123, "driver_pid": 456}\n',
            stderr="",
        )

    monkeypatch.setattr(subprocess, "run", fake_run)
    result = executor.run(case)
    assert result.ok is True
    assert result.status == "passed"
    assert result.result == {"daemon_pid": 123, "driver_pid": 456}


def test_runner_probe_rejects_non_runner_case_without_running() -> None:
    registry = SmokeRegistry.load()
    result = RunnerProbeExecutor(registry).run(registry.get("S1-01"))
    assert result.ok is False
    assert result.error == "unsupported_stage2_probe_shape"


def test_smoke_cell_sets_case_environment_inside_existing_worker(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("ADH_SMOKE_APP", "stale-parent-value")
    namespace: dict[str, object] = {}
    source = _smoke_cell_source(
        "import os\nobserved = (os.environ['ADH_SMOKE_APP'], os.environ['ADH_SMOKE_WINDOW_ID'])",
        {"ADH_SMOKE_APP": "Notepad", "ADH_SMOKE_WINDOW_ID": "window-123"},
        "S1-01.py",
    )
    exec(source, namespace)
    assert namespace["observed"] == ("Notepad", "window-123")


def test_smoke_data_root_preserves_gate_override(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    gate_root = tmp_path / "remote-gate-data"
    monkeypatch.setenv("ADH_DATA_ROOT", str(gate_root))
    assert _smoke_data_root() == gate_root


def test_adapter_parity_injects_fixture_and_result_environment(
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    calls: list[dict[str, object]] = []
    cli_result = {
        "status": "ok",
        "stdout": "cli",
        "completed_action_count": 2,
        "child_event_ids": ["evt-cli-click", "evt-cli-type"],
    }
    mcp_result = {
        "status": "ok",
        "stdout": "mcp",
        "completed_action_count": 2,
        "child_event_ids": ["evt-mcp-click", "evt-mcp-type"],
    }
    event_log = tmp_path / "logs" / "events-stage2.jsonl"
    event_log.parent.mkdir()
    event_log.write_text(
        "\n".join(
            json.dumps(
                {
                    "event_id": event_id,
                    "event": "python.child.end",
                    "method": method,
                    "is_action": True,
                    "ok": True,
                }
            )
            for event_id, method in (
                ("evt-cli-click", "computer.click"),
                ("evt-cli-type", "computer.type_text"),
                ("evt-mcp-click", "computer.click"),
                ("evt-mcp-type", "computer.type_text"),
            )
        )
        + "\n",
        encoding="utf-8",
    )

    class FakeService:
        def run_python(self, **kwargs):
            calls.append(kwargs)
            if len(calls) == 1:
                return cli_result
            if len(calls) == 2:
                return mcp_result
            return {"status": "ok", "stdout": "validated"}

    class FakeMCPExecutionServer:
        def __init__(self, service):
            self.service = service

        def call_tool(self, name, arguments):
            assert name == "run_python"
            assert "window-123" in arguments["code"]
            raw = self.service.run_python(
                code=arguments["code"],
                timeout_ms=arguments["timeout_ms"],
                entry_adapter="mcp",
            )
            return {
                "content": [
                    {
                        "type": "text",
                        "text": json.dumps(
                            {
                                "status": raw["status"],
                                "completed_action_count": raw["completed_action_count"],
                            }
                        ),
                    }
                ]
            }

    monkeypatch.setattr("adh.mcp.server.MCPExecutionServer", FakeMCPExecutionServer)
    comparator = tmp_path / "S1-07.py"
    comparator.write_text(
        "import os\nassert os.environ['ADH_SMOKE_CLI_RESULT']",
        encoding="utf-8",
    )
    result = CanonicalSmokeExecutor(SmokeRegistry.load())._adapter_parity(
        FakeService(),
        "session-1",
        comparator,
        30_000,
        {
            "ADH_SMOKE_WINDOW_ID": "window-123",
            "ADH_DATA_ROOT": str(tmp_path),
        },
    )

    assert result["parity_validated"] is True
    assert "window-123" in str(calls[0]["code"])
    assert "ADH_SMOKE_CLI_RESULT" in str(calls[2]["code"])
    assert "ADH_SMOKE_MCP_RESULT" in str(calls[2]["code"])
    assert "ADH_SMOKE_MCP_EVENT_DIAGNOSTICS" in str(calls[2]["code"])


def test_child_event_diagnostics_resolves_only_successful_actions(tmp_path: Path) -> None:
    event_log = tmp_path / "events-stage2.jsonl"
    event_log.write_text(
        "\n".join(
            (
                json.dumps({"event_id": "evt-observe", "event": "python.child.end", "method": "computer.observe", "is_action": False, "ok": True}),
                json.dumps({"event_id": "evt-click", "event": "python.child.end", "method": "computer.click", "is_action": True, "ok": True}),
                json.dumps({"event_id": "evt-type", "event": "python.child.end", "method": "computer.type_text", "is_action": True, "ok": True}),
            )
        )
        + "\n",
        encoding="utf-8",
    )
    diagnostics = _child_event_diagnostics(
        {"child_event_ids": ["evt-observe", "evt-click", "evt-type"]},
        event_log,
    )
    assert diagnostics["child_action_methods"] == ["click", "type_text"]
    assert diagnostics["child_events_resolved"] is True
