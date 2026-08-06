from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import pytest

from adh.execution_diagnostics import daemon_event_log_path
from adh.sdk import ADHActionError, Computer, ElementRef, Observation, WindowRef


pytestmark = pytest.mark.skipif(
    sys.platform != "win32" or os.environ.get("ADH_RUN_WINDOWS_INTEGRATION") != "1",
    reason="requires the installed Windows dev runtime and an interactive desktop",
)


def data_root() -> Path:
    configured = os.environ.get("ADH_DATA_ROOT")
    if configured:
        return Path(configured)
    return Path(os.environ["LOCALAPPDATA"]) / "ADH"


def start_app_id(pattern: str) -> str:
    command = (
        f"(Get-StartApps | Where-Object {{ $_.AppID -match '{pattern}' }} "
        "| Select-Object -First 1).AppID"
    )
    result = subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command", command],
        check=True,
        capture_output=True,
        text=True,
    )
    value = result.stdout.strip()
    assert value, f"Get-StartApps did not return an AppID matching {pattern}"
    return value


def wait_for_window(
    computer: Computer,
    app: str,
    before_ids: set[str | int],
    timeout: float = 10.0,
) -> WindowRef:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        windows = computer.list_windows(app)
        new = [window for window in windows if window.id not in before_ids]
        if new:
            return new[0]
        if windows:
            return windows[0]
        time.sleep(0.1)
    raise AssertionError(f"{app} did not expose a window before timeout")


def full_elements(observation: Observation) -> list[dict[str, Any]]:
    tree = next(artifact for artifact in observation.artifacts if artifact.kind == "tree")
    assert tree.path is not None
    payload = json.loads(Path(tree.path).read_text(encoding="utf-8"))
    return list(payload["elements"])


def element_by_automation_id(
    observation: Observation,
    *automation_ids: str,
) -> ElementRef:
    expected = {value.casefold() for value in automation_ids}
    for element in full_elements(observation):
        automation_id = str(element.get("automation_id") or "").casefold()
        if automation_id in expected:
            return observation.element(int(element["element_index"]))
    raise AssertionError(f"none of the automation ids were observed: {automation_ids}")


def editor_element(observation: Observation) -> ElementRef:
    candidates = [
        element
        for element in full_elements(observation)
        if element.get("role") in {"document", "textbox"}
        and element.get("enabled")
        and element.get("visible")
        and element.get("bounds")
    ]
    assert candidates, "Notepad did not expose an enabled document/textbox element"
    largest = max(
        candidates,
        key=lambda element: float(element["bounds"]["width"])
        * float(element["bounds"]["height"]),
    )
    return observation.element(int(largest["element_index"]))


