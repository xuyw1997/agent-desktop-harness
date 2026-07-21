from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import pytest


pytestmark = pytest.mark.skipif(
    sys.platform != "win32" or os.environ.get("ADH_RUN_WINDOWS_INTEGRATION") != "1",
    reason="requires the installed Windows dev runtime",
)


def adh_path() -> Path:
    return Path(os.environ["LOCALAPPDATA"]) / "ADH Dev" / "adh.exe"


def run_adh(*arguments: str, expected_exit: int = 0) -> Any:
    completed = subprocess.run(
        [str(adh_path()), *arguments, "--json"],
        check=False,
        capture_output=True,
        text=True,
        timeout=45,
    )
    assert completed.returncode == expected_exit, completed.stdout + completed.stderr
    return json.loads(completed.stdout)


def close_if_present(session_id: str) -> None:
    run_adh("python", "session", "close", session_id)


def test_three_cli_processes_reuse_session_worker_generation_and_globals() -> None:
    started = run_adh("python", "session", "start")
    session_id = str(started["session_id"])
    try:
        first = run_adh("python", "--session", session_id, "--code", "stage8_value = 41; emit(stage8_value)")
        middle = run_adh("python", "session", "current")
        second = run_adh("python", "--session", session_id, "--code", "stage8_value += 1; emit(stage8_value)")
        final = run_adh("python", "session", "current")

        assert first["emitted"] == [{"type": "json", "value": 41}]
        assert second["emitted"] == [{"type": "json", "value": 42}]
        assert "last_value" not in first
        assert {first["session_id"], middle["session_id"], second["session_id"], final["session_id"]} == {
            session_id
        }
        assert middle["worker_pid"] == final["worker_pid"] == started["worker_pid"]
        assert middle["worker_generation"] == final["worker_generation"] == started["worker_generation"]
    finally:
        close_if_present(session_id)


def test_reset_replaces_worker_and_ephemeral_does_not_change_current() -> None:
    started = run_adh("python", "session", "start")
    session_id = str(started["session_id"])
    try:
        run_adh("python", "--code", "reset_marker = 'present'")
        ephemeral = run_adh("python", "--ephemeral", "--code", "emit(17 + 25)")
        current = run_adh("python", "session", "current")
        listed = run_adh("python", "session", "list")
        reset = run_adh("python", "session", "reset")
        after_reset = run_adh("python", "session", "current")
        missing = run_adh("python", "--code", "emit('reset_marker' in globals())")

        assert ephemeral["emitted"] == [{"type": "json", "value": 42}]
        assert isinstance(listed, list)
        assert ephemeral["session_id"] != session_id
        assert current["session_id"] == session_id
        assert ephemeral["session_id"] not in {item["session_id"] for item in listed}
        assert reset["worker_generation"] == started["worker_generation"] + 1
        assert after_reset["worker_pid"] != started["worker_pid"]
        assert missing["emitted"] == [{"type": "json", "value": False}]
    finally:
        close_if_present(session_id)


def test_timeout_returns_124_and_recovers_the_current_session() -> None:
    started = run_adh("python", "session", "start")
    session_id = str(started["session_id"])
    try:
        timed_out = run_adh(
            "python",
            "--code",
            "import time; time.sleep(1)",
            "--timeout-ms",
            "20",
            expected_exit=124,
        )
        recovered = run_adh("python", "session", "current")
        healthy = run_adh("python", "--code", "emit(6 * 7)")

        assert timed_out["status"] == "timeout"
        assert timed_out["session_id"] == session_id
        assert recovered["worker_generation"] == started["worker_generation"] + 1
        assert recovered["worker_pid"] != started["worker_pid"]
        assert healthy["emitted"] == [{"type": "json", "value": 42}]
    finally:
        close_if_present(session_id)


def test_second_cell_fails_immediately_instead_of_queueing() -> None:
    started = run_adh("python", "session", "start")
    session_id = str(started["session_id"])
    first = subprocess.Popen(
        [
            str(adh_path()),
            "python",
            "--session",
            session_id,
            "--code",
            "import time; time.sleep(1); emit(42)",
            "--json",
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        time.sleep(0.2)
        before = time.perf_counter()
        busy = run_adh("python", "--session", session_id, "--code", "6 * 7", expected_exit=1)
        busy_elapsed = time.perf_counter() - before
        stdout, stderr = first.communicate(timeout=10)

        assert busy["error"] == "session_busy"
        assert busy_elapsed < 0.8
        assert first.returncode == 0, stdout + stderr
        assert json.loads(stdout)["emitted"] == [{"type": "json", "value": 42}]
    finally:
        if first.poll() is None:
            first.kill()
            first.wait(timeout=5)
        close_if_present(session_id)


def test_warm_native_cli_performance_gate() -> None:
    started = run_adh("python", "session", "start")
    session_id = str(started["session_id"])
    try:
        run_adh("python", "--code", "None")
        samples = []
        for _ in range(12):
            before = time.perf_counter()
            run_adh("python", "--code", "None")
            samples.append((time.perf_counter() - before) * 1_000)
        ordered = sorted(samples)
        p50_ms = ordered[5]
        workflow_ms = sum(samples)

        assert p50_ms < 1_000
        assert workflow_ms < 84_000 / 5
    finally:
        close_if_present(session_id)
