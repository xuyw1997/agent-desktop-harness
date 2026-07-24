from __future__ import annotations

import json
import secrets
import struct
import threading
from dataclasses import dataclass
from typing import Any, BinaryIO, Callable, TYPE_CHECKING

from adh.sdk.errors import ADHError
from adh.sdk.models import WorkerChildRequest
from adh.sdk.protocol import error_info

if TYPE_CHECKING:
    from adh.ipc.windows_client import WindowsPipeClient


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

    def __init__(
        self,
        reader: BinaryIO | None,
        writer: BinaryIO | None,
        context: CapabilityContext,
        *,
        daemon_client: "WindowsPipeClient | None" = None,
    ):
        self._reader = reader
        self._writer = writer
        self._context = context
        self._daemon_client = daemon_client
        self._lock = threading.Lock()
        self.completed_action_count = 0
        self.child_event_ids: list[str] = []
        self.artifacts: list[dict[str, Any]] = []
        self._artifact_ids: set[str] = set()

    @classmethod
    def for_daemon(
        cls,
        client: "WindowsPipeClient",
        context: CapabilityContext,
    ) -> "CapabilityClient":
        return cls(None, None, context, daemon_client=client)

    def call(self, method: str, params: dict[str, Any]) -> Any:
        request = WorkerChildRequest(
            id="child_" + secrets.token_hex(12),
            session_id=self._context.session_id,
            worker_generation=self._context.worker_generation,
            cell_id=self._context.cell_id,
            capability_token=self._context.token,
            method=method,
            params=params,
        ).model_dump()
        with self._lock:
            if self._daemon_client is not None:
                raw = self._daemon_client.request("python.child", request)
                if not isinstance(raw, dict):
                    raise CapabilityError("daemon capability response must be an object")
                response = raw
            else:
                if self._reader is None or self._writer is None:
                    raise CapabilityError("capability transport is unavailable")
                _write_json(self._writer, request)
                response = _read_json(self._reader)
        if response.get("id") != request["id"]:
            raise CapabilityError("capability response correlation mismatch")
        if not response.get("ok", False):
            error = response.get("error") or {}
            if not isinstance(error, dict):
                raise CapabilityError("capability error must be an object")
            try:
                info = error_info(error)
            except (KeyError, TypeError, ValueError) as exception:
                raise CapabilityError("capability error did not match ErrorInfo") from exception
            raise ADHError(info)
        event_id = response.get("event_id")
        if event_id is not None:
            self.child_event_ids.append(str(event_id))
        if response.get("is_action", False):
            self.completed_action_count += 1
        result = response.get("result")
        self._collect_artifacts(result)
        return result

    def _collect_artifacts(self, result: Any) -> None:
        if not isinstance(result, dict):
            return
        artifacts = result.get("artifacts")
        if not isinstance(artifacts, list):
            return
        for artifact in artifacts:
            if not isinstance(artifact, dict):
                continue
            artifact_id = artifact.get("id")
            if not isinstance(artifact_id, str) or not artifact_id or artifact_id in self._artifact_ids:
                continue
            self._artifact_ids.add(artifact_id)
            self.artifacts.append(dict(artifact))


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


class _CapabilityComputerClient:
    def __init__(self, capability: Any):
        self._capability = capability

    def request(self, method: str, params: dict[str, Any]) -> Any:
        return self._capability.call(method, params)


class AdhBindings:
    def __init__(self, capability: CapabilityClient | None = None, session_id: str | None = None):
        self._emitted: list[dict[str, Any]] = []
        if capability is None:
            self.computer = ComputerBinding(self._unavailable)
        else:
            from adh.sdk.computer import Computer

            self.computer = Computer(_CapabilityComputerClient(capability), session_id)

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
