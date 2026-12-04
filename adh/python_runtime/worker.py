from __future__ import annotations

import contextlib
import io
import json
import os
import struct
import sys
import time
import traceback
from pathlib import Path
from typing import Any, BinaryIO, Callable

from adh.python_runtime.bindings import AdhBindings, CapabilityClient, CapabilityContext
from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
from adh.python_runtime.cell_compiler import compile_cell, execute_compiled
from adh.python_runtime.serializer import SerializationError, ensure_json_value
from adh.sdk.errors import ADHError
from adh.sdk.models import CellRequest, WorkerCapabilityContext
from adh.sdk.protocol import VersionIdentity, worker_cell_request

MAX_OUTPUT_CHARS = 64 * 1024
MAX_EMITTED_BYTES = 32 * 1024
MAX_EMITTED_PREVIEW_CHARS = 2 * 1024
MAX_FRAME_BYTES = 16 * 1024 * 1024


class WorkerProtocolError(RuntimeError):
    pass


class TrustedWorker:
    """Persistent full-Python worker. This is a lifecycle boundary, not a sandbox."""

    def __init__(
        self,
        *,
        adh_version: str,
        runtime_id: str,
        session_id: str,
        generation: int,
        capability: CapabilityClient | None = None,
    ):
        self.adh_version = adh_version
        self.runtime_id = runtime_id
        self.session_id = session_id
        self.generation = generation
        self.capability = capability
        self.namespace: dict[str, Any] = {"__name__": "__adh_cell__"}
        self._sequence = 0

    def execute(
        self,
        request: CellRequest,
        *,
        cell_id: str | None = None,
        capability: CapabilityClient | None = None,
    ) -> dict[str, Any]:
        self._sequence += 1
        cell_id = cell_id or f"cell_{self.generation}_{self._sequence:08}"
        started = time.monotonic()
        stdout = io.StringIO()
        stderr = io.StringIO()
        active_capability = capability if capability is not None else self.capability
        bindings = AdhBindings(active_capability, self.session_id)
        self.namespace["adh"] = bindings
        self.namespace["computer"] = bindings.computer
        self.namespace["session"] = self.session_id
        self.namespace["emit"] = bindings.emit
        status = "ok"
        error = None
        try:
            with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
                _execute_code(request.code, self.namespace)
        except BaseException as exception:  # trusted cells intentionally expose normal Python failures
            status = "error"
            if isinstance(exception, ADHError):
                error = exception.info.model_dump()
            else:
                traceback.print_exc(file=stderr)
                error = {
                    "code": "serialization_failed" if isinstance(exception, SerializationError) else "cell_execution_failed",
                    "message": f"{type(exception).__name__}: {exception}",
                    "recovery": None,
                    "retryable": False,
                    "details": {"exception_type": type(exception).__name__},
                }
        emitted_truncated = False
        emitted_bytes = 2
        emitted_original_bytes = 2
        emitted_dropped_count = 0
        emitted_duplicate_count = 0
        emitted_preview = None
        emitted_overflow_artifact_id = None
        emitted_overflow_artifact_error = None
        full_emitted: list[dict[str, Any]] = []
        try:
            (
                emitted,
                emitted_truncated,
                emitted_bytes,
                emitted_original_bytes,
                emitted_dropped_count,
                emitted_duplicate_count,
                emitted_preview,
                full_emitted,
            ) = _bounded_emitted(bindings.emitted)
            if emitted_truncated and active_capability is not None:
                try:
                    artifact_result = active_capability.call(
                        "artifact.write_worker_json",
                        {"value": full_emitted},
                    )
                    artifacts = artifact_result.get("artifacts", [])
                    if artifacts and isinstance(artifacts[0], dict):
                        emitted_overflow_artifact_id = artifacts[0].get("id")
                except Exception as exception:
                    emitted_overflow_artifact_error = (
                        f"{type(exception).__name__}: {exception}"
                    )[:512]
        except SerializationError as exception:
            status = "error"
            emitted = []
            error = {
                "code": "serialization_failed",
                "message": f"SerializationError: {exception}",
                "recovery": None,
                "retryable": False,
                "details": {"exception_type": "SerializationError"},
            }
        stdout_value, stdout_truncated = _bounded(stdout.getvalue())
        stderr_value, stderr_truncated = _bounded(stderr.getvalue())
        return {
            "adh_version": self.adh_version,
            "runtime_id": self.runtime_id,
            "entry_adapter": request.entry_adapter,
            "session_id": self.session_id,
            "worker_generation": self.generation,
            "cell_id": cell_id,
            "status": status,
            "completed_action_count": getattr(active_capability, "completed_action_count", 0),
            "has_side_effects": getattr(active_capability, "completed_action_count", 0) > 0,
            "partial_effects": status != "ok" and getattr(active_capability, "completed_action_count", 0) > 0,
            "emitted": emitted,
            "emitted_truncated": emitted_truncated,
            "emitted_bytes": emitted_bytes,
            "emitted_original_bytes": emitted_original_bytes,
            "emitted_dropped_count": emitted_dropped_count,
            "emitted_duplicate_count": emitted_duplicate_count,
            "emitted_limit_bytes": MAX_EMITTED_BYTES,
            "emitted_preview": emitted_preview,
            "emitted_overflow_artifact_id": emitted_overflow_artifact_id,
            "emitted_overflow_artifact_error": emitted_overflow_artifact_error,
            "stdout": stdout_value,
            "stderr": stderr_value,
            "stdout_truncated": stdout_truncated,
            "stderr_truncated": stderr_truncated,
            "child_event_ids": list(getattr(active_capability, "child_event_ids", ())),
            "artifacts": ensure_json_value(list(getattr(active_capability, "artifacts", ()))),
            "duration_ms": max(0, int((time.monotonic() - started) * 1000)),
            "error": error,
        }


