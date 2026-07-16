from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

from .smoke_registry import SmokeCaseDefinition, SmokeRegistry


@dataclass(frozen=True)
class RunnerProbeResult:
    id: str
    ok: bool
    status: str
    duration_ms: int
    stdout: str
    stderr: str
    result: object | None
    error: str | None

    def model_dump(self) -> dict[str, object]:
        return {
            "id": self.id,
            "ok": self.ok,
            "status": self.status,
            "duration_ms": self.duration_ms,
            "stdout": self.stdout,
            "stderr": self.stderr,
            "result": self.result,
            "error": self.error,
        }


class RunnerProbeExecutor:
    def __init__(self, registry: SmokeRegistry):
        self.registry = registry

    def run(self, case: SmokeCaseDefinition) -> RunnerProbeResult:
        started = time.monotonic()
        if case.executor != "runner_probe" or case.fixture != "none" or case.cleanup != "none":
            return self._failure(case, started, "unsupported_stage2_probe_shape")
        if case.id != "S0-02":
            return self._failure(case, started, "stage2_runner_probe_only_supports_s0_02")
        try:
            adh = self._installed_adh()
            timeout = _timeout_seconds(case.timeout)
            doctor = _run_json([str(adh), "dev", "doctor", "--json"], timeout)
            version = _run_json([str(adh), "--version"], timeout)
            environment = dict(os.environ)
            environment.update(
                {
                    "ADH_SMOKE_DOCTOR_REPORT": json.dumps(doctor, ensure_ascii=False),
                    "ADH_SMOKE_CLI_VERSION": str(version["adh_version"]),
                    "ADH_SMOKE_RUNTIME_ID": str(doctor["install"]["runtime_id"]),
                }
            )
            script = self.registry.root / case.script
            completed = subprocess.run(
                [sys.executable, str(script)],
                cwd=self.registry.root,
                env=environment,
                capture_output=True,
                text=True,
                timeout=timeout,
                check=False,
            )
            result = _last_json_line(completed.stdout)
            return RunnerProbeResult(
                id=case.id,
                ok=completed.returncode == 0,
                status="passed" if completed.returncode == 0 else "failed",
                duration_ms=int((time.monotonic() - started) * 1000),
                stdout=completed.stdout,
                stderr=completed.stderr,
                result=result,
                error=None if completed.returncode == 0 else f"script_exit_{completed.returncode}",
            )
        except (OSError, KeyError, ValueError, subprocess.TimeoutExpired) as exc:
            return self._failure(case, started, f"{type(exc).__name__}: {exc}")

    def _installed_adh(self) -> Path:
        local_app_data = os.environ.get("LOCALAPPDATA")
        if not local_app_data:
            raise OSError("LOCALAPPDATA is not set")
        executable = Path(local_app_data) / "ADH Dev" / "adh.exe"
        if not executable.is_file():
            raise OSError(f"Stage 2 native CLI is not installed at {executable}")
        return executable

    @staticmethod
    def _failure(
        case: SmokeCaseDefinition, started: float, error: str
    ) -> RunnerProbeResult:
        return RunnerProbeResult(
            id=case.id,
            ok=False,
            status="failed",
            duration_ms=int((time.monotonic() - started) * 1000),
            stdout="",
            stderr="",
            result=None,
            error=error,
        )


def _run_json(command: list[str], timeout: float) -> dict[str, object]:
    completed = subprocess.run(
        command, capture_output=True, text=True, timeout=timeout, check=False
    )
    if completed.returncode != 0:
        raise OSError(f"{' '.join(command)} failed: {completed.stderr or completed.stdout}")
    value = json.loads(completed.stdout)
    if not isinstance(value, dict):
        raise ValueError("native command did not return a JSON object")
    return value


def _timeout_seconds(value: str) -> float:
    if value.endswith("ms"):
        return int(value[:-2]) / 1000
    if value.endswith("s"):
        return float(value[:-1])
    if value.endswith("m"):
        return float(value[:-1]) * 60
    raise ValueError(f"unsupported timeout {value}")


def _last_json_line(stdout: str) -> object | None:
    lines = [line for line in stdout.splitlines() if line.strip()]
    return json.loads(lines[-1]) if lines else None


__all__ = ["RunnerProbeExecutor", "RunnerProbeResult"]
