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
        if case.id not in {"S0-01", "S0-02"}:
            return self._failure(case, started, "unsupported_runner_probe")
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
            if case.id == "S0-01":
                environment["ADH_SMOKE_COMPONENT_IDENTITIES"] = json.dumps(
                    self._component_identities(adh, doctor, version, timeout),
                    ensure_ascii=False,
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

    @staticmethod
    def _component_identities(
        adh: Path,
        doctor: dict[str, object],
        version: dict[str, object],
        timeout: float,
    ) -> dict[str, object]:
        install = doctor["install"]
        if not isinstance(install, dict):
            raise ValueError("DoctorReport install must be an object")
        root = Path(str(install["install_root"]))
        manifest_path = root / ("runtime-manifest.json" if (root / "runtime-manifest.json").is_file() else "runtime-manifest.dev.json")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        daemon = _run_json([str(adh), "dev", "status", "--json"], timeout)
        driver = _run_json([str(adh), "dev", "windows", "driver-status", "--json"], timeout)
        worker = _run_json([str(root / "adh-python-worker.exe"), "--identity"], timeout)
        fallback_runtime = str(install["runtime_id"])
        return {
            "cli": {"adh_version": str(version["adh_version"]), "runtime_id": str(version.get("runtime_id", fallback_runtime))},
            "daemon": {"adh_version": str(daemon["adh_version"]), "runtime_id": str(daemon["runtime_id"])},
            "driver": {"adh_version": str(driver["adh_version"]), "runtime_id": str(driver["runtime_id"])},
            "worker": {"adh_version": str(worker["adh_version"]), "runtime_id": str(worker["runtime_id"])},
            "manifest": {"adh_version": str(manifest["adh_version"]), "runtime_id": str(manifest["runtime_id"])},
        }

    def _installed_adh(self) -> Path:
        if install_root := os.environ.get("ADH_INSTALL_ROOT"):
            executable = Path(install_root) / "adh.exe"
            if executable.is_file():
                return executable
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


def _smoke_cell_source(
    source: str,
    environment: dict[str, str],
    filename: str,
) -> str:
    """Set case-scoped values inside the already-running trusted worker."""
    values = {str(name): str(value) for name, value in environment.items()}
    return (
        "import os as _adh_smoke_os\n"
        f"_adh_smoke_os.environ.update({values!r})\n"
        f"exec(compile({source!r}, {filename!r}, 'exec'), globals(), globals())\n"
    )


def _smoke_data_root() -> Path:
    configured = os.environ.get("ADH_DATA_ROOT")
    if configured:
        return Path(configured)
    return Path(os.environ.get("LOCALAPPDATA", str(Path.cwd()))) / "ADH"


def _child_event_diagnostics(
    result: dict[str, object],
    event_log: Path,
) -> dict[str, object]:
    child_event_ids = [str(value) for value in result.get("child_event_ids", [])]
    events_by_id: dict[str, dict[str, object]] = {}
    if event_log.is_file():
        for line in event_log.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            event = json.loads(line)
            if isinstance(event, dict) and isinstance(event.get("event_id"), str):
                events_by_id[str(event["event_id"])] = event
    resolved = [events_by_id.get(event_id) for event_id in child_event_ids]
    action_methods = [
        str(event.get("method", "")).removeprefix("computer.")
        for event in resolved
        if event is not None
        and event.get("event") == "python.child.end"
        and event.get("is_action") is True
        and event.get("ok") is True
    ]
    return {
        "child_event_ids": child_event_ids,
        "child_action_methods": action_methods,
        "child_events_resolved": bool(child_event_ids)
        and all(event is not None for event in resolved),
    }


class _RecordingExecutionService:
    """Record the raw MCP CellResult before its agent-facing projection."""

    def __init__(self, service: object):
        self._service = service
        self.last_run_result: dict[str, object] | None = None

    def __getattr__(self, name: str) -> object:
        return getattr(self._service, name)

    def run_python(self, **kwargs: object) -> dict[str, object]:
        result = self._service.run_python(**kwargs)
        self.last_run_result = result
        return result


def _start_app_id(pattern: str) -> str:
    command = (
        f"(Get-StartApps | Where-Object {{ $_.AppID -match '{pattern}' }} "
        "| Select-Object -First 1).AppID"
    )
    completed = subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command", command],
        capture_output=True,
        text=True,
        timeout=15,
        check=False,
    )
    value = completed.stdout.strip()
    if completed.returncode != 0 or not value:
        raise OSError(f"Get-StartApps did not resolve {pattern}: {completed.stderr}")
    return value