def _execute_code(code: str, namespace: dict[str, Any]) -> None:
    execute_compiled(compile_cell(code), namespace)


def _bounded(value: str) -> tuple[str, bool]:
    return (value[:MAX_OUTPUT_CHARS], True) if len(value) > MAX_OUTPUT_CHARS else (value, False)


def _compact_json_bytes(value: Any, *, canonical: bool = False) -> bytes:
    return json.dumps(
        value,
        ensure_ascii=False,
        allow_nan=False,
        separators=(",", ":"),
        sort_keys=canonical,
    ).encode("utf-8")


def _bounded_emitted(
    values: tuple[dict[str, Any], ...],
) -> tuple[list[dict[str, Any]], bool, int, int, int, int, str | None, list[dict[str, Any]]]:
    serialized = ensure_json_value(list(values))
    original_bytes = len(_compact_json_bytes(serialized))
    unique: list[dict[str, Any]] = []
    seen: set[bytes] = set()
    duplicate_count = 0
    for item in serialized:
        fingerprint = _compact_json_bytes(item, canonical=True)
        if fingerprint in seen:
            duplicate_count += 1
            continue
        seen.add(fingerprint)
        unique.append(item)

    kept: list[dict[str, Any]] = []
    used = 2
    dropped_count = 0
    for item in unique:
        item_size = len(_compact_json_bytes(item))
        added = item_size + (1 if kept else 0)
        if used + added <= MAX_EMITTED_BYTES:
            kept.append(item)
            used += added
        else:
            dropped_count += 1
    truncated = dropped_count > 0
    preview = (
        _compact_json_bytes(serialized).decode("utf-8")[:MAX_EMITTED_PREVIEW_CHARS]
        if truncated
        else None
    )
    return (
        kept,
        truncated,
        used,
        original_bytes,
        dropped_count,
        duplicate_count,
        preview,
        serialized,
    )


CapabilityFactory = Callable[[WorkerCapabilityContext], CapabilityClient]


