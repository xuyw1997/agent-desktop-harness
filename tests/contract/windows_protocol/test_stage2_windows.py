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
from adh.smoke_runner import RunnerProbeExecutor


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
