from __future__ import annotations

import hashlib
import os
import shutil
from pathlib import Path
from typing import Any

from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
from adh.ipc.windows_locator import resolve_dev_endpoint


class ArtifactService:
    def __init__(self, client: WindowsPipeClient | None = None):
        if client is None:
            endpoint = resolve_dev_endpoint()
            client = WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity)
        self._client = client

    def get(self, artifact_id: str) -> dict[str, Any]:
        if not artifact_id or any(character in artifact_id for character in "/\\"):
            raise ValueError("artifact_id must be an opaque id, not a path")
        value = self._client.request("artifact.get", {"artifact_id": artifact_id})
        if not isinstance(value, dict):
            raise TypeError("artifact.get response must be an object")
        return value

    def export(
        self,
        artifact_id: str,
        output: str | Path,
        *,
        force: bool = False,
    ) -> dict[str, Any]:
        artifact = self.get(artifact_id)
        source_value = artifact.get("path")
        if not isinstance(source_value, str) or not source_value:
            raise OSError("artifact has no readable local path")
        source = Path(source_value).resolve(strict=True)
        destination = Path(output).expanduser().resolve()
        existed_before = destination.exists()
        if existed_before and not force:
            raise FileExistsError(f"output already exists: {destination}; pass --force to replace it")
        destination.parent.mkdir(parents=True, exist_ok=True)
        temporary = destination.with_name(destination.name + f".adh-tmp-{os.getpid()}")
        try:
            with source.open("rb") as reader, temporary.open("wb") as writer:
                shutil.copyfileobj(reader, writer, length=1024 * 1024)
                writer.flush()
                os.fsync(writer.fileno())
            if destination.exists() and not force:
                raise FileExistsError(f"output already exists: {destination}; pass --force to replace it")
            os.replace(temporary, destination)
        finally:
            temporary.unlink(missing_ok=True)
        digest = hashlib.sha256()
        with destination.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        return {
            "ok": True,
            "artifact": artifact,
            "exported_path": str(destination),
            "size_bytes": destination.stat().st_size,
            "sha256": digest.hexdigest(),
            "overwritten": existed_before,
        }


__all__ = ["ArtifactService"]
