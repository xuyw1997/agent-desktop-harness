from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any

from . import __version__


def emit(data: Any, as_json: bool = True) -> None:
    if as_json:
        print(json.dumps(data, indent=2, ensure_ascii=False))
    else:
        print(data)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="adh")
    parser.add_argument("--version", action="store_true", help="Show ADH version.")
    sub = parser.add_subparsers(dest="command")

    start_session = sub.add_parser("start_session", help="Start a persistent ADH execution session.")
    start_session.add_argument("--json", action="store_true", dest="json_output")

    run_python = sub.add_parser(
        "run_python",
        help="Run trusted Python; failures include a bounded event excerpt and canonical log reference.",
    )
    source = run_python.add_mutually_exclusive_group(required=True)
    source.add_argument("--code")
    source.add_argument("--file", type=Path)
    source.add_argument("--stdin", action="store_true")
    run_python.add_argument("--session-id")
    run_python.add_argument("--timeout-ms", type=int, default=30_000)
    run_python.add_argument("--json", action="store_true", dest="json_output")

    reset_python = sub.add_parser("reset_python", help="Reset trusted Python globals for an ADH session.")
    reset_python.add_argument("--session-id")
    reset_python.add_argument("--json", action="store_true", dest="json_output")

    close_session = sub.add_parser("close_session", help="Close an idle ADH execution session.")
    close_session.add_argument("--session-id")
    close_session.add_argument("--json", action="store_true", dest="json_output")

    mcp = sub.add_parser("mcp", help="Serve or inspect the ADH execution and RPA tools.")
    mcp.add_argument("mcp_command", nargs="?", choices=("status",))
    mcp.add_argument("--client", choices=("codex", "claude"), default="codex")
    mcp.add_argument("--scope", choices=("user", "project"), default="user")
    mcp.add_argument("--config", type=Path)
    mcp.add_argument("--no-probe", action="store_true")
    install = sub.add_parser("install")
    install_sub = install.add_subparsers(dest="install_command")
    install_mcp = install_sub.add_parser("mcp")
    install_mcp.add_argument("--config", type=Path)
    install_mcp.add_argument("--client", choices=("codex", "claude"), default="codex")
    install_mcp.add_argument("--scope", choices=("user", "project"), default="user")
    install_mcp.add_argument("--no-probe", action="store_true")
    install_agent = install_sub.add_parser(
        "agent",
        help="Install the shared ADH skill and configure one agent host's MCP connection.",
    )
    install_agent.add_argument("--config", type=Path)
    install_agent.add_argument("--client", choices=("codex", "claude"), default="codex")
    install_agent.add_argument("--scope", choices=("user", "project"), default="user")
    install_agent.add_argument("--no-probe", action="store_true")

    artifact = sub.add_parser("artifact", help="Inspect or export daemon-owned artifacts by id.")
    artifact_sub = artifact.add_subparsers(dest="artifact_command")
    artifact_get = artifact_sub.add_parser("get")
    artifact_get.add_argument("artifact_id")
    artifact_export = artifact_sub.add_parser("export")
    artifact_export.add_argument("artifact_id")
    artifact_export.add_argument("--output", required=True, type=Path)
    artifact_export.add_argument("--force", action="store_true")

    rpa = sub.add_parser("rpa", help="Author, validate, or run an agent-written RPA project.")
    rpa_sub = rpa.add_subparsers(dest="rpa_command")
    p = rpa_sub.add_parser("init")
    p.add_argument("--out", required=True, type=Path)
    p.add_argument("--name", required=True)
    p.add_argument("--json", action="store_true", dest="json_output")
    p = rpa_sub.add_parser("validate")
    p.add_argument("path", type=Path)
    p.add_argument("--vars", type=Path, dest="variables")
    p.add_argument("--output-dir", type=Path)
    p.add_argument("--output-root", type=Path)
    p.add_argument("--task")
    p.add_argument("--include-tag", "--include", action="append", dest="include_tags")
    p.add_argument("--exclude-tag", "--exclude", action="append", dest="exclude_tags")
    p.add_argument("--json", action="store_true", dest="json_output")
    p = rpa_sub.add_parser("run")
    p.add_argument("path", type=Path)
    p.add_argument("--vars", type=Path, dest="variables")
    p.add_argument(
        "--output-dir",
        type=Path,
        default=Path("out"),
        help="Root for UTC-partitioned per-run output directories (defaults to ./out).",
    )
    p.add_argument(
        "--output-root",
        type=Path,
        help="Authorized root for all RPA output (defaults to the current directory).",
    )
    p.add_argument("--task")
    p.add_argument("--include-tag", "--include", action="append", dest="include_tags")
    p.add_argument("--exclude-tag", "--exclude", action="append", dest="exclude_tags")
    p.add_argument("--json", action="store_true", dest="json_output")
    return parser