def _wait_for_fixture_window(
    computer: object,
    app: str,
    before_ids: set[object],
    launched_windows: list[object],
    title_contains: str | None,
) -> object:
    for window in launched_windows:
        if getattr(window, "id") not in before_ids:
            return window
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        windows = computer.list_windows(app)
        if title_contains is not None:
            titled = [
                window
                for window in windows
                if title_contains.casefold() in (window.title or "").casefold()
            ]
            if titled:
                return titled[0]
        new = [window for window in windows if window.id not in before_ids]
        if new:
            return new[0]
        time.sleep(0.1)
    raise OSError(f"{app} did not expose a new fixture window")


__all__ = ["RunnerProbeExecutor", "RunnerProbeResult"]


class CanonicalSmokeExecutor:
    """Executes canonical runner probes, trusted cells, and adapter parity cases."""

    def __init__(self, registry: SmokeRegistry):
        self.registry = registry
        self.probes = RunnerProbeExecutor(registry)

    def run(self, case: SmokeCaseDefinition) -> RunnerProbeResult:
        if case.executor == "runner_probe":
            return self.probes.run(case)
        started = time.monotonic()
        if case.executor not in {"python_cell", "adapter_parity"}:
            return RunnerProbeExecutor._failure(case, started, "unsupported_executor")
        from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
        from adh.ipc.windows_locator import resolve_dev_endpoint
        from adh.python_runtime import PythonExecutionService
        from adh.sdk.computer import Computer
        from adh.sdk.errors import ADHError

        service = PythonExecutionService()
        session_id: str | None = None
        fixture_window = None
        fixture_file: Path | None = None
        computer = None
        try:
            session = service.start_session(entry_adapter="cli")
            session_id = str(session["session_id"])
            endpoint = resolve_dev_endpoint()
            computer = Computer(
                WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity),
                session_id,
            )
            fixture_environment, fixture_app = self._fixture(case)
            fixture_environment.update(
                {
                    "ADH_DATA_ROOT": str(_smoke_data_root()),
                    "ADH_SMOKE_RUN_ID": f"{case.id}-{int(time.time())}",
                }
            )
            if fixture_app is not None:
                before_ids = {window.id for window in computer.list_windows(fixture_app)}
                if fixture_app == "Calculator":
                    launched = computer.launch_app(
                        aumid=_start_app_id("WindowsCalculator"), wait_for_window=10
                    )
                else:
                    executable = (
                        str(Path(os.environ["WINDIR"]) / "System32" / "notepad.exe")
                        if fixture_app == "Notepad"
                        else fixture_app
                    )
                    arguments = None
                    if fixture_app == "Notepad":
                        fixture_file = Path(fixture_environment["ADH_DATA_ROOT"]) / "smoke" / (
                            fixture_environment["ADH_SMOKE_RUN_ID"] + "-notepad.txt"
                        )
                        fixture_file.parent.mkdir(parents=True, exist_ok=True)
                        fixture_file.write_text("", encoding="utf-8")
                        arguments = [str(fixture_file)]
                    launched = computer.launch_app(
                        executable, args=arguments, wait_for_window=10
                    )
                fixture_window = _wait_for_fixture_window(
                    computer,
                    fixture_app,
                    before_ids,
                    list(launched.windows),
                    fixture_file.stem if fixture_file is not None else None,
                )
                fixture_environment["ADH_SMOKE_APP"] = fixture_app
                fixture_environment["ADH_SMOKE_WINDOW_ID"] = str(fixture_window.id)
            timeout_ms = max(1, int(_timeout_seconds(case.timeout) * 1000))
            if case.executor == "python_cell":
                script = self.registry.root / case.script
                result = service.run_python(
                    code=_smoke_cell_source(
                        script.read_text(encoding="utf-8"),
                        fixture_environment,
                        str(script),
                    ),
                    session_id=session_id,
                    timeout_ms=timeout_ms,
                    entry_adapter="cli",
                )
            else:
                result = self._adapter_parity(
                    service,
                    session_id,
                    self.registry.root / case.script,
                    timeout_ms,
                    fixture_environment,
                )
            ok = result.get("status") == "ok"
            return RunnerProbeResult(
                id=case.id,
                ok=ok,
                status="passed" if ok else "failed",
                duration_ms=int((time.monotonic() - started) * 1000),
                stdout=str(result.get("stdout", "")),
                stderr=str(result.get("stderr", "")),
                result=result,
                error=None if ok else str((result.get("error") or {}).get("code", "cell_failed")),
            )
        except (ADHError, OSError, KeyError, TypeError, ValueError, subprocess.TimeoutExpired) as exc:
            return RunnerProbeExecutor._failure(case, started, f"{type(exc).__name__}: {exc}")
        finally:
            if computer is not None and fixture_window is not None:
                try:
                    if fixture_file is not None:
                        computer.press_key(
                            fixture_window,
                            key="Control_L+s",
                            delivery="foreground",
                            verify="none",
                        )
                    computer.press_key(
                        fixture_window,
                        key="Alt+F4",
                        delivery="foreground",
                        verify="none",
                    )
                except BaseException:
                    pass
            if fixture_file is not None:
                try:
                    fixture_file.unlink(missing_ok=True)
                except OSError:
                    pass
            if session_id is not None:
                try:
                    service.close_session(session_id)
                except BaseException:
                    pass

    def _fixture(self, case: SmokeCaseDefinition) -> tuple[dict[str, str], str | None]:
        definition = self.registry.fixtures[case.fixture]
        environment = {str(key): str(value) for key, value in definition.get("environment", {}).items()}
        platform_value = definition.get("windows") or {}
        return environment, platform_value.get("app")

    def _adapter_parity(
        self,
        service: object,
        cli_session_id: str,
        comparator: Path,
        timeout_ms: int,
        fixture_environment: dict[str, str],
    ) -> dict[str, object]:
        from adh.mcp.server import MCPExecutionServer

        action_source = '''\nimport os\nwindow = computer.get_window(window=os.environ["ADH_SMOKE_WINDOW_ID"])\nstate = computer.observe(window, include_tree=True, include_screenshot=False)\neditable = max(\n    (element for element in state.elements if element.role.lower() in {"document", "textbox", "text_area", "text_field"} and "enabled" in element.states and element.bounds is not None),\n    key=lambda element: element.bounds.width * element.bounds.height,\n)\ntarget = state.element(editable.element_index)\ncomputer.click(window, element=target)\ncomputer.type_text(window, "ADH parity", element=target)\n"parity"\n'''
        source = _smoke_cell_source(
            action_source,
            fixture_environment,
            "<adh-smoke-adapter-parity>",
        )
        cli = service.run_python(
            code=source,
            session_id=cli_session_id,
            timeout_ms=timeout_ms,
            entry_adapter="cli",
        )
        event_log = (
            Path(fixture_environment["ADH_DATA_ROOT"])
            / "logs"
            / "events-stage2.jsonl"
        )
        cli.update(_child_event_diagnostics(cli, event_log))
        recording_service = _RecordingExecutionService(service)
        mcp_server = MCPExecutionServer(recording_service)
        mcp_call = mcp_server.call_tool(
            "run_python", {"code": source, "timeout_ms": timeout_ms}
        )
        mcp_text = next(
            item["text"]
            for item in mcp_call["content"]
            if item.get("type") == "text"
        )
        mcp = json.loads(mcp_text)
        if recording_service.last_run_result is None:
            raise ValueError("MCP run_python did not produce a raw CellResult")
        mcp_event_diagnostics = _child_event_diagnostics(
            recording_service.last_run_result,
            event_log,
        )
        validation_environment = {
            **fixture_environment,
            "ADH_SMOKE_CLI_RESULT": json.dumps(cli, ensure_ascii=False),
            "ADH_SMOKE_MCP_RESULT": json.dumps(mcp, ensure_ascii=False),
            "ADH_SMOKE_MCP_EVENT_DIAGNOSTICS": json.dumps(
                mcp_event_diagnostics, ensure_ascii=False
            ),
            "ADH_SMOKE_EXPECTED_ACTION_METHODS": json.dumps(["click", "type_text"]),
        }
        validation = service.run_python(
            code=_smoke_cell_source(
                comparator.read_text(encoding="utf-8"),
                validation_environment,
                str(comparator),
            ),
            session_id=cli_session_id,
            timeout_ms=timeout_ms,
            entry_adapter="cli",
        )
        if validation["status"] != "ok":
            return validation
        result = dict(cli)
        result["parity_validated"] = True
        result["parity_summary"] = validation["stdout"]
        result["mcp_result"] = mcp
        return result


__all__ = ["CanonicalSmokeExecutor", "RunnerProbeExecutor", "RunnerProbeResult"]