def serve(
    reader: BinaryIO,
    writer: BinaryIO,
    worker: TrustedWorker,
    capability_factory: CapabilityFactory | None = None,
) -> None:
    while True:
        header = reader.read(4)
        if not header:
            return
        if len(header) != 4:
            raise WorkerProtocolError("unexpected EOF in worker frame header")
        size = struct.unpack(">I", header)[0]
        if size > MAX_FRAME_BYTES:
            raise WorkerProtocolError("worker frame is too large")
        payload = _read_exact(reader, size)
        raw = json.loads(payload)
        if not isinstance(raw, dict):
            raise WorkerProtocolError("worker request must be an object")
        envelope = worker_cell_request(raw)
        if envelope.capability.session_id != worker.session_id:
            raise WorkerProtocolError("worker request session_id does not match worker identity")
        if envelope.capability.worker_generation != worker.generation:
            raise WorkerProtocolError("worker request generation does not match worker identity")
        capability = (
            capability_factory(envelope.capability)
            if capability_factory is not None
            else worker.capability
        )
        result = worker.execute(
            envelope.request,
            cell_id=envelope.capability.cell_id,
            capability=capability,
        )
        encoded = json.dumps(result, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
        writer.write(struct.pack(">I", len(encoded)))
        writer.write(encoded)
        writer.flush()


def _read_exact(reader: BinaryIO, count: int) -> bytes:
    value = bytearray()
    while len(value) < count:
        chunk = reader.read(count - len(value))
        if not chunk:
            raise WorkerProtocolError("unexpected EOF in worker frame payload")
        value.extend(chunk)
    return bytes(value)


def _open_control_handle(name: str, mode: str) -> BinaryIO:
    value = os.environ.pop(name, None)
    if value is None:
        raise WorkerProtocolError(f"missing inherited {name}")
    if os.name != "nt":
        return os.fdopen(int(value), mode, buffering=0)
    import msvcrt

    flags = os.O_RDONLY if "r" in mode else os.O_WRONLY
    handle = int(value)
    os.set_handle_inheritable(handle, False)
    descriptor = msvcrt.open_osfhandle(handle, flags)
    return os.fdopen(descriptor, mode, buffering=0)


def main() -> int:
    manifest_path = Path(sys.executable).resolve().parent / "runtime-manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    session_id = os.environ.pop("ADH_WORKER_SESSION_ID", "")
    generation = int(os.environ.pop("ADH_WORKER_GENERATION", "0"))
    if not session_id or generation <= 0:
        raise WorkerProtocolError("worker session identity was not supplied by the daemon")
    control_pipe = os.environ.pop("ADH_CONTROL_PIPE", "")
    daemon_pipe = os.environ.pop("ADH_DAEMON_PIPE", "")
    if control_pipe:
        if not daemon_pipe:
            raise WorkerProtocolError("worker daemon pipe was not supplied")
        identity = VersionIdentity(
            str(manifest["adh_version"]), str(manifest["runtime_id"])
        )
        daemon_client = WindowsPipeClient(NamedPipeTransport(daemon_pipe), identity)

        def capability_factory(context: WorkerCapabilityContext) -> CapabilityClient:
            return CapabilityClient.for_daemon(
                daemon_client,
                CapabilityContext(
                    session_id=context.session_id,
                    worker_generation=context.worker_generation,
                    cell_id=context.cell_id,
                    token=context.capability_token,
                ),
            )

        with NamedPipeTransport(control_pipe).connect_stream() as stream:
            serve(stream, stream, TrustedWorker(
                adh_version=str(manifest["adh_version"]),
                runtime_id=str(manifest["runtime_id"]),
                session_id=session_id,
                generation=generation,
            ), capability_factory)
    else:
        reader = _open_control_handle("ADH_CONTROL_READ_HANDLE", "rb")
        writer = _open_control_handle("ADH_CONTROL_WRITE_HANDLE", "wb")
        serve(
            reader,
            writer,
            TrustedWorker(
                adh_version=str(manifest["adh_version"]),
                runtime_id=str(manifest["runtime_id"]),
                session_id=session_id,
                generation=generation,
            ),
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
