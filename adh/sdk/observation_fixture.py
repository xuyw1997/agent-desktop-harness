from __future__ import annotations

import hashlib
import json
import os
import shutil
import tempfile
import time
from collections.abc import Mapping
from pathlib import Path
from typing import Any

from jsonschema import Draft202012Validator

from .models import JSONValue, ArtifactRef, Observation


FIXTURE_FILE_NAME = "observation.fixture.json"
FIXTURE_SCHEMA_ID = "https://adh.local/schemas/observation-fixture-v1.schema.json"

_FIXTURE_SCHEMA_V1: dict[str, Any] = {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "$id": FIXTURE_SCHEMA_ID,
    "type": "object",
    "additionalProperties": False,
    "required": [
        "$schema",
        "schema_version",
        "fixture_type",
        "actionable",
        "observation",
    ],
    "properties": {
        "$schema": {"const": FIXTURE_SCHEMA_ID},
        "schema_version": {"const": 1},
        "fixture_type": {"const": "adh.observation"},
        "actionable": {"const": False},
        "observation": {
            "type": "object",
            "required": [
                "session_id",
                "snapshot_id",
                "platform",
                "window",
                "screen",
                "tree",
                "elements",
                "element_count",
                "raw_node_count",
                "text_truncated",
                "artifacts",
                "structure_stable",
                "capture_attempts",
            ],
            "properties": {
                "session_id": {"type": "string", "minLength": 1},
                "snapshot_id": {"type": "string", "minLength": 1},
                "platform": {"enum": ["windows", "macos"]},
                "window": {"type": "object"},
                "screen": {"type": ["object", "null"]},
                "tree": {"type": ["string", "null"]},
                "elements": {"type": "array", "items": {"type": "object"}},
                "element_count": {"type": "integer", "minimum": 0},
                "raw_node_count": {"type": "integer", "minimum": 0},
                "text_truncated": {"type": "boolean"},
                "artifacts": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "additionalProperties": False,
                        "required": [
                            "id",
                            "kind",
                            "media_type",
                            "path",
                            "size_bytes",
                            "sha256",
                            "redacted",
                            "truncated",
                        ],
                        "properties": {
                            "id": {"type": "string", "minLength": 1},
                            "kind": {
                                "enum": ["image", "tree", "jsonl", "text", "file"]
                            },
                            "media_type": {"type": ["string", "null"]},
                            "path": {"type": "string", "minLength": 1},
                            "size_bytes": {"type": "integer", "minimum": 0},
                            "sha256": {"type": "string", "pattern": "^[0-9a-f]{64}$"},
                            "redacted": {"type": "boolean"},
                            "truncated": {"type": "boolean"},
                        },
                    },
                },
                "structure_stable": {"type": ["boolean", "null"]},
                "capture_attempts": {"type": "integer", "minimum": 0},
                "capture_scope": {"const": "window"},
                "capture_failures": {"type": "array", "items": {"type": "object"}},
            },
        },
    },
}


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _replace_directory(staging: Path, target: Path) -> None:
    for attempt in range(5):
        try:
            os.replace(staging, target)
            return
        except PermissionError:
            if attempt == 4:
                raise
            time.sleep(0.05 * (attempt + 1))


def _resolve_destination(destination: str | Path, output_root: str | Path) -> tuple[Path, Path]:
    root = Path(output_root).expanduser().resolve(strict=True)
    if not root.is_dir():
        raise ValueError(f"observation fixture output_root is not a directory: {root}")
    requested = Path(destination).expanduser()
    target = (root / requested).resolve() if not requested.is_absolute() else requested.resolve()
    try:
        relative = target.relative_to(root)
    except ValueError as exc:
        raise ValueError(f"observation fixture destination is outside output_root: {target}") from exc
    if relative == Path("."):
        raise ValueError("observation fixture destination must be below output_root")
    if target.exists():
        raise FileExistsError(f"observation fixture destination already exists: {target}")
    target.parent.mkdir(parents=True, exist_ok=True)
    resolved_parent = target.parent.resolve(strict=True)
    try:
        resolved_parent.relative_to(root)
    except ValueError as exc:
        raise ValueError(
            f"observation fixture destination parent is outside output_root: {resolved_parent}"
        ) from exc
    return target, root


def _artifact_extension(artifact: ArtifactRef, source: Path) -> str:
    if source.suffix:
        return source.suffix.lower()
    return {
        "image/bmp": ".bmp",
        "image/png": ".png",
        "application/json": ".json",
        "application/x-ndjson": ".jsonl",
        "text/plain": ".txt",
    }.get(artifact.media_type or "", ".bin")


