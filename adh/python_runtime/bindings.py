from __future__ import annotations

import json
import secrets
import struct
import threading
from dataclasses import dataclass
from typing import Any, BinaryIO, Callable


class CapabilityError(RuntimeError):
    pass


@dataclass(frozen=True)
class CapabilityContext:
    session_id: str
    worker_generation: int
    cell_id: str
    token: str


class CapabilityClient:
    """Synchronous child-call client on a channel independent of worker control."""

    def __init__(self, reader: BinaryIO, writer: BinaryIO, context: CapabilityContext):
        self._reader = reader
        self._writer = writer
        self._context = context
        self._lock = threading.Lock()

    def call(self, method: str, params: dict[str, Any]) -> Any:
        request = {
            "id": "child_" + secrets.token_hex(12),
            "session_id": self._context.session_id,
            "worker_generation": self._context.worker_generation,
            "cell_id": self._context.cell_id,
            "capability_token": self._context.token,
            "method": method,
            "params": params,
        }
        with self._lock:
            _write_json(self._writer, request)
            response = _read_json(self._reader)
        if response.get("id") != request["id"]:
            raise CapabilityError("capability response correlation mismatch")
        if not response.get("ok", False):
            error = response.get("error") or {}
            raise CapabilityError(str(error.get("message", "capability call failed")))
        return response.get("result")


class ComputerBinding:
    def __init__(self, call: Callable[[str, dict[str, Any]], Any]):
        self._call = call

    def __getattr__(self, name: str) -> Callable[..., Any]:
        method = "computer." + name

        def invoke(*args: Any, **kwargs: Any) -> Any:
            if args:
                kwargs["__args__"] = list(args)
            return self._call(method, kwargs)

        return invoke


class AdhBindings:
    def __init__(self, capability: CapabilityClient | None = None):
        self._emitted: list[dict[str, Any]] = []
        self.computer = ComputerBinding(self._unavailable if capability is None else capability.call)

    def emit(self, value: Any, *, type: str = "json") -> None:
        if type not in {"text", "json", "image", "artifact"}:
            raise ValueError("unsupported emit type")
        self._emitted.append({"type": type, "value": value})

    @property
    def emitted(self) -> tuple[dict[str, Any], ...]:
        return tuple(self._emitted)

    @staticmethod
    def _unavailable(method: str, params: dict[str, Any]) -> Any:
        del method, params
        raise CapabilityError("no capability channel is bound to this worker")


def _read_exact(stream: BinaryIO, count: int) -> bytes:
    chunks = bytearray()
    while len(chunks) < count:
        part = stream.read(count - len(chunks))
        if not part:
            raise EOFError("unexpected EOF on capability channel")
        chunks.extend(part)
    return bytes(chunks)


def _read_json(stream: BinaryIO) -> dict[str, Any]:
    size = struct.unpack(">I", _read_exact(stream, 4))[0]
    if size > 16 * 1024 * 1024:
        raise CapabilityError("capability frame is too large")
    value = json.loads(_read_exact(stream, size))
    if not isinstance(value, dict):
        raise CapabilityError("capability frame must contain an object")
    return value


def _write_json(stream: BinaryIO, value: dict[str, Any]) -> None:
    payload = json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    stream.write(struct.pack(">I", len(payload)))
    stream.write(payload)
    stream.flush()