def wait_for_text(path: Path, expected: str, timeout: float = 5.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if path.exists() and expected in path.read_text(encoding="utf-8"):
            return
        time.sleep(0.1)
    raise AssertionError(f"Notepad did not persist {expected!r} before timeout")


def test_stage4_notepad_calculator_actions_and_event_contract() -> None:
    computer = Computer.connect()
    assert computer.session_id is not None
    session_id = computer.session_id
    marker = "ADH_STAGE4_DIRECT_SDK"
    sequence_marker = "SEQUENCE_OK"
    fixture = data_root() / "fixtures" / "stage4-notepad.txt"
    fixture.parent.mkdir(parents=True, exist_ok=True)
    fixture.write_text("", encoding="utf-8")
    notepad: WindowRef | None = None
    calculator: WindowRef | None = None
    try:
        before_notepad = {window.id for window in computer.list_windows("notepad")}
        launched = computer.launch_app(
            str(Path(os.environ["WINDIR"]) / "System32" / "notepad.exe"),
            args=[str(fixture)],
            wait_for_window=10.0,
        )
        notepad = launched.windows[0] if launched.windows else wait_for_window(
            computer, "notepad", before_notepad
        )
        observed = computer.observe(notepad, include_screenshot=True, include_tree=True)
        editor = editor_element(observed)

        assert computer.click(notepad, element=editor).ok
        text = marker + "\n" + "\n".join(f"line-{index:02}" for index in range(30))
        assert computer.type_text(notepad, text, element=editor).ok
        assert computer.scroll(notepad, dy=240, element=editor).ok
        assert computer.scroll(notepad, dx=-120, at=(100, 100)).ok
        assert computer.press_key(
            notepad,
            keys=["End", "Return", sequence_marker],
        ).ok
        assert computer.press_key(notepad, key="Control_L+s").ok
        wait_for_text(fixture, marker)
        wait_for_text(fixture, sequence_marker)
        after = computer.observe(notepad, include_screenshot=False, include_tree=True)
        assert after.snapshot_id != observed.snapshot_id

        with pytest.raises(ADHActionError) as missing:
            computer.click(notepad, element=ElementRef("missing-stage4", 0))
        assert missing.value.info.code == "missing_snapshot"
        with pytest.raises(ADHActionError) as unknown:
            computer.click(notepad, element=observed.element(999_999))
        assert unknown.value.info.code == "unknown_element_index"

        before_calculator = {window.id for window in computer.list_windows("calculator")}
        launched_calc = computer.launch_app(
            aumid=start_app_id("WindowsCalculator"),
            wait_for_window=10.0,
        )
        calculator = (
            launched_calc.windows[0]
            if launched_calc.windows
            else wait_for_window(computer, "calculator", before_calculator)
        )
        calc_observation = computer.observe(
            calculator,
            include_screenshot=True,
            include_tree=True,
        )
        with pytest.raises(ADHActionError) as stale:
            computer.click(calculator, element=editor)
        assert stale.value.info.code == "stale_element"

        button_ids = [
            ("clearButton", "clearEntryButton"),
            ("num1Button",),
            ("plusButton",),
            ("num2Button",),
            ("equalButton",),
        ]
        for automation_ids in button_ids:
            assert computer.click(
                calculator,
                element=element_by_automation_id(calc_observation, *automation_ids),
            ).ok
        calc_after = computer.observe(
            calculator,
            include_screenshot=False,
            include_tree=True,
        )
        assert "3" in (calc_after.tree or "")

        events_path = daemon_event_log_path()
        events = [
            json.loads(line)
            for line in events_path.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        actions = [
            event
            for event in events
            if event.get("session_id") == session_id
            and str(event.get("event", "")).startswith("action.")
        ]
        starts = [event for event in actions if event["event"] == "action.start"]
        ends = [event for event in actions if event["event"] == "action.end"]
        errors = [event for event in actions if event["event"] == "action.error"]
        assert len(starts) == len(ends) + len(errors)
        starts_by_id = {event["event_id"]: event for event in starts}
        for event in actions:
            assert event["kind"] == event["event"]
            assert event["timestamp"].endswith("Z")
        for event in [*ends, *errors]:
            start = starts_by_id[event["parent_event_id"]]
            assert start["session_id"] == event["session_id"]
            assert start["tool"] == event["tool"]
        assert {event["tool"] for event in ends} >= {
            "launch_app",
            "click",
            "type_text",
            "press_key",
            "scroll",
        }
        for event in ends:
            dispatch = event["payload"]["dispatch"]
            assert dispatch["attempted_paths"]
            assert dispatch["action_path"] in dispatch["attempted_paths"]
            assert event["payload"]["outcome"]["ok"] is True
            assert isinstance(event["payload"]["outcome"]["verified"], bool)
            if event["tool"] != "launch_app":
                assert event["payload"]["outcome"]["verified"] is True
        assert {event["payload"]["error"]["code"] for event in errors} >= {
            "missing_snapshot",
            "unknown_element_index",
            "stale_element",
        }
        assert marker not in json.dumps(actions, ensure_ascii=False)
        typed = [event for event in starts if event["tool"] == "type_text"]
        assert typed[-1]["payload"]["input"]["text_redacted"] is True
        assert typed[-1]["payload"]["input"]["text_length"] == len(text)
        assert typed[-1]["payload"]["input"]["window_id"] == notepad.id
    finally:
        for window in (calculator, notepad):
            if window is not None:
                try:
                    computer.press_key(window, key="Alt+F4", verify="none")
                except Exception:
                    pass
        try:
            computer._client.request("session.close", {"session_id": session_id})
        except Exception:
            pass
