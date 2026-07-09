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


TCC_SERVICES = {
    "accessibility": "Accessibility",
    "screen_recording": "ScreenCapture",
}

SETTINGS_URLS = {
    "accessibility": "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
    "screen_recording": "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
}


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

    def install(self, user: bool = False, codesign_identity: str | None = None, codesign: bool = True) -> dict[str, Any]:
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
        signature: dict[str, Any] = {"requested": bool(codesign)}
        if codesign:
            signature = self.codesign_app(app_path, identity=codesign_identity)
            if not signature.get("ok"):
                return {
                    "ok": False,
                    "phase": "codesign",
                    "app_path": str(app_path),
                    "executable": str(macos_dir / "ADH"),
                    "signature": signature,
                }
        return {
            "ok": True,
            "app_path": str(app_path),
            "executable": str(macos_dir / "ADH"),
            "signature": signature,
        }

    def start(self) -> dict[str, Any]:
        app_path = self.app_path
        if self.ping().get("ok") is True:
            return {
                "ok": True,
                "returncode": 0,
                "stdout": "",
                "stderr": "",
                "app_path": str(app_path),
                "socket_path": str(self.socket_path),
                "reachable": True,
                "fallback_started": False,
                "already_running": True,
            }
        if not app_path.exists():
            installed = self.install(user=False)
            if not installed["ok"]:
                return installed
            app_path = self.app_path
        self.unlink_stale_socket()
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
            self.unlink_stale_socket()
            return {"ok": False, "error": str(exc)}
        wait_for(lambda: not self.socket_path.exists(), timeout_s=2, interval_s=0.1)
        if self.ping().get("ok") is not True:
            self.unlink_stale_socket()
        return response

    def ping(self) -> dict[str, Any]:
        try:
            return self.request("ping", {})
        except OSError:
            return {"ok": False}

    def unlink_stale_socket(self) -> bool:
        if self.socket_path.exists() and self.ping().get("ok") is not True:
            try:
                self.socket_path.unlink()
                return True
            except OSError:
                return False
        return False

    def grant_status(self, start: bool = False) -> dict[str, Any]:
        if start and self.ping().get("ok") is not True:
            started = self.start()
            if not started.get("ok"):
                return {"ok": False, "phase": "start", **started}
        try:
            status = self.request("doctor", {})
        except OSError as exc:
            return {
                "ok": False,
                "error": "app_agent_not_reachable",
                "detail": str(exc),
                "app_path": str(self.app_path),
                "socket_path": str(self.socket_path),
                "repair_hint": "Run `adh dev install-macos` and `adh dev grant --repair`.",
            }
        status["code_signature"] = self.inspect_code_signature(self.app_path)
        status["dev_app_candidates"] = self.dev_app_candidates()
        return status

    def permission_request(self, open_settings: bool = True) -> dict[str, Any]:
        if self.ping().get("ok") is not True:
            started = self.start()
            if not started.get("ok"):
                return started
        result = self.request("permission-request", {})
        permissions = result.get("permissions", {})
        missing: list[str] = []
        if not permissions.get("accessibility", {}).get("runtime_preflight"):
            missing.append("accessibility")
        if not permissions.get("screen_recording", {}).get("runtime_preflight"):
            missing.append("screen_recording")
        result["missing_permissions"] = missing
        if open_settings:
            if "screen_recording" in missing:
                result["open_settings"] = self.open_settings("screen_recording")
                result["next_manual_step"] = "If ADH Dev is not listed, use the + button once; macOS may not pre-register Screen Recording for unsigned dev builds."
            elif "accessibility" in missing:
                result["open_settings"] = self.open_settings("accessibility")
        return result

    def repair_permissions(self, dry_run: bool = False, open_settings: bool = True) -> dict[str, Any]:
        bundle_id = self.bundle_identifier(self.app_path) or "dev.adh.agent.dev"
        reset_results: list[dict[str, Any]] = []
        for key, service in TCC_SERVICES.items():
            cmd = ["/usr/bin/tccutil", "reset", service, bundle_id]
            item: dict[str, Any] = {"permission": key, "service": service, "bundle_id": bundle_id, "command": cmd}
            if not dry_run:
                proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
                item.update({"ok": proc.returncode == 0, "returncode": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr})
            reset_results.append(item)
        result: dict[str, Any] = {
            "ok": dry_run or all(item.get("ok") for item in reset_results),
            "dry_run": dry_run,
            "app_path": str(self.app_path),
            "bundle_id": bundle_id,
            "resets": reset_results,
            "note": "macOS still requires the user to approve the toggles in System Settings.",
        }
        if not dry_run:
            result["permission_request"] = self.permission_request(open_settings=open_settings)
        return result

    def open_settings(self, target: str) -> dict[str, Any]:
        url = SETTINGS_URLS.get(target)
        if not url:
            return {"ok": False, "error": "unknown_settings_target", "target": target}
        proc = subprocess.run(["open", url], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
        return {"ok": proc.returncode == 0, "target": target, "url": url, "stdout": proc.stdout, "stderr": proc.stderr}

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

    def codesign_app(self, app_path: Path, identity: str | None = None) -> dict[str, Any]:
        resolved = self.resolve_codesign_identity(identity)
        sign_identity = resolved["identity"]
        entitlement = app_path / "Contents" / "ADH.entitlements"
        cmd = ["/usr/bin/codesign", "--force", "--deep", "--sign", sign_identity]
        if entitlement.exists():
            cmd.extend(["--entitlements", str(entitlement)])
        cmd.append(str(app_path))
        proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)
        verified = self.inspect_code_signature(app_path)
        return {
            "ok": proc.returncode == 0 and verified.get("valid") is True,
            "identity": sign_identity,
            "identity_source": resolved["source"],
            "stable_for_tcc": sign_identity != "-",
            "warning": None if sign_identity != "-" else "No stable code-signing identity found; macOS may treat rebuilds as new TCC clients.",
            "returncode": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "verified": verified,
        }

    def resolve_codesign_identity(self, requested: str | None) -> dict[str, str]:
        env_identity = os.environ.get("ADH_DEV_CODESIGN_IDENTITY")
        if requested and requested not in {"auto", "adhoc"}:
            return {"identity": requested, "source": "cli"}
        if env_identity:
            return {"identity": env_identity, "source": "env"}
        if requested == "adhoc":
            return {"identity": "-", "source": "cli"}
        identities = self.available_codesign_identities()
        for marker in ("Apple Development:", "Developer ID Application:", "Mac Developer:"):
            for identity in identities:
                if marker in identity:
                    return {"identity": identity, "source": "auto"}
        return {"identity": "-", "source": "adhoc_fallback"}

    def available_codesign_identities(self) -> list[str]:
        proc = subprocess.run(
            ["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        identities: list[str] = []
        for line in proc.stdout.splitlines():
            if '"' not in line:
                continue
            parts = line.split('"')
            if len(parts) >= 3:
                identities.append(parts[1])
        return identities

    def inspect_code_signature(self, app_path: Path) -> dict[str, Any]:
        verify = subprocess.run(
            ["/usr/bin/codesign", "--verify", "--deep", "--strict", "--verbose=2", str(app_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        details = subprocess.run(
            ["/usr/bin/codesign", "-dv", "--verbose=4", str(app_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        return {
            "valid": verify.returncode == 0,
            "verify_stderr": verify.stderr,
            "details": self.parse_codesign_details(details.stderr),
        }

    def parse_codesign_details(self, text: str) -> dict[str, str]:
        parsed: dict[str, str] = {}
        for line in text.splitlines():
            if "=" not in line:
                continue
            key, value = line.split("=", 1)
            parsed[key.strip().lower().replace(" ", "_")] = value.strip()
        return parsed

    def dev_app_candidates(self) -> list[dict[str, Any]]:
        candidates = [self.workspace_app, self.user_app, Path("/Applications/ADH Dev.app")]
        seen: set[str] = set()
        result: list[dict[str, Any]] = []
        for path in candidates:
            key = str(path)
            if key in seen:
                continue
            seen.add(key)
            result.append(
                {
                    "path": key,
                    "exists": path.exists(),
                    "bundle_id": self.bundle_identifier(path) if path.exists() else None,
                    "executable": str(path / "Contents" / "MacOS" / "ADH"),
                    "selected": path == self.app_path,
                }
            )
        return result

    def bundle_identifier(self, app_path: Path) -> str | None:
        info = app_path / "Contents" / "Info.plist"
        if not info.exists():
            return None
        proc = subprocess.run(
            ["/usr/libexec/PlistBuddy", "-c", "Print :CFBundleIdentifier", str(info)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            return proc.stdout.strip()
        return None
