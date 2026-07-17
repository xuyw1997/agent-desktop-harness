from __future__ import annotations

import json
import re
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any


CASE_ID_RE = re.compile(r"^S[01]-\d{2}$")
CAPABILITY_RE = re.compile(r"^(computer|runtime|execution|robot|event_log|snapshot|windows|macos)\.[a-z0-9_.]+$")
TIMEOUT_RE = re.compile(r"^[1-9]\d*(?:ms|s|m)$")
PLATFORMS = {"windows", "macos"}
TIERS = {"S0", "S1"}


class SmokeRegistryError(ValueError):
    pass


@dataclass(frozen=True)
class SmokeCaseDefinition:
    id: str
    name: str
    tier: str
    platform: tuple[str, ...]
    capabilities: tuple[str, ...]
    fixture: str
    timeout: str
    cleanup: str
    script: str
    executor: str
    description: str
    resources: tuple[str, ...]

    @classmethod
    def from_dict(cls, value: dict[str, Any]) -> "SmokeCaseDefinition":
        required = {
            "id",
            "name",
            "tier",
            "platform",
            "capabilities",
            "fixture",
            "timeout",
            "cleanup",
            "script",
            "executor",
            "description",
        }
        missing = sorted(required - value.keys())
        if missing:
            raise SmokeRegistryError(f"case is missing fields: {', '.join(missing)}")
        return cls(
            id=str(value["id"]),
            name=str(value["name"]),
            tier=str(value["tier"]),
            platform=tuple(str(item) for item in value["platform"]),
            capabilities=tuple(str(item) for item in value["capabilities"]),
            fixture=str(value["fixture"]),
            timeout=str(value["timeout"]),
            cleanup=str(value["cleanup"]),
            script=str(value["script"]),
            executor=str(value["executor"]),
            description=str(value["description"]),
            resources=tuple(str(item) for item in value.get("resources", [])),
        )

    def model_dump(self) -> dict[str, Any]:
        result = asdict(self)
        result["platform"] = list(self.platform)
        result["capabilities"] = list(self.capabilities)
        result["resources"] = list(self.resources)
        return result


