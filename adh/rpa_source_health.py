from __future__ import annotations

import ast
import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Literal, TypedDict


_SOURCE_SUFFIXES = frozenset({".robot", ".py", ".yaml", ".yml", ".json"})
_IGNORED_DIRECTORIES = frozenset({
    ".adh-work",
    ".git",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".venv",
    "__pycache__",
    "action-checkpoints",
    "artifacts",
    "failure-evidence",
    "node_modules",
    "out",
    "output",
    "robot-output",
    "venv",
})
_ROBOT_RECURSIVE_SOURCE_DIRECTORIES = frozenset({"libraries", "resources", "testdata"})
_SELECTOR_KEYWORDS = frozenset({
    "find descendant",
    "find element",
    "get element",
    "wait for element",
})
_OBSERVATION_KEYWORDS = frozenset({"observe window"})
_GEOMETRY_KEYWORDS = frozenset({"get element bounds", "get element center"})
_VARIABLE = re.compile(r"^\$\{([^}.]+)(?:\.[^}]*)?\}\s*=?$")
_VARIABLE_REFERENCE = re.compile(r"\$\{([^}.]+)(?:\.[^}]*)?\}")
_VARIABLE_ATTRIBUTE_REFERENCE = re.compile(r"\$\{([^}.]+)\.([^}.]+)(?:\.[^}]*)?\}")
_ELEMENT_REF_FIELDS = frozenset({"snapshot_id", "element_index"})
_EPHEMERAL_ASSIGNMENT = re.compile(
    r"(?i)(?<!\.)\b(?:snapshot_id|element_index)\b\s*(?::[^=\n]+)?=\s*(?:[\"']|[-+]?\d)"
)
_EPHEMERAL_MAPPING = re.compile(
    r"(?i)(?:[\"']?(?:snapshot_id|element_index)[\"']?\s*:|(?:snapshot_id|element_index)\s*=)"
)
_EPHEMERAL_SNAPSHOT_LITERAL = re.compile(
    r"(?i)\b(?:snap|snapshot)_(?!id\b)[a-z0-9_-]+"
)
_POSSIBLE_SECRET = re.compile(
    r"(?i)(password|secret|api[_-]?key|token)\s*[:=]\s*[^\s#]+"
)
_ROBOT_DOUBLE_QUOTED_VARIABLE = re.compile(r"(['\"])\1\$\{[^}]+\}\1\1")
_KEY_TOKENS = frozenset({
    "control", "control_l", "ctrl", "control_r",
    "shift", "shift_l", "shift_r", "alt", "alt_l", "alt_r",
    "win", "win_l", "meta", "win_r", "return", "enter", "escape", "esc",
    "tab", "space", "backspace", "delete", "insert", "home", "end",
    "page_up", "pageup", "page_down", "pagedown", "left", "up", "right", "down",
    "plus", "equal", "equals", "oem_plus", "minus", "oem_minus",
    "numpad_add", "add", "numpad_subtract", "subtract",
})
_COMMON_PYTHON_MODULES = frozenset({
    "csv", "datetime", "hashlib", "json", "math", "os", "pathlib", "re",
    "shutil", "subprocess", "tempfile", "time", "uuid",
})


class SourceFinding(TypedDict):
    severity: Literal["error", "warning"]
    code: str
    path: str
    line: int
    message: str


@dataclass(frozen=True)
class SourceHealthResult:
    issues: tuple[str, ...]
    warnings: tuple[str, ...]
    files: tuple[str, ...]
    findings: tuple[SourceFinding, ...]


@dataclass(frozen=True)
class _RobotStatement:
    line: int
    cells: tuple[str, ...]
    text: str


def _inside(path: Path, root: Path) -> bool:
    try:
        path.resolve().relative_to(root.resolve())
    except ValueError:
        return False
    return True


def _is_ignored(path: Path, root: Path, excluded_roots: tuple[Path, ...]) -> bool:
    resolved = path.resolve()
    try:
        relative_parts = resolved.relative_to(root.resolve()).parts
    except ValueError:
        relative_parts = (resolved.name,)
    if any(part.casefold() in _IGNORED_DIRECTORIES for part in relative_parts[:-1]):
        return True
    return any(_inside(resolved, excluded) for excluded in excluded_roots)


