from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

from ..macos_app import MacOSAppRuntime
from ..models import ActionResult, ElementRecord, Observation, Platform, WindowSummary
from ..session import SessionStore, wait_for


class MacOSBackend:
    public_mcp_tools = [
        "launch_app",
        "focus_window",
        "observe",
        "click",
        "type_text",
        "press_key",
    ]

    def __init__(self, store: SessionStore | None = None):
        self.store = store or SessionStore()
        self.runtime = MacOSAppRuntime()
        self.smoke_runner_path: Path | None = None

    def doctor(self) -> dict[str, Any]:
        native = self._run_native("doctor", {})
        permissions = native.get("permissions", {})
        ready = bool(permissions.get("accessibility", {}).get("runtime_preflight"))
        issues: list[str] = []
        if not ready:
            issues.append("accessibility_not_granted_to_current_runner")
        return {
            "platform": "macos",
            "mode": "dev",
            "app_identity": {
                **native.get(
                    "app_identity",
                    {
                        "bundle_id": "dev.adh.agent.dev",
                        "display_name": "ADH Dev",
                        "bundle_path": str(self.runtime.app_path),
                        "stable_install_location": False,
                        "code_signature": {"signed": False},
                    },
                )
            },
            "runtime": {
                "python": self._python_version(),
                "macos_version": os.uname().release,
                "arch": os.uname().machine,
                "dev_data_directory": str(self.store.root.resolve()),
                **native.get("runtime", {}),
            },
            "permissions": permissions,
            "ipc": native.get(
                "ipc",
                {
                    "socket_path": str(self.runtime.socket_path),
                    "reachable": False,
                    "protocol_version": "dev-socket-1",
                },
            ),
            "capture": native.get("capture", {"last_probe": "unknown"}),
            "accessibility": native.get("accessibility", {"last_probe": "unknown"}),
            "ready": ready,
            "issues": issues,
            "next_action": "none" if ready else "adh dev grant",
        }

    def _python_version(self) -> str:
        return ".".join(str(part) for part in sys.version_info[:3])

    def launch(self, app: str) -> dict[str, Any]:
        result = self._run_native("launch", {"app": app})
        wait_for(lambda: len(self.list_windows(app)) > 0, timeout_s=5)
        windows = self.list_windows(app)
        return {"ok": result.get("ok", False), "app": app, "windows": [w.model_dump() for w in windows]}

    def list_windows(self, app: str | None = None) -> list[WindowSummary]:
        result = self._run_native("list-windows", {"app": app} if app else {})
        return [WindowSummary.model_validate(item) for item in result.get("windows", [])]

    def focus(self, app: str | None = None, window_id: str | None = None) -> dict[str, Any]:
        return self._run_native("focus", {"app": app, "window_id": window_id})

    def observe(self, app: str, max_lines: int = 80) -> Observation:
        snapshot_id = self.store.next_snapshot_id()
        snap_dir = self.store.snapshot_dir(snapshot_id)
        screenshot_path = snap_dir / "screenshot.png"
        result = self._run_native("observe", {"app": app, "screenshot": str(screenshot_path)})
        if result.get("ok") is not True:
            return self._failed_observation(app, snapshot_id, result)
        elements = [ElementRecord.model_validate(item) for item in result.get("elements", [])]
        window = None
        if result.get("window"):
            window = WindowSummary.model_validate(result["window"])
        header = []
        if result.get("pid"):
            header.append(f"App={app} (pid {result['pid']})")
        if window:
            header.append(f'Window: "{window.title}", App: {window.app}.')
        full_lines = header + [element.tree_line() for element in elements]
        diagnostics = result.get("diagnostics", {})
        if not full_lines and diagnostics.get("error") == "policy_denied":
            message = diagnostics.get("message") or f'policy_denied: "{app}" is blocked by the default sensitive app policy.'
            full_lines = [message]

        truncated = len(full_lines) > max_lines
        returned = full_lines[:max_lines]
        if truncated:
            returned.extend(
                [
                    "[truncated]",
                    f"raw_nodes={result.get('raw_node_count', len(elements))} "
                    f"rendered_lines={len(full_lines)} returned_lines={max_lines}",
                    f"Full searchable tree: {snap_dir / 'tree.txt'}",
                    f"Element JSONL: {snap_dir / 'elements.jsonl'}",
                ]
            )

        observation = Observation(
            session_id=self.store.session_id,
            snapshot_id=snapshot_id,
            platform=Platform.MACOS,
            app=app,
            pid=result.get("pid"),
            window=window,
            elements=elements,
            tree_lines=returned,
            full_tree_lines=full_lines,
            raw_node_count=result.get("raw_node_count", len(elements)),
            truncated=truncated,
            returned_line_count=len(returned),
            artifacts={"screenshot": str(screenshot_path.resolve())},
            diagnostics=diagnostics,
        )
        return self.store.save_observation(observation)

    def _failed_observation(self, app: str, snapshot_id: str, result: dict[str, Any]) -> Observation:
        diagnostics = result.get("diagnostics", {})
        error = result.get("error") or diagnostics.get("error") or "native_observe_failed"
        message = diagnostics.get("message") or result.get("message") or f"observe_failed: {error}"
        self.store.write_event(
            "error",
            "observe",
            {"app": app},
            {"ok": False, "error": error, "native": result},
            safety=result.get("safety", {}),
        )
        return Observation(
            session_id=self.store.session_id,
            snapshot_id=snapshot_id,
            platform=Platform.MACOS,
            app=app,
            tree_lines=[message],
            full_tree_lines=[message],
            raw_node_count=0,
            returned_line_count=1,
            diagnostics={**diagnostics, "error": error},
        )

    def click(self, element_index: int, snapshot_id: str | None = None, app: str | None = None) -> ActionResult:
        snapshot_id = snapshot_id or self.store.latest_snapshot_for(app)
        if not snapshot_id:
            return self._error("click", "missing_snapshot", "observe", None, element_index)
        observation = self.store.load_observation(snapshot_id)
        latest = self.store.latest_snapshot_for(observation.app)
        if snapshot_id != latest:
            return self._error("click", "stale_snapshot", "observe", snapshot_id, element_index)
        element = self.store.find_element(snapshot_id, element_index)
        if not element:
            return self._error("click", "unknown_element_index", "observe", snapshot_id, element_index)

        result = self._run_native(
            "click",
            {"app": observation.app, "element": element.model_dump(mode="json")},
        )
        ok = bool(result.get("ok"))
        action_path = result.get("action_path") if ok else None
        error = result.get("error") if not ok else None
        event_id = self.store.write_event(
            "action",
            "click",
            {"snapshot_id": snapshot_id, "element_index": element_index},
            {
                "ok": ok,
                "effect": result.get("effect"),
                "error": error,
                "verified": False,
            },
            resolved={
                "snapshot_id": snapshot_id,
                "element_index": element_index,
                "role": element.role,
                "name": element.name,
                "bounds": element.bounds.model_dump() if element.bounds else None,
                "selector_summary": f"role={element.role} name={element.name} path={element.path}",
            },
            dispatch={
                "platform": "macos",
                "action_path": action_path,
                "fallback_used": result.get("fallback_used", False),
            },
            safety=result.get("safety", {}),
        )
        return ActionResult(
            ok=ok,
            event_id=event_id,
            tool="click",
            snapshot_id=snapshot_id,
            element_index=element_index,
            action_path=action_path,
            effect=result.get("effect") if ok else None,
            error=error,
            details=result,
        )

    def type_text(self, text: str, app: str | None = None) -> ActionResult:
        result = self._run_native("type-text", {"text": text, "app": app})
        ok = bool(result.get("ok"))
        event_id = self.store.write_event(
            "action",
            "type_text",
            {"text_length": len(text), "app": app},
            {
                "ok": ok,
                "effect": result.get("effect"),
                "error": result.get("error") if not ok else None,
                "verified": False,
            },
            dispatch={"platform": "macos", "action_path": result.get("action_path")},
            safety=result.get("safety", {}),
        )
        return ActionResult(
            ok=ok,
            event_id=event_id,
            tool="type_text",
            action_path=result.get("action_path"),
            effect=result.get("effect") if ok else None,
            error=result.get("error") if not ok else None,
            details=result,
        )

    def press_key(self, key: str, app: str | None = None) -> ActionResult:
        result = self._run_native("press-key", {"key": key, "app": app})
        ok = bool(result.get("ok"))
        event_id = self.store.write_event(
            "action",
            "press_key",
            {"key": key, "app": app},
            {
                "ok": ok,
                "effect": result.get("effect"),
                "error": result.get("error") if not ok else None,
                "verified": False,
            },
            dispatch={
                "platform": "macos",
                "action_path": result.get("action_path"),
                "normalized_key_sequence": result.get("normalized_key_sequence"),
                "platform_key_sequence": result.get("platform_key_sequence"),
            },
            safety=result.get("safety", {}),
        )
        return ActionResult(
            ok=ok,
            event_id=event_id,
            tool="press_key",
            action_path=result.get("action_path"),
            effect=result.get("effect") if ok else None,
            error=result.get("error") if not ok else None,
            details=result,
        )

    def mcp_self_test(self, app: str) -> dict[str, Any]:
        self.launch(app)
        observation = self.observe(app)
        return {
            "ok": True,
            "initialize": {"protocolVersion": "2025-06-18"},
            "tools": self.public_mcp_tools,
            "debug_tools_exposed": [
                tool
                for tool in self.public_mcp_tools
                if tool in {"uia_tree", "ax_tree", "post_message", "send_input", "screenshot"}
            ],
            "observe": observation.compact_json()["structuredContent"],
        }

    def _error(
        self,
        tool: str,
        error: str,
        recovery: str,
        snapshot_id: str | None,
        element_index: int | None,
    ) -> ActionResult:
        event_id = self.store.write_event(
            "error",
            tool,
            {"snapshot_id": snapshot_id, "element_index": element_index},
            {"ok": False, "error": error, "recovery": recovery},
        )
        return ActionResult(
            ok=False,
            event_id=event_id,
            tool=tool,
            snapshot_id=snapshot_id,
            element_index=element_index,
            error=error,
            recovery=recovery,
        )

    def _ensure_smoke_runner(self) -> Path:
        source = Path(__file__).resolve().parents[1] / "native" / "macos" / "adh_macos_smoke.swift"
        cache_dir = Path(os.environ.get("ADH_SMOKE_RUNNER_CACHE", Path.cwd() / ".adh-dev" / "bin"))
        cache_dir.mkdir(parents=True, exist_ok=True)
        binary = cache_dir / "adh-macos-smoke"
        if binary.exists() and binary.stat().st_mtime >= source.stat().st_mtime:
            return binary
        swiftc = shutil.which("swiftc")
        if not swiftc:
            raise RuntimeError("swiftc is required for macOS dev backend")
        env = os.environ.copy()
        module_cache = cache_dir / "module-cache"
        module_cache.mkdir(parents=True, exist_ok=True)
        env["CLANG_MODULE_CACHE_PATH"] = str(module_cache)
        env["SWIFT_MODULE_CACHE_PATH"] = str(module_cache)
        subprocess.run(
            [swiftc, str(source), "-o", str(binary)],
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
        )
        return binary

    def _run_native(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        if os.environ.get("ADH_USE_LEGACY_SMOKE_RUNNER") == "1":
            return self._run_legacy_smoke_runner(method, params)
        if self.runtime.ping().get("ok") is not True:
            started = self.runtime.start()
            if not started.get("ok"):
                if os.environ.get("ADH_ALLOW_SMOKE_RUNNER_FALLBACK", "0") == "1":
                    return self._run_legacy_smoke_runner(method, params)
                return {"ok": False, "error": "app_agent_unreachable", "start": started}
        try:
            return self.runtime.request(method, params)
        except OSError as exc:
            if os.environ.get("ADH_ALLOW_SMOKE_RUNNER_FALLBACK", "0") == "1":
                return self._run_legacy_smoke_runner(method, params)
            return {"ok": False, "error": "ipc_failed", "message": str(exc)}

    def _run_legacy_smoke_runner(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        args: list[str]
        if method == "doctor":
            args = ["doctor"]
        elif method == "launch":
            args = ["launch", "--app", str(params.get("app", ""))]
        elif method == "list-windows":
            args = ["list-windows"] + (["--app", str(params["app"])] if params.get("app") else [])
        elif method == "focus":
            args = ["focus"]
            if params.get("app"):
                args += ["--app", str(params["app"])]
            if params.get("window_id"):
                args += ["--window-id", str(params["window_id"])]
        elif method == "observe":
            args = ["observe", "--app", str(params.get("app", "")), "--screenshot", str(params.get("screenshot", ""))]
        elif method == "click":
            args = ["click", "--app", str(params.get("app", "")), "--element-json", json.dumps(params.get("element", {}))]
        elif method == "type-text":
            args = ["type-text", "--text", str(params.get("text", ""))]
            if params.get("app"):
                args += ["--app", str(params["app"])]
        elif method == "press-key":
            args = ["press-key", "--key", str(params.get("key", ""))]
        else:
            return {"ok": False, "error": "unknown_legacy_method", "method": method}
        return self._run_smoke_runner(args)

    def _run_smoke_runner(self, args: list[str]) -> dict[str, Any]:
        if self.smoke_runner_path is None:
            self.smoke_runner_path = self._ensure_smoke_runner()
        proc = subprocess.run(
            [str(self.smoke_runner_path), *args],
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        if proc.returncode != 0:
            return {
                "ok": False,
                "error": "smoke_runner_failed",
                "returncode": proc.returncode,
                "stderr": proc.stderr.strip(),
                "stdout": proc.stdout.strip(),
            }
        try:
            return json.loads(proc.stdout)
        except json.JSONDecodeError:
            return {
                "ok": False,
                "error": "invalid_smoke_runner_json",
                "stdout": proc.stdout,
                "stderr": proc.stderr,
            }
