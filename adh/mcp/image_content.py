from __future__ import annotations

import base64
import binascii
import struct
import zlib
from pathlib import Path
from typing import Any


MAX_SOURCE_IMAGE_BYTES = 64 * 1024 * 1024
MAX_INLINE_IMAGE_BYTES = 16 * 1024 * 1024


class ImageTransportError(ValueError):
    pass


def image_content_for_result(structured: dict[str, Any]) -> tuple[dict[str, Any] | None, str | None]:
    artifact = _primary_image_artifact(structured)
    if artifact is None:
        return None, None
    artifact_id = str(artifact.get("id", ""))
    try:
        path_value = artifact.get("path")
        if not isinstance(path_value, str) or not path_value:
            raise ImageTransportError("screenshot artifact has no readable path")
        path = Path(path_value)
        if not path.is_absolute():
            raise ImageTransportError("screenshot artifact path is not absolute")
        size = path.stat().st_size
        if size > MAX_SOURCE_IMAGE_BYTES:
            raise ImageTransportError(
                f"screenshot artifact exceeds the {MAX_SOURCE_IMAGE_BYTES}-byte source limit"
            )
        payload = path.read_bytes()
        media_type = str(artifact.get("media_type") or "").lower()
        if media_type == "image/bmp" or payload[:2] == b"BM":
            payload = bmp_to_png(payload)
            media_type = "image/png"
        elif media_type == "image/png" and payload.startswith(b"\x89PNG\r\n\x1a\n"):
            pass
        elif media_type in {"image/jpeg", "image/gif", "image/webp"}:
            pass
        else:
            raise ImageTransportError(f"unsupported screenshot media type: {media_type or 'unknown'}")
        if len(payload) > MAX_INLINE_IMAGE_BYTES:
            raise ImageTransportError(
                f"encoded screenshot exceeds the {MAX_INLINE_IMAGE_BYTES}-byte inline limit"
            )
        block: dict[str, Any] = {
            "type": "image",
            "data": base64.b64encode(payload).decode("ascii"),
            "mimeType": media_type,
            "_meta": {"adh/artifactId": artifact_id},
        }
        snapshot_id = _snapshot_id_for_artifact(structured, artifact_id)
        if snapshot_id is not None:
            block["_meta"]["adh/snapshotId"] = snapshot_id
        return block, None
    except (OSError, ImageTransportError, struct.error, zlib.error) as exc:
        return None, f"Screenshot {artifact_id or '<unknown>'} was not inlined: {exc}. Continue with the textual tree fallback."


def _primary_image_artifact(structured: dict[str, Any]) -> dict[str, Any] | None:
    artifacts = structured.get("artifacts")
    if not isinstance(artifacts, list):
        return None
    for artifact in reversed(artifacts):
        if (
            isinstance(artifact, dict)
            and artifact.get("kind") == "image"
            and not bool(artifact.get("redacted", False))
        ):
            return artifact
    return None


def _snapshot_id_for_artifact(structured: dict[str, Any], artifact_id: str) -> str | None:
    emitted = structured.get("emitted")
    if not isinstance(emitted, list):
        return None
    for item in reversed(emitted):
        if not isinstance(item, dict):
            continue
        value = item.get("value")
        if isinstance(value, dict) and _contains_artifact_id(value.get("artifacts"), artifact_id):
            snapshot_id = value.get("snapshot_id")
            if isinstance(snapshot_id, str) and snapshot_id:
                return snapshot_id
    return None


def _contains_artifact_id(value: Any, artifact_id: str) -> bool:
    return isinstance(value, list) and any(
        isinstance(item, dict) and item.get("id") == artifact_id for item in value
    )


def bmp_to_png(payload: bytes) -> bytes:
    if len(payload) < 54 or payload[:2] != b"BM":
        raise ImageTransportError("invalid BMP header")
    pixel_offset = struct.unpack_from("<I", payload, 10)[0]
    dib_size = struct.unpack_from("<I", payload, 14)[0]
    if dib_size < 40 or len(payload) < 14 + dib_size:
        raise ImageTransportError("unsupported BMP DIB header")
    width = struct.unpack_from("<i", payload, 18)[0]
    signed_height = struct.unpack_from("<i", payload, 22)[0]
    planes, bits_per_pixel = struct.unpack_from("<HH", payload, 26)
    compression = struct.unpack_from("<I", payload, 30)[0]
    if width <= 0 or signed_height == 0 or planes != 1:
        raise ImageTransportError("invalid BMP dimensions or plane count")
    if bits_per_pixel not in {24, 32} or compression != 0:
        raise ImageTransportError("only uncompressed 24-bit and 32-bit BMP screenshots are supported")
    height = abs(signed_height)
    row_stride = ((width * bits_per_pixel + 31) // 32) * 4
    required = pixel_offset + row_stride * height
    if required > len(payload):
        raise ImageTransportError("BMP pixel payload is truncated")
    rows = range(height) if signed_height < 0 else range(height - 1, -1, -1)
    raw = bytearray()
    for row_index in rows:
        row = payload[pixel_offset + row_index * row_stride : pixel_offset + (row_index + 1) * row_stride]
        raw.append(0)
        for offset in range(0, width * (bits_per_pixel // 8), bits_per_pixel // 8):
            blue, green, red = row[offset : offset + 3]
            raw.extend((red, green, blue))
    signature = b"\x89PNG\r\n\x1a\n"
    # Windows BI_RGB screenshots do not guarantee a meaningful alpha byte.
    # Encode RGB so PrintWindow frames with zeroed alpha remain visible.
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return signature + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + _png_chunk(b"IEND", b"")


def _png_chunk(kind: bytes, data: bytes) -> bytes:
    checksum = binascii.crc32(kind)
    checksum = binascii.crc32(data, checksum) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", checksum)


__all__ = [
    "ImageTransportError",
    "MAX_INLINE_IMAGE_BYTES",
    "MAX_SOURCE_IMAGE_BYTES",
    "bmp_to_png",
    "image_content_for_result",
]
