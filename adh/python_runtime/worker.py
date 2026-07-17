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
from typing import Any, BinaryIO

from adh.python_runtime.bindings import AdhBindings, CapabilityClient
from adh.python_runtime.cell_compiler import compile_cell, execute_compiled
from adh.python_runtime.serializer import SerializationError, ensure_json_value
from adh.sdk.errors import ADHError
from adh.sdk.models import CellRequest
from adh.sdk.protocol import cell_request

MAX_OUTPUT_CHARS = 64 * 1024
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

    def execute(self, request: CellRequest) -> dict[str, Any]:
        self._sequence += 1
        cell_id = f"cell_{self.generation}_{self._sequence:08}"
        started = time.monotonic()
        stdout = io.StringIO()
        stderr = io.StringIO()
        bindings = AdhBindings(self.capability)
        self.namespace["adh"] = bindings
        self.namespace["computer"] = bindings.computer
        self.namespace["session"] = self.session_id
        self.namespace["emit"] = bindings.emit
        status = "ok"
        error = None
        last_value: Any = None
        try:
            with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
                last_value = _execute_code(request.code, self.namespace, request.result_mode)
            last_value = ensure_json_value(last_value)
        except BaseException as exception:  # trusted cells intentionally expose normal Python failures
            status = "error"
            last_value = None
            traceback.print_exc(file=stderr)
            if isinstance(exception, ADHError):
                error = exception.info.model_dump()
            else:
                error = {
                    "code": "serialization_failed" if isinstance(exception, SerializationError) else "worker_crashed",
                    "message": f"{type(exception).__name__}: {exception}",
                    "recovery": None,
                    "retryable": False,
                    "details": {"exception_type": type(exception).__name__},
                }
        try:
            emitted = ensure_json_value(list(bindings.emitted))
        except SerializationError as exception:
            status = "error"
            last_value = None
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
            "completed_action_count": 0,
            "has_side_effects": False,
            "partial_effects": False,
            "last_value": last_value,
            "emitted": emitted,
            "stdout": stdout_value,
            "stderr": stderr_value,
            "stdout_truncated": stdout_truncated,
            "stderr_truncated": stderr_truncated,
            "child_event_ids": [],
            "artifacts": [],
            "duration_ms": max(0, int((time.monotonic() - started) * 1000)),
            "error": error,
        }


def _execute_code(code: str, namespace: dict[str, Any], result_mode: str) -> Any:
    compiled = compile_cell(code, capture_last=result_mode == "last_expression")
    return execute_compiled(compiled, namespace)


def _bounded(value: str) -> tuple[str, bool]:
    return (value[:MAX_OUTPUT_CHARS], True) if len(value) > MAX_OUTPUT_CHARS else (value, False)


def serve(reader: BinaryIO, writer: BinaryIO, worker: TrustedWorker) -> None:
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
        result = worker.execute(cell_request(raw))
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