def _full_tree_payload(observation: Observation) -> Mapping[str, Any] | None:
    for artifact in observation.artifacts:
        if artifact.kind != "tree" or artifact.path is None:
            continue
        source = Path(artifact.path).expanduser().resolve(strict=True)
        try:
            payload = json.loads(source.read_text(encoding="utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise ValueError(f"tree artifact is not valid UTF-8 JSON: {source}") from exc
        if not isinstance(payload, Mapping) or not isinstance(payload.get("elements"), list):
            raise ValueError(f"tree artifact does not contain a full elements array: {source}")
        return payload
    if observation.text_truncated:
        raise ValueError("a truncated observation requires its full tree artifact")
    return None


def _copy_artifacts(observation: Observation, staging: Path) -> list[dict[str, JSONValue]]:
    exported: list[dict[str, JSONValue]] = []
    artifact_dir = staging / "artifacts"
    if observation.artifacts:
        artifact_dir.mkdir()
    for index, artifact in enumerate(observation.artifacts):
        if artifact.path is None:
            raise ValueError(f"observation artifact has no local path: {artifact.id}")
        try:
            source = Path(artifact.path).expanduser().resolve(strict=True)
        except FileNotFoundError as exc:
            raise FileNotFoundError(
                f"observation artifact is unavailable: {artifact.id}"
            ) from exc
        if not source.is_file():
            raise ValueError(f"observation artifact is not a file: {artifact.id}")
        relative = Path("artifacts") / f"{index:03d}-{artifact.kind}{_artifact_extension(artifact, source)}"
        target = staging / relative
        shutil.copyfile(source, target)
        size = target.stat().st_size
        checksum = _sha256(target)
        if artifact.size_bytes is not None and artifact.size_bytes != size:
            raise ValueError(f"observation artifact size changed before export: {artifact.id}")
        if artifact.sha256 is not None and artifact.sha256.casefold() != checksum:
            raise ValueError(f"observation artifact checksum changed before export: {artifact.id}")
        exported.append({
            "id": artifact.id,
            "kind": artifact.kind,
            "media_type": artifact.media_type,
            "path": relative.as_posix(),
            "size_bytes": size,
            "sha256": checksum,
            "redacted": artifact.redacted,
            "truncated": artifact.truncated,
        })
    return exported


def export_observation_fixture(
    observation: Observation,
    destination: str | Path,
    *,
    output_root: str | Path,
) -> str:
    """Export an inert, self-contained observation fixture without observing again."""
    if not isinstance(observation, Observation):
        raise TypeError("observation must be an Observation")
    target, _ = _resolve_destination(destination, output_root)
    staging = Path(tempfile.mkdtemp(prefix=f".{target.name}.tmp-", dir=target.parent))
    try:
        observation_data = observation.model_dump(mode="json")
        full_tree = _full_tree_payload(observation)
        if full_tree is not None:
            elements = full_tree["elements"]
            observation_data["elements"] = elements
            observation_data["element_count"] = len(elements)
            observation_data["raw_node_count"] = int(
                full_tree.get("raw_node_count", observation.raw_node_count)
            )
        observation_data["artifacts"] = _copy_artifacts(observation, staging)
        manifest: dict[str, JSONValue] = {
            "$schema": FIXTURE_SCHEMA_ID,
            "schema_version": 1,
            "fixture_type": "adh.observation",
            "actionable": False,
            "observation": observation_data,
        }
        Draft202012Validator(_FIXTURE_SCHEMA_V1).validate(manifest)
        (staging / FIXTURE_FILE_NAME).write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )
        _replace_directory(staging, target)
    except Exception:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    return str((target / FIXTURE_FILE_NAME).resolve())


def _manifest_path(path: str | Path) -> tuple[Path, Path]:
    candidate = Path(path).expanduser().resolve(strict=True)
    manifest = candidate / FIXTURE_FILE_NAME if candidate.is_dir() else candidate
    if manifest.name != FIXTURE_FILE_NAME or not manifest.is_file():
        raise ValueError(f"observation fixture manifest was not found: {manifest}")
    return manifest, manifest.parent.resolve(strict=True)


def load_observation_fixture(path: str | Path) -> dict[str, JSONValue]:
    """Load and verify inert fixture data without creating live SDK references."""
    manifest_path, root = _manifest_path(path)
    try:
        value = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"observation fixture is not valid UTF-8 JSON: {manifest_path}") from exc
    if not isinstance(value, dict):
        raise ValueError("observation fixture manifest must be a JSON object")
    Draft202012Validator(_FIXTURE_SCHEMA_V1).validate(value)
    observation = value["observation"]
    if not isinstance(observation, dict):
        raise ValueError("observation fixture observation must be an object")
    artifacts = observation["artifacts"]
    if not isinstance(artifacts, list):
        raise ValueError("observation fixture artifacts must be an array")
    for artifact in artifacts:
        if not isinstance(artifact, dict):
            raise ValueError("observation fixture artifact must be an object")
        relative = Path(str(artifact["path"]))
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError(f"observation fixture artifact path is not relative: {relative}")
        target = (root / relative).resolve(strict=True)
        try:
            target.relative_to(root)
        except ValueError as exc:
            raise ValueError(
                f"observation fixture artifact escapes the fixture directory: {relative}"
            ) from exc
        if not target.is_file():
            raise ValueError(f"observation fixture artifact is not a file: {relative}")
        if target.stat().st_size != int(artifact["size_bytes"]):
            raise ValueError(f"observation fixture artifact size mismatch: {relative}")
        if _sha256(target) != str(artifact["sha256"]):
            raise ValueError(f"observation fixture artifact checksum mismatch: {relative}")
    return value


__all__ = [
    "FIXTURE_FILE_NAME",
    "FIXTURE_SCHEMA_ID",
    "export_observation_fixture",
    "load_observation_fixture",
]
