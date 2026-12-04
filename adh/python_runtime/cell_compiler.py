from __future__ import annotations

from dataclasses import dataclass
from types import CodeType


@dataclass(frozen=True)
class CompiledCell:
    statements: CodeType
    source_line_count: int


def compile_cell(source: str, *, filename: str = "<adh-cell>") -> CompiledCell:
    # Windows PowerShell can write a UTF-8 signature when creating a cell file.
    source = source.removeprefix("\ufeff")
    return CompiledCell(
        statements=compile(source, filename, "exec"),
        source_line_count=max(1, len(source.splitlines())),
    )


def execute_compiled(compiled: CompiledCell, namespace: dict[str, object]) -> None:
    exec(compiled.statements, namespace, namespace)
