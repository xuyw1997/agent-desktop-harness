from __future__ import annotations

import dataclasses
import json
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any


class SerializationError(TypeError):
    pass


def serialize_value(value: Any, *, maximum_depth: int = 20) -> Any:
    return _serialize(value, depth=0, maximum_depth=maximum_depth)


def _serialize(value: Any, *, depth: int, maximum_depth: int) -> Any:
    if depth > maximum_depth:
        raise SerializationError("result exceeds the maximum serialization depth")
    if value is None or isinstance(value, (bool, int, float, str)):
        return value
    if isinstance(value, Path):
        return str(value)
    if hasattr(value, "model_dump_for_emit"):
        return _serialize(value.model_dump_for_emit(), depth=depth + 1, maximum_depth=maximum_depth)
    if hasattr(value, "model_dump"):
        return _serialize(value.model_dump(), depth=depth + 1, maximum_depth=maximum_depth)
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return _serialize(dataclasses.asdict(value), depth=depth + 1, maximum_depth=maximum_depth)
    if isinstance(value, Mapping):
        return {
            str(key): _serialize(item, depth=depth + 1, maximum_depth=maximum_depth)
            for key, item in value.items()
        }
    if isinstance(value, Sequence) and not isinstance(value, (bytes, bytearray, memoryview)):
        return [_serialize(item, depth=depth + 1, maximum_depth=maximum_depth) for item in value]
    raise SerializationError(f"unsupported result type: {type(value).__name__}")


def ensure_json_value(value: Any) -> Any:
    serialized = serialize_value(value)
    json.dumps(serialized, ensure_ascii=False, allow_nan=False)
    return serialized