def _source_files(
    path: Path,
    variables: Path | None,
    excluded_roots: tuple[Path, ...],
) -> tuple[Path, tuple[Path, ...]]:
    root = (path if path.is_dir() else path.parent).resolve()
    candidates: set[Path] = set()
    if path.is_dir():
        candidates.update(item for item in path.rglob("*") if item.is_file())
    else:
        candidates.add(path)
        candidates.update(item for item in path.parent.iterdir() if item.is_file())
        for directory in _ROBOT_RECURSIVE_SOURCE_DIRECTORIES:
            source_dir = path.parent / directory
            if source_dir.is_dir():
                candidates.update(item for item in source_dir.rglob("*") if item.is_file())
    if variables is not None and variables.is_file():
        candidates.add(variables)
    selected = tuple(sorted(
        (
            item.resolve()
            for item in candidates
            if item.suffix.casefold() in _SOURCE_SUFFIXES
            and not _is_ignored(item, root, excluded_roots)
        ),
        key=lambda item: str(item).casefold(),
    ))
    return root, selected


def _label(path: Path, root: Path) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


def _finding(
    severity: Literal["error", "warning"],
    code: str,
    path: str,
    line: int,
    message: str,
) -> SourceFinding:
    return {
        "severity": severity,
        "code": code,
        "path": path,
        "line": line,
        "message": message,
    }


def _is_observation_fixture(path: Path, text: str) -> bool:
    if path.suffix.casefold() != ".json":
        return False
    try:
        value = json.loads(text)
    except json.JSONDecodeError:
        return False
    return (
        isinstance(value, dict)
        and value.get("fixture_type") == "adh.observation"
        and value.get("actionable") is False
    )


def _ephemeral_line(path: Path, line: str) -> bool:
    suffix = path.suffix.casefold()
    if _EPHEMERAL_SNAPSHOT_LITERAL.search(line):
        return True
    if suffix == ".py":
        return _EPHEMERAL_ASSIGNMENT.search(line) is not None
    if suffix == ".robot":
        normalized = line.casefold()
        return (
            re.search(r"\$\{(?:snapshot_id|element_index)\}\s*=", normalized) is not None
            or _EPHEMERAL_MAPPING.search(line) is not None
        )
    return _EPHEMERAL_MAPPING.search(line) is not None


