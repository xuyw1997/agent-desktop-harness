from __future__ import annotations

import json
import os
import shutil
import socket
import subprocess
import time
import uuid
from pathlib import Path
from typing import Any

from .session import default_dev_home, wait_for


class MacOSAppRuntime:
    def __init__(self, workspace: Path | None = None):
        self.workspace = workspace or Path.cwd()
        self.dev_home = default_dev_home()
        self.package_dir = self.workspace / "native" / "macos"
        self.scratch_path = self.dev_home / "swiftpm"
        self.build_product = self.scratch_path / "debug" / "ADH"
        self.workspace_app = self.dev_home / "Applications" / "ADH Dev.app"
        self.user_app = Path.home() / "Applications" / "ADH Dev.app"
        self.socket_path = Path.home() / "Library" / "Application Support" / "ADH Dev" / "adh-dev.sock"

    @property
    def app_path(self) -> Path:
        configured = os.environ.get("ADH_DEV_APP")
        if configured:
            return Path(configured).expanduser()
        if self.user_app.exists():
            return self.user_app
        return self.workspace_app

    def build(self) -> dict[str, Any]:
        self.scratch_path.mkdir(parents=True, exist_ok=True)
        env = os.environ.copy()
        module_cache = self.dev_home / "module-cache"
        module_cache.mkdir(parents=True, exist_ok=True)
        env["CLANG_MODULE_CACHE_PATH"] = str(module_cache)
        env["SWIFT_MODULE_CACHE_PATH"] = str(module_cache)
        proc = subprocess.run(
            [
                "swift",
                "build",
                "--package-path",
                str(self.package_dir),
                "--scratch-path",
                str(self.scratch_path),
                "-c",
                "debug",
                "--product",
                "ADH",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
            check=False,
        )
        return {
            "ok": proc.returncode == 0,
            "returncode": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "product": str(self.build_product),
        }

    def install(self, user: bool = False) -> dict[str, Any]:
        if not self.build_product.exists():
            build = self.build()
            if not build["ok"]:
                return {"ok": False, "phase": "build", **build}
        app_path = self.user_app if user else self.workspace_app
        contents = app_path / "Contents"
        macos_dir = contents / "MacOS"
        resources_dir = contents / "Resources"
        macos_dir.mkdir(parents=True, exist_ok=True)
        resources_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(self.build_product, macos_dir / "ADH")
        shutil.copy2(self.package_dir / "Resources" / "Info.plist", contents / "Info.plist")
        entitlement = self.package_dir / "ADH.entitlements"
        if entitlement.exists():
            shutil.copy2(entitlement, contents / "ADH.entitlements")
        return {"ok": True, "app_path": str(app_path), "executable": str(macos_dir / "ADH")}

    def start(self) -> dict[str, Any]:
        app_path = self.app_path
        if not app_path.exists():
            installed = self.install(user=False)
            if not installed["ok"]:
                return installed
            app_path = self.app_path
        proc = subprocess.run(
            ["open", str(app_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        reachable = wait_for(lambda: self.ping().get("ok") is True, timeout_s=8, interval_s=0.2)
        fallback_started = False
        if not reachable:
            executable = app_path / "Contents" / "MacOS" / "ADH"
            if executable.exists():
                subprocess.Popen(
                    [str(executable)],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    stdin=subprocess.DEVNULL,
                    start_new_session=True,
                )
                fallback_started = True
                reachable = wait_for(lambda: self.ping().get("ok") is True, timeout_s=8, interval_s=0.2)
        return {
            "ok": proc.returncode == 0 and reachable,
            "returncode": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "app_path": str(app_path),
            "socket_path": str(self.socket_path),
            "reachable": reachable,
            "fallback_started": fallback_started,
        }

    def stop(self) -> dict[str, Any]:
        try:
            response = self.request("shutdown", {})
        except OSError as exc:
            return {"ok": False, "error": str(exc)}
        wait_for(lambda: not self.socket_path.exists(), timeout_s=2, interval_s=0.1)
        return response

    def ping(self) -> dict[str, Any]:
        try:
            return self.request("ping", {})
        except OSError:
            return {"ok": False}

    def request(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        payload = {
            "id": str(uuid.uuid4()),
            "method": method,
            "params": params,
            "protocol_version": "dev-socket-1",
        }
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
            client.settimeout(30)
            client.connect(str(self.socket_path))
            client.sendall(json.dumps(payload).encode("utf-8") + b"\n")
            chunks: list[bytes] = []
            while True:
                chunk = client.recv(65536)
                if not chunk:
                    break
                chunks.append(chunk)
                if b"\n" in chunk:
                    break
        raw = b"".join(chunks).split(b"\n", 1)[0]
        outer = json.loads(raw.decode("utf-8"))
        if not outer.get("ok"):
            return {"ok": False, "ipc_error": outer.get("error"), "protocol_version": outer.get("protocol_version")}
        result = outer.get("result", {})
        if isinstance(result, dict):
            result.setdefault("ipc", {"protocol_version": outer.get("protocol_version"), "socket_path": str(self.socket_path)})
            return result
        return {"ok": True, "result": result}
