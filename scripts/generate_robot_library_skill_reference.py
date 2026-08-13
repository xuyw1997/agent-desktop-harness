from __future__ import annotations

import argparse
import ast
from dataclasses import dataclass
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "adh" / "robot" / "library.py"
OUTPUT = ROOT / "skills" / "adh" / "references" / "robot-library-api.md"


@dataclass(frozen=True)
class KeywordDoc:
    group: str
    purpose: str
    example: str


KEYWORDS = {
    "Start ADH Session": KeywordDoc("Session and targets", "Start or reuse the suite session.", "${session_id}=    Start ADH Session    invoice"),
    "Stop ADH Session": KeywordDoc("Session and targets", "Close RPA-owned windows and the session.", "Stop ADH Session"),
    "List Apps": KeywordDoc("Session and targets", "List canonical installed application identities.", "${apps}=    List Apps"),
    "List Displays": KeywordDoc("Session and targets", "List displays in the current topology.", "${displays}=    List Displays"),
    "Get Display": KeywordDoc("Session and targets", "Resolve one display by identity, primary flag, or window.", "${display}=    Get Display    primary=${TRUE}"),
    "List Windows": KeywordDoc("Session and targets", "List windows, optionally filtered by application.", "${windows}=    List Windows    app=${app}"),
    "Get Window": KeywordDoc("Session and targets", "Resolve exactly one window immediately or with a bounded wait.", "${window}=    Get Window    app=${app}    title_contains=Invoice    timeout=10s"),
    "Open App": KeywordDoc("Session and targets", "Launch an application and track newly owned windows.", "${launched}=    Open App    ${app}    wait_for_window=10s"),
    "Focus Window": KeywordDoc("Session and targets", "Bring the target window to the foreground.", "Focus Window    ${window}"),
    "Close Window": KeywordDoc("Session and targets", "Close a window with Alt+F4 and wait for removal.", "Close Window    ${window}    timeout=5s"),
    "Observe Window": KeywordDoc("Observation and selection", "Capture the current window screenshot/tree/actions.", "${state}=    Observe Window    ${window}    include_actions=${TRUE}"),
    "Observe Desktop": KeywordDoc("Observation and selection", "Capture one display for a desktop-only overlay.", "${desktop}=    Observe Desktop    ${display}"),
    "Project To Desktop": KeywordDoc("Observation and selection", "Project a window-relative rectangle onto its display.", "${region}=    Project To Desktop    ${state}    ${bounds}"),
    "Get Element": KeywordDoc("Observation and selection", "Resolve an ElementRef by a current observation index.", "${element}=    Get Element    ${state}    12"),
    "Get Element Details": KeywordDoc("Observation and selection", "Return current summary and bounded ancestor details.", "${details}=    Get Element Details    ${state}    ${element}"),
    "Get Element Bounds": KeywordDoc("Observation and selection", "Return current screenshot-relative element bounds.", "${bounds}=    Get Element Bounds    ${state}    ${element}"),
    "Get Element Center": KeywordDoc("Observation and selection", "Return the current screenshot-relative center point.", "${point}=    Get Element Center    ${state}    ${element}"),
    "Find Element": KeywordDoc("Observation and selection", "Require exactly one stable semantic match.", "${button}=    Find Element    ${state}    role=Button    name=Save"),
    "Find Descendant": KeywordDoc("Observation and selection", "Require one semantic match beneath an ancestor.", "${button}=    Find Descendant    ${state}    ${dialog}    role=Button    name=Save"),
    "Wait For Element": KeywordDoc("Observation and selection", "Poll tree-only observations until one semantic match is ready.", "${button}=    Wait For Element    ${window}    role=Button    name=Save    timeout=10s"),
    "Click Element": KeywordDoc("Window actions", "Click a current ElementRef.", "Click Element    ${window}    ${button}"),
    "Click Point": KeywordDoc("Window actions", "Click declared window-relative coordinates.", "Click Point    ${window}    ${x}    ${y}    verify=none"),
    "Click Observed Point": KeywordDoc("Window actions", "Click a fresh observation-bound point with staleness guards.", "Click Observed Point    ${window}    ${state}    ${point.x}    ${point.y}"),
    "Double Click Element": KeywordDoc("Window actions", "Double-click a current ElementRef.", "Double Click Element    ${window}    ${item}"),
    "Double Click Point": KeywordDoc("Window actions", "Double-click declared window-relative coordinates.", "Double Click Point    ${window}    ${x}    ${y}"),
    "Hover Element": KeywordDoc("Window actions", "Move the pointer to a current ElementRef without clicking.", "Hover Element    ${window}    ${item}"),
    "Hover Point": KeywordDoc("Window actions", "Move the pointer to declared window-relative coordinates.", "Hover Point    ${window}    ${x}    ${y}"),
    "Hover Observed Point": KeywordDoc("Window actions", "Move to a fresh observation-bound point with staleness guards.", "Hover Observed Point    ${window}    ${state}    ${point.x}    ${point.y}"),
    "Perform Secondary Action": KeywordDoc("Window actions", "Invoke an action disclosed by include_actions observation.", "Perform Secondary Action    ${window}    ${item}    ${action}"),
    "Type Text": KeywordDoc("Window actions", "Type text into a window or current element.", "Type Text    ${window}    hello    element=${editor}"),
    "Set Field Value": KeywordDoc("Window actions", "Replace an element value through UIA ValuePattern.", "Set Field Value    ${window}    paid    ${field}"),
    "Press Key": KeywordDoc("Window actions", "Send one named key or one chord to a window.", "Press Key    ${window}    CTRL+S"),
    "Press Global Key": KeywordDoc("Desktop and input actions", "Send a guarded global chord.", "Press Global Key    WIN+SHIFT+T    expected_foreground=${window}"),
    "Hotkey": KeywordDoc("Window actions", "Join key tokens into one chord and send it to a window.", "Hotkey    ${window}    CTRL    V"),
    "Scroll": KeywordDoc("Window actions", "Scroll an element, point, or window center.", "Scroll    ${window}    dy=600    element=${list}"),
    "Drag": KeywordDoc("Window actions", "Drag between two window-relative points.", "Drag    ${window}    ${x1}    ${y1}    ${x2}    ${y2}"),
    "Drag Desktop": KeywordDoc("Desktop and input actions", "Drag within one fresh DesktopObservation.", "Drag Desktop    ${desktop}    ${x1}    ${y1}    ${x2}    ${y2}"),
    "Window Title Should Contain": KeywordDoc("Verification", "Poll until the current title contains text.", "${window}=    Window Title Should Contain    ${window}    Saved    timeout=10s"),
    "Text Should Be Visible": KeywordDoc("Verification", "Assert an observation or poll a window for tree text.", "${state}=    Text Should Be Visible    ${window}    Saved    timeout=10s"),
    "Verify Window": KeywordDoc("Verification", "Run one Computer verification condition.", "${result}=    Verify Window    ${window}    {\"text_visible\":\"Saved\"}"),
    "Tree Should Contain": KeywordDoc("Verification", "Assert that the current window tree contains text.", "${result}=    Tree Should Contain    ${window}    Invoice"),
    "Element Should Exist": KeywordDoc("Verification", "Assert that a role/name selector exists.", "${result}=    Element Should Exist    ${window}    Button    Save"),
    "Element Should Be Enabled": KeywordDoc("Verification", "Assert that a role/name selector is enabled.", "${result}=    Element Should Be Enabled    ${window}    Button    Save"),
    "Element Should Be Focused": KeywordDoc("Verification", "Assert that a role/name selector is focused.", "${result}=    Element Should Be Focused    ${window}    Edit    Notes"),
    "Capture Screenshot": KeywordDoc("Artifacts and fixtures", "Capture and return the window image artifact.", "${image}=    Capture Screenshot    ${window}"),
    "Save Artifact": KeywordDoc("Artifacts and fixtures", "Copy an artifact inside the authorized RPA output root.", "${path}=    Save Artifact    ${image}    %{ADH_RPA_OUTPUT_DIR}${/}capture.png"),
    "Export Observation Fixture": KeywordDoc("Artifacts and fixtures", "Export an inert fixture inside the RPA output root.", "${path}=    Export Observation Fixture    ${state}    %{ADH_RPA_OUTPUT_DIR}${/}fixture"),
}