class SmokeRegistry:
    def __init__(
        self,
        path: Path,
        cases: tuple[SmokeCaseDefinition, ...],
        fixtures: dict[str, Any],
        cleanups: dict[str, Any],
    ):
        self.path = path.resolve()
        self.root = _repo_root(self.path)
        self.cases = cases
        self.fixtures = fixtures
        self.cleanups = cleanups

    @classmethod
    def default_path(cls) -> Path:
        return Path(__file__).resolve().parents[1] / "tests" / "smoke" / "cases.yaml"

    @classmethod
    def load(cls, path: Path | None = None) -> "SmokeRegistry":
        registry_path = (path or cls.default_path()).resolve()
        raw = _load_json_compatible_yaml(registry_path)
        if raw.get("version") != 1:
            raise SmokeRegistryError("cases.yaml version must be 1")
        raw_cases = raw.get("cases")
        if not isinstance(raw_cases, list):
            raise SmokeRegistryError("cases.yaml must contain a cases list")
        cases = tuple(SmokeCaseDefinition.from_dict(item) for item in raw_cases)
        fixture_path = registry_path.with_name(str(raw.get("fixtures", "fixtures.json")))
        cleanup_path = registry_path.with_name(str(raw.get("cleanups", "cleanups.json")))
        fixtures = _load_named_registry(fixture_path, "fixtures")
        cleanups = _load_named_registry(cleanup_path, "cleanups")
        registry = cls(registry_path, cases, fixtures, cleanups)
        issues = registry.validate()
        if issues:
            raise SmokeRegistryError("; ".join(issues))
        return registry

    def validate(self) -> list[str]:
        issues: list[str] = []
        seen: set[str] = set()
        for case in self.cases:
            prefix = case.id or "<missing-id>"
            if not CASE_ID_RE.fullmatch(case.id):
                issues.append(f"{prefix}: invalid id")
            if case.id in seen:
                issues.append(f"{prefix}: duplicate id")
            seen.add(case.id)
            if case.tier not in TIERS or not case.id.startswith(f"{case.tier}-"):
                issues.append(f"{prefix}: tier/id mismatch")
            if not case.platform or set(case.platform) - PLATFORMS:
                issues.append(f"{prefix}: invalid platform list")
            if not case.capabilities:
                issues.append(f"{prefix}: capabilities must not be empty")
            for capability in case.capabilities:
                if not CAPABILITY_RE.fullmatch(capability):
                    issues.append(f"{prefix}: invalid capability {capability}")
            if case.fixture not in self.fixtures:
                issues.append(f"{prefix}: unknown fixture {case.fixture}")
            if case.cleanup not in self.cleanups:
                issues.append(f"{prefix}: unknown cleanup {case.cleanup}")
            if not TIMEOUT_RE.fullmatch(case.timeout):
                issues.append(f"{prefix}: invalid timeout {case.timeout}")
            if case.executor not in {"python_cell", "runner_probe", "adapter_parity"}:
                issues.append(f"{prefix}: invalid executor {case.executor}")
            script_path = (self.root / case.script).resolve()
            if self.root not in script_path.parents:
                issues.append(f"{prefix}: script escapes repository root")
            elif not script_path.is_file():
                issues.append(f"{prefix}: script does not exist: {case.script}")
            else:
                try:
                    compile(script_path.read_text(encoding="utf-8"), str(script_path), "exec")
                except SyntaxError as exc:
                    issues.append(f"{prefix}: script syntax error: {exc.msg} at line {exc.lineno}")
            for resource in case.resources:
                resource_path = (self.root / resource).resolve()
                if self.root not in resource_path.parents:
                    issues.append(f"{prefix}: resource escapes repository root")
                elif not resource_path.is_file():
                    issues.append(f"{prefix}: resource does not exist: {resource}")
        return issues

    def list(self, platform: str | None = None, tier: str | None = None) -> list[SmokeCaseDefinition]:
        if platform is not None and platform not in PLATFORMS:
            raise SmokeRegistryError(f"unsupported platform: {platform}")
        if tier is not None:
            tier = tier.upper()
            if tier not in TIERS:
                raise SmokeRegistryError(f"unsupported tier: {tier}")
        return [
            case
            for case in self.cases
            if (platform is None or platform in case.platform) and (tier is None or case.tier == tier)
        ]

    def get(self, case_id: str) -> SmokeCaseDefinition:
        for case in self.cases:
            if case.id == case_id:
                return case
        raise SmokeRegistryError(f"unknown smoke case: {case_id}")

    def check_design_inventory(self, design_path: Path | None = None) -> list[str]:
        path = design_path or self.root / "docs" / "design" / "agent-computer-use-dev-smoke-cases.md"
        text = path.read_text(encoding="utf-8")
        documented = set(re.findall(r"^\| (S[01]-\d{2}) \|", text, flags=re.MULTILINE))
        registered = {case.id for case in self.cases}
        issues: list[str] = []
        if registered - documented:
            issues.append(f"missing from generated design table: {sorted(registered - documented)}")
        if documented - registered:
            issues.append(f"missing from registry: {sorted(documented - registered)}")
        return issues


def _load_json_compatible_yaml(path: Path) -> dict[str, Any]:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError as exc:
        raise SmokeRegistryError(f"registry file not found: {path}") from exc
    except json.JSONDecodeError as exc:
        raise SmokeRegistryError(
            f"{path} must use the JSON-compatible YAML subset: {exc.msg} at line {exc.lineno}"
        ) from exc
    if not isinstance(value, dict):
        raise SmokeRegistryError(f"{path} must contain an object")
    return value


def _load_named_registry(path: Path, key: str) -> dict[str, Any]:
    value = _load_json_compatible_yaml(path)
    items = value.get(key)
    if not isinstance(items, dict):
        raise SmokeRegistryError(f"{path} must contain an object named {key}")
    return items


def _repo_root(path: Path) -> Path:
    for parent in (path.parent, *path.parents):
        if (parent / "pyproject.toml").is_file():
            return parent.resolve()
    if path.parent.name == "smoke" and path.parent.parent.name == "tests":
        return path.parent.parent.parent.resolve()
    raise SmokeRegistryError(f"cannot locate repository root from {path}")
