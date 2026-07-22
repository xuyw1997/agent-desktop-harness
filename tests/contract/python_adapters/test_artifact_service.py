from __future__ import annotations

import hashlib
from pathlib import Path

import pytest

from adh.artifact_service import ArtifactService


class _ArtifactClient:
    def __init__(self, source: Path):
        self.source = source

    def request(self, method: str, params: dict[str, object]) -> dict[str, object]:
        assert method == "artifact.get"
        return {
            "id": params["artifact_id"],
            "kind": "image",
            "media_type": "image/bmp",
            "path": str(self.source),
            "size_bytes": self.source.stat().st_size,
            "sha256": None,
            "redacted": False,
            "truncated": False,
        }


def test_artifact_export_is_atomic_hashed_and_refuses_overwrite(tmp_path: Path) -> None:
    source = tmp_path / "source.bmp"
    source.write_bytes(b"artifact-payload")
    destination = tmp_path / "host" / "capture.bmp"
    service = ArtifactService(_ArtifactClient(source))

    result = service.export("artifact-1", destination)

    assert destination.read_bytes() == source.read_bytes()
    assert result["size_bytes"] == len(b"artifact-payload")
    assert result["sha256"] == hashlib.sha256(b"artifact-payload").hexdigest()
    with pytest.raises(FileExistsError):
        service.export("artifact-1", destination)
    source.write_bytes(b"replacement")
    service.export("artifact-1", destination, force=True)
    assert destination.read_bytes() == b"replacement"


def test_artifact_id_is_not_a_path(tmp_path: Path) -> None:
    source = tmp_path / "source.bmp"
    source.write_bytes(b"x")
    service = ArtifactService(_ArtifactClient(source))
    with pytest.raises(ValueError):
        service.get("../source.bmp")