GROUP_ORDER = (
    "Session and targets",
    "Observation and selection",
    "Window actions",
    "Desktop and input actions",
    "Verification",
    "Artifacts and fixtures",
)


def annotation(node: ast.expr | None) -> str:
    return "Any" if node is None else ast.unparse(node)


def default(node: ast.expr) -> str:
    return ast.unparse(node)


def signature(function: ast.FunctionDef) -> str:
    positional = [*function.args.posonlyargs, *function.args.args]
    first_default = len(positional) - len(function.args.defaults)
    rendered: list[str] = []
    for index, argument in enumerate(positional):
        if argument.arg == "self":
            continue
        item = f"{argument.arg}: {annotation(argument.annotation)}"
        if index >= first_default:
            item += f" = {default(function.args.defaults[index - first_default])}"
        rendered.append(item)
    if function.args.vararg is not None:
        rendered.append(
            f"*{function.args.vararg.arg}: {annotation(function.args.vararg.annotation)}"
        )
    for argument, value in zip(function.args.kwonlyargs, function.args.kw_defaults):
        item = f"{argument.arg}: {annotation(argument.annotation)}"
        if value is not None:
            item += f" = {default(value)}"
        rendered.append(item)
    return ", ".join(rendered) or "none"


def public_keywords() -> list[tuple[str, ast.FunctionDef]]:
    module = ast.parse(SOURCE.read_text(encoding="utf-8"), filename=str(SOURCE))
    library_class = next(
        node for node in module.body if isinstance(node, ast.ClassDef) and node.name == "ADHLibrary"
    )
    result: list[tuple[str, ast.FunctionDef]] = []
    for node in library_class.body:
        if not isinstance(node, ast.FunctionDef):
            continue
        for decorator in node.decorator_list:
            if (
                isinstance(decorator, ast.Call)
                and isinstance(decorator.func, ast.Name)
                and decorator.func.id == "keyword"
                and decorator.args
                and isinstance(decorator.args[0], ast.Constant)
                and isinstance(decorator.args[0].value, str)
            ):
                result.append((decorator.args[0].value, node))
                break
    return result


