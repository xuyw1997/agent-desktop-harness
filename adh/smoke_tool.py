from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from .smoke_registry import SmokeRegistry, SmokeRegistryError


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="adh-smoke")
    sub = parser.add_subparsers(dest="command", required=True)
    listing = sub.add_parser("list")
    listing.add_argument("--platform", choices=["windows", "macos"])
    listing.add_argument("--tier", choices=["S0", "S1", "s0", "s1"])
    listing.add_argument("--registry", type=Path)
    validate = sub.add_parser("validate")
    validate.add_argument("--registry", type=Path)
    docs = sub.add_parser("docs")
    docs.add_argument("--check", action="store_true", required=True)
    docs.add_argument("--registry", type=Path)
    run = sub.add_parser("run")
    run.add_argument("case_id", nargs="?")
    run.add_argument("--platform", choices=["windows", "macos"])
    run.add_argument("--tier", choices=["S0", "S1", "s0", "s1"])
    run.add_argument("--registry", type=Path)
    return parser


def _emit(value: object) -> None:
    print(json.dumps(value, indent=2, ensure_ascii=False))


def execute(argv: list[str] | None = None) -> dict[str, object]:
    args = build_parser().parse_args(argv)
    try:
        registry = SmokeRegistry.load(args.registry)
        if args.command == "list":
            cases = registry.list(platform=args.platform, tier=args.tier)
            return {"ok": True, "count": len(cases), "cases": [case.model_dump() for case in cases]}
        if args.command == "validate":
            return {"ok": True, "registry": str(registry.path), "count": len(registry.cases)}
        if args.command == "docs":
            issues = registry.check_design_inventory()
            return {"ok": not issues, "issues": issues}
        if args.case_id:
            cases = [registry.get(args.case_id)]
        elif args.platform or args.tier:
            cases = registry.list(platform=args.platform, tier=args.tier)
        else:
            raise SmokeRegistryError("run requires a case_id or --platform/--tier filter")
        platform_name = "windows" if sys.platform == "win32" else "macos" if sys.platform == "darwin" else None
        runnable = [case for case in cases if platform_name in case.platform]
        if not runnable:
            return {"ok": True, "status": "skipped", "cases": [case.model_dump() for case in cases], "platform": platform_name}
        from .smoke_runner import CanonicalSmokeExecutor

        executor = CanonicalSmokeExecutor(registry)
        results = [executor.run(case).model_dump() for case in runnable]
        ok = all(bool(result["ok"]) for result in results)
        return {"ok": ok, "status": "passed" if ok else "failed", "cases": results}
    except SmokeRegistryError as exc:
        return {"ok": False, "error": "invalid_smoke_registry", "message": str(exc)}


def main(argv: list[str] | None = None) -> None:
    result = execute(argv)
    _emit(result)
    raise SystemExit(0 if result.get("ok") else 1)


if __name__ == "__main__":
    main()
