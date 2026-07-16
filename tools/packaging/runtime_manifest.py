from __future__ import annotations

import argparse
import hashlib
import json
import tomllib
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
RUNTIME_LOCK = ROOT / "packaging/python-runtime.lock.json"
BASE_LOCK = ROOT / "packaging/python-base-requirements.lock"
PROJECT = ROOT / "pyproject.toml"
DEFAULT_OUTPUT = ROOT / "packaging/runtime-manifest.dev.json"


def canonical_json(value: Any) -> bytes:
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode("utf-8")


def sha256_hex(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def read_json(path: Path) -> dict[str, Any]:
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict):
        raise ValueError(f"{path} must contain a JSON object")
    return value


def project_version() -> str:
    with PROJECT.open("rb") as stream:
        value = tomllib.load(stream)["project"]["version"]
    return str(value)


def identity_inputs(runtime_lock: dict[str, Any], base_lock: dict[str, Any]) -> dict[str, str]:
    return {
        "adh_version": project_version(),
        "architecture": str(runtime_lock["architecture"]),
        "base_packages_lock_sha256": sha256_hex(canonical_json(base_lock)),
        "platform": str(runtime_lock["platform"]),
        "provider_artifact_sha256": str(runtime_lock["upstream_sha256"]),
    }


def runtime_id(inputs: dict[str, str]) -> str:
    expected = {
        "adh_version", "platform", "architecture", "provider_artifact_sha256", "base_packages_lock_sha256"
    }
    if set(inputs) != expected:
        raise ValueError("runtime identity must contain exactly the five normative inputs")
    return "adh-runtime-sha256-" + sha256_hex(canonical_json(inputs))


def build_manifest() -> dict[str, Any]:
    runtime_lock = read_json(RUNTIME_LOCK)
    base_lock = read_json(BASE_LOCK)
    inputs = identity_inputs(runtime_lock, base_lock)
    manifest = {
        "runtime_id": runtime_id(inputs),
        "provider": runtime_lock["provider"],
        "provider_release": runtime_lock["provider_release"],
        "python_version": runtime_lock["python_version"],
        "python_abi": runtime_lock["python_abi"],
        "target": runtime_lock["target"],
        "artifact": runtime_lock["artifact"],
        "upstream_sha256": runtime_lock["upstream_sha256"],
        "adh_version": inputs["adh_version"],
        "base_packages_lock_sha256": inputs["base_packages_lock_sha256"],
        "channel_hermetic": True,
        "execution_trust_model": "host_enforced",
        "identity_inputs": inputs,
        "readiness": runtime_lock["readiness"],
    }
    forbidden = {"manifest_sha256", "payload_manifest_sha256", "archive_sha256"}
    if forbidden.intersection(manifest):
        raise AssertionError("runtime manifest cannot participate in its own identity")
    return manifest


def rendered_manifest() -> str:
    return json.dumps(build_manifest(), ensure_ascii=False, indent=2, sort_keys=True) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    content = rendered_manifest()
    if args.check:
        if not args.output.exists() or args.output.read_text(encoding="utf-8") != content:
            print(f"runtime manifest drift: {args.output}")
            return 1
    else:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(content, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
