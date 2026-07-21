from __future__ import annotations

import ctypes
import struct
import threading
import uuid
from collections.abc import Callable
from ctypes import wintypes
from typing import Protocol

from adh.sdk.errors import ADHError, ErrorInfo
from adh.sdk.models import JSONValue
from adh.sdk.protocol import RequestEnvelope, VersionIdentity, decode_response, encode_json


class Transport(Protocol):
    def exchange(self, request: bytes, timeout_ms: int) -> bytes: ...


class FakeTransport:
    def __init__(self, handler: Callable[[bytes, int], bytes]):
        self._handler = handler

    def exchange(self, request: bytes, timeout_ms: int) -> bytes:
        return self._handler(request, timeout_ms)


class NamedPipeTransport:
    """One request per user/session-scoped Windows named-pipe connection."""

    def __init__(self, pipe_name: str):
        if not pipe_name.startswith(r"\\.\pipe\adh-"):
            raise ValueError("pipe_name must be an ADH local named pipe")
        self.pipe_name = pipe_name

    def exchange(self, request: bytes, timeout_ms: int) -> bytes:
        if timeout_ms <= 0:
            raise ValueError("timeout_ms must be greater than zero")
        if len(request) > 0xFFFFFFFF:
            raise ValueError("request frame is too large")
        handle = self._open(timeout_ms)
        try:
            self._write_all(handle, struct.pack(">I", len(request)) + request)
            size = struct.unpack(">I", self._read_exact(handle, 4))[0]
            if size > 16 * 1024 * 1024:
                raise OSError("daemon response frame exceeds 16 MiB")
            return self._read_exact(handle, size)
        finally:
            self._close(handle)

    def connect_stream(self, timeout_ms: int = 5_000) -> "NamedPipeStream":
        """Open one persistent full-duplex connection for internal worker control."""
        return NamedPipeStream(self._open(timeout_ms))

    def _open(self, timeout_ms: int) -> wintypes.HANDLE:
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        GENERIC_READ = 0x80000000
        GENERIC_WRITE = 0x40000000
        OPEN_EXISTING = 3
        INVALID_HANDLE_VALUE = ctypes.c_void_p(-1).value
        kernel32.CreateFileW.argtypes = [
            wintypes.LPCWSTR,
            wintypes.DWORD,
            wintypes.DWORD,
            ctypes.c_void_p,
            wintypes.DWORD,
            wintypes.DWORD,
            wintypes.HANDLE,
        ]
        kernel32.CreateFileW.restype = wintypes.HANDLE
        kernel32.WaitNamedPipeW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD]
        kernel32.WaitNamedPipeW.restype = wintypes.BOOL
        for attempt in range(2):
            handle = kernel32.CreateFileW(
                self.pipe_name, GENERIC_READ | GENERIC_WRITE, 0, None, OPEN_EXISTING, 0, None
            )
            if handle != INVALID_HANDLE_VALUE:
                return handle
            error = ctypes.get_last_error()
            if attempt == 0 and error == 231 and kernel32.WaitNamedPipeW(self.pipe_name, timeout_ms):
                continue
            if error in {2, 231}:
                raise TimeoutError(f"ADH named pipe is unavailable: {self.pipe_name}")
            raise ctypes.WinError(error)
        raise TimeoutError(f"ADH named pipe is unavailable: {self.pipe_name}")

    @staticmethod
    def _read_exact(handle: wintypes.HANDLE, size: int) -> bytes:
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.ReadFile.argtypes = [
            wintypes.HANDLE,
            ctypes.c_void_p,
            wintypes.DWORD,
            ctypes.POINTER(wintypes.DWORD),
            ctypes.c_void_p,
        ]
        kernel32.ReadFile.restype = wintypes.BOOL
        output = bytearray()
        while len(output) < size:
            remaining = size - len(output)
            buffer = ctypes.create_string_buffer(remaining)
            read = wintypes.DWORD()
            if not kernel32.ReadFile(handle, buffer, remaining, ctypes.byref(read), None):
                raise ctypes.WinError(ctypes.get_last_error())
            if read.value == 0:
                raise EOFError("named pipe closed before the frame completed")
            output.extend(buffer.raw[: read.value])
        return bytes(output)

    @staticmethod
    def _write_all(handle: wintypes.HANDLE, payload: bytes) -> None:
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.WriteFile.argtypes = [
            wintypes.HANDLE,
            ctypes.c_void_p,
            wintypes.DWORD,
            ctypes.POINTER(wintypes.DWORD),
            ctypes.c_void_p,
        ]
        kernel32.WriteFile.restype = wintypes.BOOL
        offset = 0
        while offset < len(payload):
            written = wintypes.DWORD()
            chunk = payload[offset:]
            buffer = ctypes.create_string_buffer(chunk)
            if not kernel32.WriteFile(handle, buffer, len(chunk), ctypes.byref(written), None):
                raise ctypes.WinError(ctypes.get_last_error())
            if written.value == 0:
                raise OSError("named pipe wrote zero bytes")
            offset += written.value

    @staticmethod
    def _close(handle: wintypes.HANDLE) -> None:
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        kernel32.CloseHandle.restype = wintypes.BOOL
        kernel32.CloseHandle(handle)


class NamedPipeStream:
    """Minimal unbuffered binary stream over one connected Windows named pipe."""

    def __init__(self, handle: wintypes.HANDLE):
        self._handle = handle
        self._closed = False

    def read(self, size: int) -> bytes:
        if self._closed:
            return b""
        return NamedPipeTransport._read_exact(self._handle, size)

    def write(self, payload: bytes) -> int:
        if self._closed:
            raise OSError("named pipe stream is closed")
        NamedPipeTransport._write_all(self._handle, payload)
        return len(payload)

    @staticmethod
    def flush() -> None:
        return None

    def close(self) -> None:
        if not self._closed:
            self._closed = True
            NamedPipeTransport._close(self._handle)

    def __enter__(self) -> "NamedPipeStream":
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


class WindowsPipeClient:
    """Synchronous protocol client over fake or real Stage 2 transports."""

    def __init__(self, transport: Transport, identity: VersionIdentity):
        self._transport = transport
        self.identity = identity
        self._counter = 0
        self._counter_lock = threading.Lock()

    def _next_id(self) -> str:
        with self._counter_lock:
            self._counter += 1
            return f"cmd_{self._counter:06d}_{uuid.uuid4().hex[:8]}"

    def request(self, method: str, params: dict[str, JSONValue] | None = None, *, timeout_ms: int = 30_000) -> JSONValue:
        if timeout_ms <= 0:
            raise ValueError("timeout_ms must be greater than zero")
        request_id = self._next_id()
        envelope = RequestEnvelope(
            id=request_id,
            adh_version=self.identity.adh_version,
            runtime_id=self.identity.runtime_id,
            method=method,
            params=params or {},
        )
        try:
            raw_response = self._transport.exchange(encode_json(envelope), timeout_ms)
        except TimeoutError as exc:
            raise ADHError(ErrorInfo(
                code="timeout", message=f"Timed out calling {method}.", recovery="retry", retryable=True,
                details={"method": method, "timeout_ms": timeout_ms},
            )) from exc
        response = decode_response(raw_response)
        if response.id != request_id:
            raise ADHError(ErrorInfo(
                code="protocol_correlation_mismatch", message="Response id did not match the request id.",
                recovery="restart_daemon", retryable=True,
                details={"expected": request_id, "actual": response.id},
            ))
        self.identity.validate_peer(VersionIdentity(response.adh_version, response.runtime_id))
        if not response.ok:
            assert response.error is not None
            raise ADHError(response.error)
        return response.result
