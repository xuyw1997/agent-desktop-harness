from __future__ import annotations

import argparse
import json
import platform
import sys
from pathlib import Path
from typing import Any

from . import __version__


def emit(data: Any, as_json: bool = True) -> None:
    if as_json:
        print(json.dumps(data, indent=2, ensure_ascii=False))
    else:
        print(data)


def backend():
    if platform.system() != "Darwin":
        raise SystemExit("Only macOS MVP is implemented in this build.")
    from .platforms.macos import MacOSBackend
    from .session import SessionStore

    return MacOSBackend(SessionStore())


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="adh")
    parser.add_argument("--version", action="store_true", help="Show ADH version.")
    sub = parser.add_subparsers(dest="command")

    dev = sub.add_parser("dev")
    dev_sub = dev.add_subparsers(dest="dev_command")

    p = dev_sub.add_parser("doctor")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("build-macos")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("install-macos")
    p.add_argument("--user", action="store_true")
    p.add_argument("--codesign-identity", default="auto", help="Code-signing identity, 'auto', or 'adhoc'.")
    p.add_argument("--no-codesign", action="store_true")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("start-app")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("stop-app")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("grant")
    p.add_argument("--status", action="store_true")
    p.add_argument("--repair", action="store_true")
    p.add_argument("--dry-run", action="store_true")
    p.add_argument("--open", choices=["accessibility", "screen-recording"], dest="open_target")
    p.add_argument("--no-open", action="store_true")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("launch")
    p.add_argument("--app", required=True, dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("list-windows")
    p.add_argument("--app", dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("focus")
    p.add_argument("--app", dest="app_name")
    p.add_argument("--window-id")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("observe")
    p.add_argument("--app", required=True, dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("click")
    p.add_argument("--snapshot-id")
    p.add_argument("--element-index", required=True, type=int)
    p.add_argument("--app", dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("type-text")
    p.add_argument("text")
    p.add_argument("--app", dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("press-key")
    p.add_argument("--key")
    p.add_argument("--keys")
    p.add_argument("--app", dest="app_name")
    p.add_argument("--json", action="store_true", dest="json_output")

    p = dev_sub.add_parser("mcp")
    p.add_argument("--self-test", action="store_true")
    p.add_argument("--app", default="TextEdit", dest="app_name")
    p.add_argument("--json", action=argparse.BooleanOptionalAction, default=True, dest="json_output")

    rpa = dev_sub.add_parser("rpa")
    rpa_sub = rpa.add_subparsers(dest="rpa_command")
    p = rpa_sub.add_parser("draft")
    p.add_argument("--session", default="latest")
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--json", action="store_true", dest="json_output")
    p = rpa_sub.add_parser("validate")
    p.add_argument("path", type=Path)
    p.add_argument("--json", action="store_true", dest="json_output")

    smoke = dev_sub.add_parser("smoke")
    smoke_sub = smoke.add_subparsers(dest="smoke_command")
    p = smoke_sub.add_parser("s0")
    p.add_argument("--json", action="store_true", dest="json_output")
    p = smoke_sub.add_parser("s1")
    p.add_argument("--platform", default="macos", dest="platform_name")
    p.add_argument("--json", action="store_true", dest="json_output")
    smoke_sub.add_parser("all")
    p = smoke_sub.add_parser("list")
    p.add_argument("--platform", choices=["windows", "macos"])
    p.add_argument("--tier", choices=["S0", "S1", "s0", "s1"])
    p.add_argument("--registry", type=Path)
    p = smoke_sub.add_parser("validate")
    p.add_argument("--registry", type=Path)
    p = smoke_sub.add_parser("docs")
    p.add_argument("--check", action="store_true", required=True)
    p.add_argument("--registry", type=Path)
    p = smoke_sub.add_parser("run")
    p.add_argument("case_id", nargs="?")
    p.add_argument("--platform", choices=["windows", "macos"])
    p.add_argument("--tier", choices=["S0", "S1", "s0", "s1"])
    p.add_argument("--registry", type=Path)

    return parser


def handle_dev(args: argparse.Namespace, parser: argparse.ArgumentParser) -> int:
    if args.dev_command == "doctor":
        emit(backend().doctor(), as_json=args.json_output)
        return 0

    if args.dev_command in {"build-macos", "install-macos", "start-app", "stop-app"}:
        from .macos_app import MacOSAppRuntime

        rt = MacOSAppRuntime()
        if args.dev_command == "build-macos":
            result = rt.build()
        elif args.dev_command == "install-macos":
            result = rt.install(
                user=args.user,
                codesign_identity=args.codesign_identity,
                codesign=not args.no_codesign,
            )
        elif args.dev_command == "start-app":
            result = rt.start()
        else:
            result = rt.stop()
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") or args.dev_command == "stop-app" else 1

    if args.dev_command == "grant":
        from .macos_app import MacOSAppRuntime

        rt = MacOSAppRuntime()
        if args.open_target:
            target = "screen_recording" if args.open_target == "screen-recording" else args.open_target
            result = rt.open_settings(target)
        elif args.status:
            result = rt.grant_status(start=True)
        elif args.repair:
            result = rt.repair_permissions(dry_run=args.dry_run, open_settings=not args.no_open)
        else:
            result = rt.permission_request(open_settings=not args.no_open)
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") else 1

    if args.dev_command == "launch":
        emit(backend().launch(args.app_name), as_json=args.json_output)
        return 0

    if args.dev_command == "list-windows":
        windows = [window.model_dump(mode="json") for window in backend().list_windows(args.app_name)]
        emit({"windows": windows}, as_json=args.json_output)
        return 0

    if args.dev_command == "focus":
        emit(backend().focus(app=args.app_name, window_id=args.window_id), as_json=args.json_output)
        return 0

    if args.dev_command == "observe":
        obs = backend().observe(args.app_name)
        emit(obs.compact_json() if args.json_output else "\n".join(obs.tree_lines), as_json=args.json_output)
        return 0 if obs.diagnostics.get("error") in {None, "policy_denied"} else 1

    if args.dev_command == "click":
        result = backend().click(element_index=args.element_index, snapshot_id=args.snapshot_id, app=args.app_name)
        emit(result.model_dump(mode="json"), as_json=args.json_output)
        return 0 if result.ok else 1

    if args.dev_command == "type-text":
        result = backend().type_text(args.text, app=args.app_name)
        emit(result.model_dump(mode="json"), as_json=args.json_output)
        return 0 if result.ok else 1

    if args.dev_command == "press-key":
        result = backend().press_key(args.keys or args.key, app=args.app_name)
        emit(result.model_dump(mode="json"), as_json=args.json_output)
        return 0 if result.ok else 1

    if args.dev_command == "mcp":
        if not args.self_test:
            emit({"ok": False, "error": "Only --self-test is implemented in the MVP."}, as_json=args.json_output)
            return 1
        emit(backend().mcp_self_test(args.app_name), as_json=args.json_output)
        return 0

    if args.dev_command == "rpa":
        return handle_rpa(args, parser)

    if args.dev_command == "smoke":
        return handle_dev_smoke(args, parser)

    parser.error("missing dev command")
    return 2


def handle_rpa(args: argparse.Namespace, parser: argparse.ArgumentParser) -> int:
    from .rpa import draft_robot, validate_robot
    from .session import SessionStore

    if args.rpa_command == "draft":
        emit(draft_robot(SessionStore(session_id=args.session), args.out), as_json=args.json_output)
        return 0
    if args.rpa_command == "validate":
        result = validate_robot(args.path)
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") else 1
    parser.error("missing rpa command")
    return 2


def handle_dev_smoke(args: argparse.Namespace, parser: argparse.ArgumentParser) -> int:
    from .smoke_registry import SmokeRegistry, SmokeRegistryError

    if args.smoke_command in {"list", "validate", "docs", "run"}:
        try:
            registry = SmokeRegistry.load(getattr(args, "registry", None))
            if args.smoke_command == "list":
                cases = registry.list(platform=args.platform, tier=args.tier)
                emit({"ok": True, "count": len(cases), "cases": [case.model_dump() for case in cases]}, as_json=True)
                return 0
            if args.smoke_command == "validate":
                emit({"ok": True, "registry": str(registry.path), "count": len(registry.cases)}, as_json=True)
                return 0
            if args.smoke_command == "docs":
                issues = registry.check_design_inventory()
                emit({"ok": not issues, "issues": issues}, as_json=True)
                return 0 if not issues else 1
            if args.case_id:
                cases = [registry.get(args.case_id)]
            elif args.platform or args.tier:
                cases = registry.list(platform=args.platform, tier=args.tier)
            else:
                raise SmokeRegistryError("run requires a case_id or --platform/--tier filter")
            platform_name = "windows" if sys.platform == "win32" else "macos" if sys.platform == "darwin" else None
            runnable = [case for case in cases if platform_name in case.platform]
            if not runnable:
                emit(
                    {"ok": True, "status": "skipped", "cases": [case.model_dump() for case in cases], "platform": platform_name},
                    as_json=True,
                )
                return 0
            if all(case.executor == "runner_probe" for case in runnable):
                from .smoke_runner import RunnerProbeExecutor

                executor = RunnerProbeExecutor(registry)
                results = [executor.run(case).model_dump() for case in runnable]
                ok = all(bool(result["ok"]) for result in results)
                emit({"ok": ok, "status": "passed" if ok else "failed", "cases": results}, as_json=True)
                return 0 if ok else 1
            emit(
                {
                    "ok": False,
                    "status": "unavailable",
                    "error": "python_execution_service_not_implemented",
                    "cases": [case.model_dump() for case in runnable],
                    "next_actions": [f"adh dev run_python --file {case.script}" for case in runnable],
                },
                as_json=True,
            )
            return 2
        except SmokeRegistryError as exc:
            emit({"ok": False, "error": "invalid_smoke_registry", "message": str(exc)}, as_json=True)
            return 2

    from .smoke import SmokeRunner, summarize

    runner = SmokeRunner()
    if args.smoke_command == "s0":
        result = summarize(runner.run_s0())
        emit(result, as_json=True)
        return 0 if result["ok"] else 1
    if args.smoke_command == "s1":
        if args.platform_name != "macos":
            emit({"ok": False, "error": "Only macOS MVP is implemented."}, as_json=True)
            return 1
        emit(summarize(runner.run_s1()), as_json=True)
        return 0
    if args.smoke_command == "all":
        s0 = summarize(runner.run_s0())
        s1 = summarize(runner.run_s1())
        result = {"ok": s0["ok"], "s0": s0, "s1": s1}
        emit(result, as_json=True)
        return 0 if s0["ok"] else 1
    parser.error("missing smoke command")
    return 2


def main(argv: list[str] | None = None) -> None:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.version:
        print(__version__)
        raise SystemExit(0)
    if args.command == "dev":
        raise SystemExit(handle_dev(args, parser))
    parser.print_help()
