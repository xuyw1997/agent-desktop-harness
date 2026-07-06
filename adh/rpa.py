from __future__ import annotations

from pathlib import Path

from .session import SessionStore


def draft_robot(store: SessionStore, out: Path) -> dict:
    events = store.latest_events()
    lines = [
        "*** Settings ***",
        "Library    ADHLibrary",
        "",
        "*** Tasks ***",
        "Replay ADH Session Draft",
        "    Start ADH Session",
    ]
    for event in events:
        if event.get("kind") != "action":
            continue
        tool = event.get("tool")
        resolved = event.get("resolved", {})
        name = resolved.get("name") or "current target"
        role = resolved.get("role") or "element"
        if tool == "click":
            lines.append(f"    Click Element    role={role}    name={name}")
        elif tool == "type_text":
            lines.append("    Type Text    ${TEXT}")
        elif tool == "press_key":
            key = event.get("input", {}).get("key", "")
            lines.append(f"    Press Key    {key}")
    lines.append("    Stop ADH Session")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return {"ok": True, "out": str(out.resolve()), "actions": sum(1 for e in events if e.get("kind") == "action")}


def validate_robot(path: Path) -> dict:
    if not path.exists():
        return {"ok": False, "error": "file_not_found", "path": str(path)}
    text = path.read_text(encoding="utf-8")
    issues = []
    if "element_index" in text or "snap_" in text:
        issues.append("draft_contains_ephemeral_element_reference")
    if "*** Tasks ***" not in text:
        issues.append("missing_tasks_section")
    return {"ok": not issues, "issues": issues, "path": str(path.resolve())}
