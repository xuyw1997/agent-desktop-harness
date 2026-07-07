from __future__ import annotations

from enum import Enum
from pathlib import Path
from typing import Any

from pydantic import BaseModel, Field


class Platform(str, Enum):
    MACOS = "macos"
    WINDOWS = "windows"


class Bounds(BaseModel):
    x: float
    y: float
    w: float
    h: float

    @property
    def center(self) -> tuple[float, float]:
        return (self.x + self.w / 2, self.y + self.h / 2)


class WindowSummary(BaseModel):
    stable_id: str
    title: str = ""
    app: str
    bundle_id: str | None = None
    pid: int
    bounds: Bounds
    frontmost: bool = False


class ElementRecord(BaseModel):
    element_index: int
    role: str
    name: str = ""
    value_preview: str | None = None
    bounds: Bounds | None = None
    depth: int = 0
    path: str = ""
    state: list[str] = Field(default_factory=list)
    source: str = "ax"
    platform: dict[str, Any] = Field(default_factory=dict)
    available_action_paths: list[str] = Field(default_factory=list)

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


class Observation(BaseModel):
    session_id: str
    snapshot_id: str
    platform: Platform
    app: str
    pid: int | None = None
    window: WindowSummary | None = None
    elements: list[ElementRecord] = Field(default_factory=list)
    tree_lines: list[str] = Field(default_factory=list)
    full_tree_lines: list[str] = Field(default_factory=list, exclude=True)
    raw_node_count: int = 0
    truncated: bool = False
    returned_line_count: int = 0
    artifacts: dict[str, str] = Field(default_factory=dict)
    diagnostics: dict[str, Any] = Field(default_factory=dict)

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


class ActionResult(BaseModel):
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
    details: dict[str, Any] = Field(default_factory=dict)


class SmokeCaseResult(BaseModel):
    id: str
    name: str
    ok: bool
    details: str
    artifacts: dict[str, str] = Field(default_factory=dict)


def path_for_json(path: Path) -> str:
    return str(path.expanduser().resolve())