def _robot_statements(text: str) -> tuple[_RobotStatement, ...]:
    result: list[_RobotStatement] = []
    current_line = 0
    current_cells: list[str] = []
    current_text: list[str] = []

    def flush() -> None:
        nonlocal current_line, current_cells, current_text
        if current_cells:
            result.append(_RobotStatement(current_line, tuple(current_cells), " ".join(current_text)))
        current_line = 0
        current_cells = []
        current_text = []

    for line_number, raw in enumerate(text.splitlines(), 1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#") or stripped.startswith("***"):
            flush()
            continue
        cells = [item.strip() for item in re.split(r"\t+|\s{2,}", stripped) if item.strip()]
        if cells and cells[0] == "..." and current_cells:
            current_cells.extend(cells[1:])
            current_text.append(stripped)
            continue
        flush()
        current_line = line_number
        current_cells = cells
        current_text = [stripped]
    flush()
    return tuple(result)


def _variable_name(value: str) -> str | None:
    matched = _VARIABLE.match(value.strip())
    return None if matched is None else matched.group(1).strip().casefold()


def _assignment(statement: _RobotStatement) -> tuple[tuple[str, ...], str, tuple[str, ...]]:
    variables: list[str] = []
    index = 0
    while index < len(statement.cells):
        name = _variable_name(statement.cells[index])
        if name is None:
            break
        variables.append(name)
        index += 1
    if index >= len(statement.cells):
        return tuple(variables), "", ()
    keyword = " ".join(statement.cells[index].split()).casefold()
    arguments = tuple(
        item for item in statement.cells[index + 1 :] if not item.lstrip().startswith("#")
    )
    return tuple(variables), keyword, arguments


def _reference_names(value: str) -> tuple[str, ...]:
    return tuple(match.group(1).strip().casefold() for match in _VARIABLE_REFERENCE.finditer(value))


def _click_arguments(arguments: tuple[str, ...]) -> tuple[str | None, str | None, str | None]:
    named: dict[str, str] = {}
    positional: list[str] = []
    for argument in arguments:
        if "=" in argument and not argument.lstrip().startswith("${"):
            name, value = argument.split("=", 1)
            named[name.strip().casefold()] = value.strip()
        else:
            positional.append(argument)
    observation = named.get("observation")
    x = named.get("x")
    y = named.get("y")
    if observation is None and len(positional) >= 2:
        observation = positional[1]
    if x is None and len(positional) >= 3:
        x = positional[2]
    if y is None and len(positional) >= 4:
        y = positional[3]
    return observation, x, y


def _literal_key_argument(keyword: str, arguments: tuple[str, ...]) -> str | None:
    named: dict[str, str] = {}
    positional: list[str] = []
    for argument in arguments:
        if "=" in argument and not argument.lstrip().startswith(("${", "@{", "&{")):
            name, value = argument.split("=", 1)
            named[name.strip().casefold()] = value.strip()
        else:
            positional.append(argument)
    value = named.get("key")
    if value is None:
        index = 1 if keyword == "press key" else 0
        value = positional[index] if len(positional) > index else None
    if value is None or any(marker in value for marker in ("${", "@{", "&{")):
        return None
    return value


def _valid_key_token(value: str) -> bool:
    normalized = value.strip().casefold()
    if len(normalized) == 1 and normalized.isascii() and normalized.isalnum():
        return True
    if normalized in _KEY_TOKENS:
        return True
    return normalized.startswith("f") and normalized[1:].isdigit() and 1 <= int(normalized[1:]) <= 24


def _python_health(path: str, text: str) -> tuple[SourceFinding, ...]:
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return ()
    imported: set[str] = set()
    bound: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imported.update((alias.asname or alias.name.split(".", 1)[0]) for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            imported.update(alias.asname or alias.name for alias in node.names)
        elif isinstance(node, ast.Name) and isinstance(node.ctx, ast.Store):
            bound.add(node.id)
        elif isinstance(node, ast.arg):
            bound.add(node.arg)
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            bound.add(node.name)
    bound.update(imported)
    findings: list[SourceFinding] = []
    seen: set[tuple[str, int]] = set()
    for node in ast.walk(tree):
        if not isinstance(node, ast.Attribute) or not isinstance(node.value, ast.Name):
            continue
        name = node.value.id
        identity = (name, node.lineno)
        if name not in _COMMON_PYTHON_MODULES or name in bound or identity in seen:
            continue
        seen.add(identity)
        findings.append(_finding(
            "warning",
            "possible_undefined_python_name",
            path,
            node.lineno,
            f"{name!r} is used as a module but is not imported",
        ))
    return tuple(findings)


def _robot_health(path: str, text: str) -> tuple[SourceFinding, ...]:
    statements = _robot_statements(text)
    assignments: dict[str, list[tuple[str, tuple[str, ...], _RobotStatement]]] = {}
    argument_variables: set[str] = set()
    reference_counts: dict[str, int] = {}
    selector_assignments: list[tuple[str, _RobotStatement]] = []
    observed_point_actions: list[tuple[_RobotStatement, tuple[str, ...]]] = []
    findings: list[SourceFinding] = []
    for statement in statements:
        variables, keyword, arguments = _assignment(statement)
        if keyword in {"press key", "press global key"}:
            chord = _literal_key_argument(keyword, arguments)
            if chord is not None and (
                not chord.strip()
                or any(not _valid_key_token(token) for token in chord.split("+"))
            ):
                findings.append(_finding(
                    "error",
                    "invalid_key_chord",
                    path,
                    statement.line,
                    f"unknown key token in {chord!r}; use named PLUS or MINUS tokens inside a chord",
                ))
        if keyword == "if" and _ROBOT_DOUBLE_QUOTED_VARIABLE.search(statement.text):
            findings.append(_finding(
                "error",
                "invalid_robot_expression_quoting",
                path,
                statement.line,
                "Robot IF expression double-quotes a variable substitution; use $variable expression syntax",
            ))
        if keyword == "[arguments]":
            argument_variables.update(
                name for item in arguments if (name := _variable_name(item)) is not None
            )
        for cell in statement.cells:
            for name in _reference_names(cell):
                reference_counts[name] = reference_counts.get(name, 0) + 1
        for variable in variables:
            assignments.setdefault(variable, []).append((keyword, arguments, statement))
            if keyword in _SELECTOR_KEYWORDS:
                selector_assignments.append((variable, statement))
        if keyword in {"click observed point", "hover observed point"}:
            observed_point_actions.append((statement, arguments))

    def assignment_before(
        variable: str,
        line: int,
    ) -> tuple[str, tuple[str, ...], _RobotStatement] | None:
        candidates = [
            item for item in assignments.get(variable, ()) if item[2].line < line
        ]
        return None if not candidates else max(candidates, key=lambda item: item[2].line)

    invalid_element_attributes: set[tuple[int, str, str]] = set()
    for statement in statements:
        for cell in statement.cells:
            for matched in _VARIABLE_ATTRIBUTE_REFERENCE.finditer(cell):
                variable = matched.group(1).strip().casefold()
                attribute = matched.group(2).strip().casefold()
                if attribute in _ELEMENT_REF_FIELDS:
                    continue
                source = assignment_before(variable, statement.line)
                if source is None or source[0] not in _SELECTOR_KEYWORDS:
                    continue
                identity = (statement.line, variable, attribute)
                if identity in invalid_element_attributes:
                    continue
                invalid_element_attributes.add(identity)
                findings.append(_finding(
                    "error",
                    "invalid_element_ref_attribute",
                    path,
                    statement.line,
                    f"${{{variable}}} is an ElementRef and has no {attribute!r} attribute; use Get Element Details or the source Observation's element summary",
                ))

    for variable, statement in selector_assignments:
        if reference_counts.get(variable, 0) <= 1:
            findings.append(_finding(
                "warning",
                "unused_ui_selector",
                path,
                statement.line,
                f"selector result ${{{variable}}} is never used",
            ))

    for statement, arguments in observed_point_actions:
        observation_value, x_value, y_value = _click_arguments(arguments)
        observation_names = () if observation_value is None else _reference_names(observation_value)
        observation_name = observation_names[0] if len(observation_names) == 1 else None
        observation_current = observation_name in argument_variables
        if observation_name is not None:
            source = assignment_before(observation_name, statement.line)
        else:
            source = None
        if source is not None:
            keyword, _, source_statement = source
            observation_current = (
                keyword in _OBSERVATION_KEYWORDS
                or "# adh: current-observation" in source_statement.text.casefold()
            )

        coordinate_names = set()
        for value in (x_value, y_value):
            if value is not None:
                coordinate_names.update(_reference_names(value))
        coordinates_current = bool(coordinate_names)
        for name in coordinate_names:
            source = assignment_before(name, statement.line)
            if source is None:
                if name not in argument_variables:
                    coordinates_current = False
                continue
            keyword, source_arguments, source_statement = source
            if "# adh: pure-coordinate-helper" in source_statement.text.casefold():
                continue
            if keyword in _GEOMETRY_KEYWORDS:
                referenced = {
                    reference
                    for argument in source_arguments
                    for reference in _reference_names(argument)
                }
                if observation_name is not None and observation_name in referenced:
                    continue
            coordinates_current = False

        if "# adh: pure-coordinate-helper" in statement.text.casefold():
            coordinates_current = bool(coordinate_names)
        if not observation_current or not coordinates_current:
            findings.append(_finding(
                "error",
                "untraceable_observed_point",
                path,
                statement.line,
                "Observed-point actions must use the current Observation and coordinates derived from its bounds/center or an annotated pure helper",
            ))
    return tuple(findings)


def scan_rpa_source_health(
    path: Path,
    *,
    variables: Path | None = None,
    excluded_roots: tuple[Path, ...] = (),
) -> SourceHealthResult:
    root, files = _source_files(path, variables, excluded_roots)
    findings: list[SourceFinding] = []
    labels: list[str] = []
    for source in files:
        label = _label(source, root)
        labels.append(label)
        data = source.read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError as error:
            line = data[: error.start].count(b"\n") + 1
            findings.append(_finding(
                "error",
                "invalid_source_utf8",
                label,
                line,
                "source file cannot be decoded as UTF-8",
            ))
            continue
        fixture = _is_observation_fixture(source, text)
        for line_number, line in enumerate(text.splitlines(), 1):
            if "\ufffd" in line:
                findings.append(_finding(
                    "error",
                    "unicode_replacement_character",
                    label,
                    line_number,
                    "source contains Unicode replacement character U+FFFD",
                ))
            if "???" in line and not line.lstrip().startswith("#"):
                findings.append(_finding(
                    "error",
                    "possible_encoding_corruption",
                    label,
                    line_number,
                    "selector or UI text may have been replaced with question marks",
                ))
            if not fixture and _ephemeral_line(source, line):
                findings.append(_finding(
                    "error",
                    "ephemeral_element_reference",
                    label,
                    line_number,
                    "source appears to persist a snapshot_id or element_index across runs",
                ))
            if _POSSIBLE_SECRET.search(line):
                findings.append(_finding(
                    "error",
                    "possible_secret",
                    label,
                    line_number,
                    "source may contain a persisted secret",
                ))
        if source.suffix.casefold() == ".robot":
            findings.extend(_robot_health(label, text))
        elif source.suffix.casefold() == ".py":
            findings.extend(_python_health(label, text))

    unique_findings: list[SourceFinding] = []
    seen: set[tuple[str, str, int, str]] = set()
    for finding in findings:
        identity = (
            finding["severity"],
            finding["code"],
            finding["line"],
            finding["path"],
        )
        if identity not in seen:
            seen.add(identity)
            unique_findings.append(finding)
    issues = tuple(dict.fromkeys(
        (
            f"{item['code']}:{item['path']}"
            if item["code"] == "ephemeral_element_reference"
            else f"{item['code']}:{item['path']}:{item['line']}"
        )
        for item in unique_findings
        if item["severity"] == "error"
    ))
    warnings = tuple(dict.fromkeys(
        f"{item['code']}:{item['path']}:{item['line']}"
        for item in unique_findings
        if item["severity"] == "warning"
    ))
    return SourceHealthResult(issues, warnings, tuple(labels), tuple(unique_findings))


__all__ = ["SourceFinding", "SourceHealthResult", "scan_rpa_source_health"]
