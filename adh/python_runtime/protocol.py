from __future__ import annotations

import struct

from adh.sdk.models import CellRequest, CellResult
from adh.sdk.protocol import cell_request, cell_result, decode_json, encode_json

MAX_FRAME_BYTES = 16 * 1024 * 1024


class FramingError(ValueError):
    pass


def encode_frame(value: CellRequest | CellResult) -> bytes:
    payload = encode_json(value)
    if len(payload) > MAX_FRAME_BYTES:
        raise FramingError(f"frame exceeds {MAX_FRAME_BYTES} bytes")
    return struct.pack(">I", len(payload)) + payload


class FrameDecoder:
    def __init__(self, *, max_frame_bytes: int = MAX_FRAME_BYTES):
        if max_frame_bytes <= 0:
            raise ValueError("max_frame_bytes must be positive")
        self._maximum = max_frame_bytes
        self._buffer = bytearray()

    def feed(self, data: bytes) -> list[CellRequest | CellResult]:
        self._buffer.extend(data)
        frames: list[CellRequest | CellResult] = []
        while len(self._buffer) >= 4:
            size = struct.unpack(">I", self._buffer[:4])[0]
            if size > self._maximum:
                self._buffer.clear()
                raise FramingError(f"declared frame exceeds {self._maximum} bytes")
            if len(self._buffer) < size + 4:
                break
            payload = bytes(self._buffer[4 : size + 4])
            del self._buffer[: size + 4]
            value = decode_json(payload)
            if not isinstance(value, dict):
                raise FramingError("worker frame must contain a JSON object")
            if "code" in value and "status" not in value:
                frames.append(cell_request(value))
            elif "status" in value and "cell_id" in value:
                frames.append(cell_result(value))
            else:
                raise FramingError("unknown worker frame DTO")
        return frames

    def finish(self) -> None:
        if self._buffer:
            self._buffer.clear()
            raise FramingError("unexpected EOF in worker frame")
