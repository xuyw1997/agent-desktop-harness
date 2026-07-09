from __future__ import annotations

import json
from dataclasses import asdict, dataclass, field
from enum import Enum
from pathlib import Path
from typing import Any, TypeVar


class Platform(str, Enum):
    MACOS = "macos"
    WINDOWS = "windows"


T = TypeVar("T")


def _enum_values(value: Any) -> Any:
    if isinstance(value, Enum):
        return value.value
    if isinstance(value, dict):
        return {key: _enum_values(item) for key, item in value.items()}
    if isinstance(value, list):
        return [_enum_values(item) for item in value]
    return value


@dataclass
class ModelMixin:
    def model_dump(self, mode: str | None = None) -> dict[str, Any]:
        return _enum_values(asdict(self))

    def model_dump_json(self) -> str:
        return json.dumps(self.model_dump(mode="json"), ensure_ascii=False)


@dataclass
class Bounds(ModelMixin):
    x: float
    y: float
    w: float
    h: float

    @property
    def center(self) -> tuple[float, float]:
        return (self.x + self.w / 2, self.y + self.h / 2)

    @classmethod
    def model_validate(cls, data: dict[str, Any] | "Bounds") -> "Bounds":
        if isinstance(data, Bounds):
            return data
        return cls(x=float(data["x"]), y=float(data["y"]), w=float(data["w"]), h=float(data["h"]))


@dataclass
class WindowSummary(ModelMixin):
    stable_id: str
    title: str = ""
    app: str = ""
    bundle_id: str | None = None
    pid: int = 0
    bounds: Bounds = field(default_factory=lambda: Bounds(0, 0, 0, 0))
    frontmost: bool = False

    @classmethod
    def model_validate(cls, data: dict[str, Any] | "WindowSummary") -> "WindowSummary":
        if isinstance(data, WindowSummary):
            return data
        return cls(
            stable_id=str(data["stable_id"]),
            title=str(data.get("title") or ""),
            app=str(data.get("app") or ""),
            bundle_id=data.get("bundle_id"),
            pid=int(data.get("pid") or 0),
            bounds=Bounds.model_validate(data.get("bounds") or {"x": 0, "y": 0, "w": 0, "h": 0}),
            frontmost=bool(data.get("frontmost", False)),
        )


@dataclass
class ElementRecord(ModelMixin):
    element_index: int
    role: str
    name: str = ""
    value_preview: str | None = None
    bounds: Bounds | None = None
    depth: int = 0
    path: str = ""
    state: list[str] = field(default_factory=list)
    source: str = "ax"
    platform: dict[str, Any] = field(default_factory=dict)
    available_action_paths: list[str] = field(default_factory=list)

    @classmethod
    def model_validate(cls, data: dict[str, Any] | "ElementRecord") -> "ElementRecord":
        if isinstance(data, ElementRecord):
            return data
        bounds = data.get("bounds")
        return cls(
            element_index=int(data["element_index"]),
            role=str(data["role"]),
            name=str(data.get("name") or ""),
            value_preview=data.get("value_preview"),
            bounds=Bounds.model_validate(bounds) if isinstance(bounds, dict) else None,
            depth=int(data.get("depth") or 0),
            path=str(data.get("path") or ""),
            state=list(data.get("state") or []),
            source=str(data.get("source") or "ax"),
            platform=dict(data.get("platform") or {}),
            available_action_paths=list(data.get("available_action_paths") or []),
        )

    def tree_line(self) -> str:
        indent = "    " * max(self.depth, 0)
        bits = [f"{indent}{self.element_index} {self.role}"]
        if self.name:
            bits.append(f'"{self.name}"')
        if self.state:
            bits.append(f"({', '.join(self.state)})")
        if self.value_preview:
            bits.append(f'Value: "{self.value_preview}"')
        if self.bounds:
            bits.append(
                "Frame: "
                f"x={self.bounds.x:.0f}, y={self.bounds.y:.0f}, "
                f"w={self.bounds.w:.0f}, h={self.bounds.h:.0f}"
            )
        return " ".join(bits)


@dataclass
class Observation(ModelMixin):
    session_id: str
    snapshot_id: str
    platform: Platform
    app: str
    pid: int | None = None
    window: WindowSummary | None = None
    elements: list[ElementRecord] = field(default_factory=list)
    tree_lines: list[str] = field(default_factory=list)
    full_tree_lines: list[str] = field(default_factory=list)
    raw_node_count: int = 0
    truncated: bool = False
    returned_line_count: int = 0
    artifacts: dict[str, str] = field(default_factory=dict)
    diagnostics: dict[str, Any] = field(default_factory=dict)

    @classmethod
    def model_validate(cls, data: dict[str, Any] | "Observation") -> "Observation":
        if isinstance(data, Observation):
            return data
        window = data.get("window")
        return cls(
            session_id=str(data["session_id"]),
            snapshot_id=str(data["snapshot_id"]),
            platform=Platform(data["platform"]),
            app=str(data["app"]),
            pid=data.get("pid"),
            window=WindowSummary.model_validate(window) if isinstance(window, dict) else None,
            elements=[ElementRecord.model_validate(item) for item in data.get("elements", [])],
            tree_lines=list(data.get("tree_lines") or []),
            full_tree_lines=list(data.get("full_tree_lines") or []),
            raw_node_count=int(data.get("raw_node_count") or 0),
            truncated=bool(data.get("truncated", False)),
            returned_line_count=int(data.get("returned_line_count") or 0),
            artifacts=dict(data.get("artifacts") or {}),
            diagnostics=dict(data.get("diagnostics") or {}),
        )

    def model_dump(self, mode: str | None = None) -> dict[str, Any]:
        data = super().model_dump(mode=mode)
        data.pop("full_tree_lines", None)
        return data

    def compact_json(self) -> dict[str, Any]:
        text = "\n".join(self.tree_lines)
        structured = {
            "snapshot_id": self.snapshot_id,
            "app": self.app,
            "pid": self.pid,
            "window": self.window.title if self.window else None,
            "element_count": len(self.elements),
            "raw_node_count": self.raw_node_count,
            "truncated": self.truncated,
            "returned_line_count": self.returned_line_count,
            "artifacts": self.artifacts,
            "diagnostics": self.diagnostics,
        }
        return {
            "content": [{"type": "text", "text": text}],
            "structuredContent": structured,
        }


@dataclass
class ActionResult(ModelMixin):
    ok: bool
    event_id: str
    tool: str
    snapshot_id: str | None = None
    element_index: int | None = None
    action_path: str | None = None
    effect: str | None = None
    verified: bool = False
    error: str | None = None
    recovery: str | None = None
    details: dict[str, Any] = field(default_factory=dict)


@dataclass
class SmokeCaseResult(ModelMixin):
    id: str
    name: str
    ok: bool
    details: str
    artifacts: dict[str, str] = field(default_factory=dict)


def path_for_json(path: Path) -> str:
    return str(path.expanduser().resolve())
