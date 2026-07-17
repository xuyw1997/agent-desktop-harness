from __future__ import annotations

import ast
from dataclasses import dataclass
from types import CodeType


@dataclass(frozen=True)
class CompiledCell:
    statements: CodeType | None
    last_expression: CodeType | None
    source_line_count: int
    last_expression_span: tuple[int, int, int, int] | None


def compile_cell(source: str, *, filename: str = "<adh-cell>", capture_last: bool = True) -> CompiledCell:
    module = ast.parse(source, filename=filename, mode="exec")
    expression = None
    span = None
    if capture_last and module.body and isinstance(module.body[-1], ast.Expr):
        node = module.body.pop().value
        expression = compile(ast.Expression(node), filename, "eval")
        span = (
            node.lineno,
            node.col_offset,
            getattr(node, "end_lineno", node.lineno),
            getattr(node, "end_col_offset", node.col_offset),
        )
    statements = compile(module, filename, "exec") if module.body else None
    return CompiledCell(
        statements=statements,
        last_expression=expression,
        source_line_count=max(1, len(source.splitlines())),
        last_expression_span=span,
    )


def execute_compiled(compiled: CompiledCell, namespace: dict[str, object]) -> object:
    if compiled.statements is not None:
        exec(compiled.statements, namespace, namespace)
    if compiled.last_expression is not None:
        return eval(compiled.last_expression, namespace, namespace)
    return None