def handle_rpa(args: argparse.Namespace, parser: argparse.ArgumentParser) -> int:
    from .rpa import init_rpa_workspace, run_robot, validate_robot

    if args.rpa_command == "init":
        result = init_rpa_workspace(args.out, args.name)
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") else 1
    if args.rpa_command == "validate":
        result = validate_robot(
            args.path,
            variables=args.variables,
            output_dir=args.output_dir,
            output_root=args.output_root,
            task=args.task,
            include_tags=args.include_tags,
            exclude_tags=args.exclude_tags,
        )
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") else 1
    if args.rpa_command == "run":
        result = run_robot(
            args.path,
            variables=args.variables,
            output_dir=args.output_dir,
            output_root=args.output_root,
            task=args.task,
            include_tags=args.include_tags,
            exclude_tags=args.exclude_tags,
        )
        emit(result, as_json=args.json_output)
        return 0 if result.get("ok") else 1
    parser.error("missing rpa command")
    return 2


def main(argv: list[str] | None = None) -> None:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.version:
        print(__version__)
        raise SystemExit(0)
    if args.command in {"start_session", "run_python", "reset_python", "close_session"}:
        raise SystemExit(handle_execution(args))
    if args.command == "rpa":
        raise SystemExit(handle_rpa(args, parser))
    if args.command == "mcp":
        if args.mcp_command == "status":
            from .mcp.install import mcp_status

            result = mcp_status(
                args.config,
                client=args.client,
                scope=args.scope,
                probe=not args.no_probe,
            )
            emit(result, as_json=True)
            raise SystemExit(0 if result["ok"] else 1)
        from .mcp.server import serve_stdio

        raise SystemExit(serve_stdio())
    if args.command == "install" and args.install_command == "mcp":
        from .mcp.install import install_mcp_config

        result = install_mcp_config(
            args.config,
            client=args.client,
            scope=args.scope,
            probe=not args.no_probe,
        )
        emit(result, as_json=True)
        raise SystemExit(0 if result["ok"] else 1)
    if args.command == "install" and args.install_command == "agent":
        from .agent_install import install_agent_integration

        result = install_agent_integration(
            args.config,
            client=args.client,
            scope=args.scope,
            probe=not args.no_probe,
        )
        emit(result, as_json=True)
        raise SystemExit(0 if result["ok"] else 1)
    if args.command == "artifact":
        from .artifact_service import ArtifactService

        service = ArtifactService()
        if args.artifact_command == "get":
            emit(service.get(args.artifact_id), as_json=True)
            raise SystemExit(0)
        if args.artifact_command == "export":
            emit(service.export(args.artifact_id, args.output, force=args.force), as_json=True)
            raise SystemExit(0)
        parser.error("missing artifact command")
    parser.print_help()


def handle_execution(args: argparse.Namespace) -> int:
    from .execution_diagnostics import diagnostics_for_cell
    from .python_runtime import PythonExecutionService
    from .sdk.errors import ADHError

    service = PythonExecutionService()
    try:
        if args.command == "start_session":
            emit(service.start_session(entry_adapter="cli", set_current=True), as_json=True)
            return 0

        session_id = getattr(args, "session_id", None) or _current_session_id(service)
        if session_id is None:
            session_id = str(service.start_session(entry_adapter="cli", set_current=True)["session_id"])
        elif getattr(args, "session_id", None) is not None:
            service.attach_session(session_id)

        if args.command == "run_python":
            code = args.code
            if getattr(args, "stdin", False) or code == "-":
                raw = sys.stdin.buffer.read() if hasattr(sys.stdin, "buffer") else sys.stdin.read().encode("utf-8")
                code = raw.decode("utf-8").removeprefix("\ufeff")
            result = service.run_python(
                code=code,
                file=args.file,
                session_id=session_id,
                timeout_ms=args.timeout_ms,
                entry_adapter="cli",
            )
            if result.get("status") != "ok" or bool(result.get("partial_effects", False)):
                result = dict(result)
                result["diagnostics"] = diagnostics_for_cell(result)
            emit(result, as_json=True)
            return 0 if result["status"] == "ok" else 124 if result["status"] == "timeout" else 1
        if args.command == "reset_python":
            emit(service.reset_python(session_id), as_json=True)
            return 0
        emit(service.close_session(session_id), as_json=True)
        return 0
    except (ADHError, OSError, ValueError) as exc:
        error = exc.info.model_dump() if isinstance(exc, ADHError) else {
            "code": "execution_failed",
            "message": str(exc),
            "recovery": None,
            "retryable": False,
            "details": {},
        }
        emit({"ok": False, "error": error}, as_json=True)
        return 1
def _current_session_id(service: Any) -> str | None:
    current = service.current_session()
    value = current.get("session_id")
    return None if value is None else str(value)