def code(value: str) -> str:
    return f"`{value.replace('|', r'\|')}`"


def render() -> str:
    keywords = public_keywords()
    actual = {name for name, _ in keywords}
    documented = set(KEYWORDS)
    if actual != documented:
        missing = sorted(actual - documented)
        stale = sorted(documented - actual)
        raise SystemExit(f"keyword metadata mismatch: missing={missing}, stale={stale}")

    lines = [
        "# ADHLibrary Robot keyword reference",
        "",
        "<!-- Generated by scripts/generate_robot_library_skill_reference.py. Do not edit by hand. -->",
        "",
        "Use this reference when authoring or debugging Robot Framework source that imports",
        "`adh.robot.ADHLibrary`. The tables are generated from the public `@keyword` methods in",
        "`adh/robot/library.py`; descriptions and minimal examples are maintained in the generator.",
        "",
        "Normal RPA authoring must not inspect the ADHLibrary implementation source. Treat this",
        "reference, `rpa-authoring.md`, validation diagnostics, and run evidence as the public",
        "contract. Read implementation source only when diagnosing a suspected library defect or",
        "a confirmed public-contract mismatch; do not depend on private methods or implementation",
        "details in delivered RPA source.",
        "",
        "## Contents",
        "",
        "- [Import and type conventions](#import-and-type-conventions)",
        *[f"- [{group}](#{group.lower().replace(' ', '-').replace('and-', 'and-')})" for group in GROUP_ORDER],
        "- [Selector and action constraints](#selector-and-action-constraints)",
        "",
        "## Import and type conventions",
        "",
        "```robot",
        "*** Settings ***",
        "Library    adh.robot.ADHLibrary    session_name=invoice    artifact_policy=on_failure    default_timeout=30s",
        "Suite Teardown    Stop ADH Session",
        "```",
        "",
        "Constructor options are `session_name: str | None = None`,",
        "`artifact_policy: str = 'on_failure'` (`always`, `on_failure`, or `explicit`), and",
        "`default_timeout: str | int | float = '30s'`. Robot duration strings such as `200ms`,",
        "`5s`, and `1 min` are accepted where a duration appears. `None` means the constructor",
        "default timeout where documented. Return values such as `WindowRef`, `Observation`, and",
        "`ElementRef` are live ADH model objects; keep them in Robot scalar variables.",
        "",
        "Examples are individual keyword calls and assume prerequisite variables such as",
        "`${window}` or `${state}` were produced earlier in the same run.",
    ]

    by_group = {group: [] for group in GROUP_ORDER}
    for name, function in keywords:
        by_group[KEYWORDS[name].group].append((name, function))

    for group in GROUP_ORDER:
        lines.extend(
            [
                "",
                f"## {group}",
                "",
                "| Keyword | Arguments and defaults | Returns | Purpose | Minimal example |",
                "|---|---|---|---|---|",
            ]
        )
        for name, function in by_group[group]:
            item = KEYWORDS[name]
            returns = annotation(function.returns)
            lines.append(
                f"| {code(name)} | {code(signature(function))} | {code(returns)} | "
                f"{item.purpose} | {code(item.example)} |"
            )

    lines.extend(
        [
            "",
            "## Selector and action constraints",
            "",
            "- `Find Element`, `Find Descendant`, and `Wait For Element` require exactly one",
            "  semantic match. Refine ambiguous selectors; never select by list position.",
            "- `ElementRef` values are bound to their originating Observation. Re-observe after UI",
            "  changes and never persist snapshot ids, element indexes, or ephemeral element tokens.",
            "- Prefer semantic element actions. `Hover Element` moves the pointer without pressing",
            "  a button; observe again to verify any tooltip, menu, or preview it should reveal.",
            "  Use `Click Observed Point` or `Hover Observed Point` for a transient point",
            "  derived from the same fresh Observation. Use `Click Point`, `Double Click Point`, `Hover Point`, or",
            "  `Drag` only with the declared target-relative coordinate contract required by",
            "  `rpa-authoring.md`; never copy absolute coordinates from exploration.",
            "- Use `Observe Desktop` and `Drag Desktop` only for desktop-only overlays. After a",
            "  global shortcut or desktop drag, list windows again and switch to semantic controls",
            "  when the overlay exposes a WindowRef.",
            "- `key` is one named key or one `+`-delimited chord. `Hotkey` joins its key tokens into",
            "  one chord. Use `PLUS`, `MINUS`, `NUMPAD_ADD`, or `NUMPAD_SUBTRACT` inside chords.",
            "- `delivery` is `auto` or `foreground`; action `verify` is `auto` or `none`.",
            "- Call `Observe Window` with `include_actions=${TRUE}` before",
            "  `Perform Secondary Action`, and use only an action disclosed for that ElementRef.",
            "- `Save Artifact` and `Export Observation Fixture` must remain inside",
            "  `%{ADH_RPA_OUTPUT_DIR}` when executed by the fixed RPA runner.",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail if the generated file is stale")
    args = parser.parse_args()
    expected = render()
    if args.check:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.is_file() else None
        if current != expected:
            print(f"stale generated reference: {OUTPUT.relative_to(ROOT)}")
            return 1
        print(f"generated reference is current: {OUTPUT.relative_to(ROOT)}")
        return 0
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(expected, encoding="utf-8", newline="\n")
    print(f"wrote {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
