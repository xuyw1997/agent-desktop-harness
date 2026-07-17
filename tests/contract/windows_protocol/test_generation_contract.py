from __future__ import annotations

import json
import re
import tomllib
from pathlib import Path

import jsonschema

from adh.sdk.readiness import doctor_public_api_details
from tools.codegen.generate_windows_capabilities import generated_outputs
from tools.codegen.generate_error_codes import generated_outputs as generated_error_outputs
from tools.packaging.runtime_manifest import (
    BASE_LOCK,
    RUNTIME_LOCK,
    build_manifest,
    canonical_json,
    identity_inputs,
    read_json,
    rendered_manifest,
    runtime_id,
)

ROOT = Path(__file__).resolve().parents[3]


def test_capability_generated_files_have_no_drift() -> None:
    outputs = generated_outputs()
    paths = {
        "python": ROOT / "adh/sdk/_generated_capabilities.py",
        "rust": ROOT / "native/windows/crates/adh-protocol/src/generated_capabilities.rs",
        "docs": ROOT / "docs/reference/windows-capability-inventory.md",
        "fixture": ROOT / "tests/contract/windows_protocol/fixtures/capability_inventory.json",
    }
    for name, content in outputs.items():
        assert paths[name].read_text(encoding="utf-8") == content
    fixture = json.loads(paths["fixture"].read_text(encoding="utf-8"))
    assert doctor_public_api_details() == {
        "ready_methods": fixture["ready_methods"],
        "unavailable_methods": fixture["unavailable_methods"],
        "ready_options": fixture["ready_options"],
        "unavailable_options": fixture["unavailable_options"],
    }
    with (ROOT / "pyproject.toml").open("rb") as stream:
        assert fixture["adh_version"] == tomllib.load(stream)["project"]["version"]


def test_error_codes_are_generated_and_session_codes_stable() -> None:
    outputs = generated_error_outputs()
    paths = {
        "python": ROOT / "adh/sdk/_generated_error_codes.py",
        "rust": ROOT / "native/windows/crates/adh-protocol/src/generated_error_codes.rs",
        "fixture": ROOT / "tests/contract/windows_protocol/fixtures/error_codes.json",
    }
    for name, content in outputs.items():
        assert paths[name].read_text(encoding="utf-8") == content
    codes = json.loads(paths["fixture"].read_text(encoding="utf-8"))
    assert "session_busy" in codes
    assert "session_not_found" in codes


def test_lock_and_baseline_schemas() -> None:
    pairs = [
        (ROOT / "packaging/python-runtime.lock.json", ROOT / "packaging/schemas/python-runtime-lock.schema.json"),
        (ROOT / "packaging/python-base-requirements.lock", ROOT / "packaging/schemas/python-base-lock.schema.json"),
        (ROOT / "packaging/windows-baseline.json", ROOT / "packaging/schemas/release-metadata.schema.json"),
    ]
    for document_path, schema_path in pairs:
        document = json.loads(document_path.read_text(encoding="utf-8"))
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
        jsonschema.Draft202012Validator(schema).validate(document)
    doctor = json.loads(
        (ROOT / "tests/contract/windows_protocol/fixtures/doctor_native_only.json").read_text(encoding="utf-8")
    )
    doctor_schema = json.loads(
        (ROOT / "packaging/schemas/doctor-report.schema.json").read_text(encoding="utf-8")
    )
    jsonschema.Draft202012Validator(doctor_schema).validate(doctor)


def test_runtime_identity_uses_exactly_five_canonical_inputs() -> None:
    runtime_lock = read_json(RUNTIME_LOCK)
    base_lock = read_json(BASE_LOCK)
    inputs = identity_inputs(runtime_lock, base_lock)
    assert set(inputs) == {
        "adh_version", "platform", "architecture", "provider_artifact_sha256", "base_packages_lock_sha256"
    }
    assert len(runtime_id(inputs)) == len("adh-runtime-sha256-") + 64

    reverse_order = dict(reversed(list(inputs.items())))
    assert canonical_json(inputs) == canonical_json(reverse_order)
    assert runtime_id(inputs) == runtime_id(reverse_order)


def test_manifest_is_deterministic_ready_and_non_recursive() -> None:
    manifest = build_manifest()
    assert (ROOT / "packaging/runtime-manifest.dev.json").read_text(encoding="utf-8") == rendered_manifest()
    assert manifest["readiness"] == {"state": "ready", "reason": None}
    assert manifest["runtime_id"] == runtime_id(manifest["identity_inputs"])
    assert not {"manifest_sha256", "payload_manifest_sha256", "archive_sha256"}.intersection(manifest)


def test_base_lock_direct_dependencies_match_pyproject() -> None:
    with (ROOT / "pyproject.toml").open("rb") as stream:
        project = tomllib.load(stream)["project"]
    declared = {
        re.split(r"[<>=!~\[]", requirement, maxsplit=1)[0].strip().lower().replace("_", "-")
        for requirement in project["dependencies"]
    }
    locked = {item["name"] for item in read_json(BASE_LOCK)["packages"] if item["direct"]}
    assert locked == declared


def test_base_lock_is_complete_hashed_and_sorted() -> None:
    packages = read_json(BASE_LOCK)["packages"]
    assert [item["name"] for item in packages] == sorted(item["name"] for item in packages)
    assert all(item["sha256"] for item in packages)
    assert all(len(value) == 64 for item in packages for value in item["sha256"])


def test_windows_alpha_baseline_is_explicit() -> None:
    baseline = read_json(ROOT / "packaging/windows-baseline.json")
    assert baseline["minimum_windows_build"] == 26100
    assert baseline["rust_target"] == "x86_64-pc-windows-msvc"
    assert baseline["crt_linkage"] == "static"
    assert baseline["native_dependencies"] == "app-local"
    assert baseline["arm64"] == {"readiness": "unavailable", "reason": "not_in_windows_alpha"}
