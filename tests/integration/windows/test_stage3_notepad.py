from __future__ import annotations

import json
import os
import struct
import subprocess
import sys
import time
from pathlib import Path

import pytest

from adh.execution_diagnostics import daemon_event_log_path
from adh.sdk import Computer, WindowRef


pytestmark = pytest.mark.skipif(
    sys.platform != "win32" or os.environ.get("ADH_RUN_WINDOWS_INTEGRATION") != "1",
    reason="requires the installed Windows dev runtime and an interactive desktop",
)


def data_root() -> Path:
    configured = os.environ.get("ADH_DATA_ROOT")
    if configured:
        return Path(configured)
    return Path(os.environ["LOCALAPPDATA"]) / "ADH"


def bmp_dimensions(path: Path) -> tuple[int, int]:
    payload = path.read_bytes()
    assert payload[:2] == b"BM"
    width = struct.unpack_from("<i", payload, 18)[0]
    height = abs(struct.unpack_from("<i", payload, 22)[0])
    return width, height


def wait_for_new_notepad(
    computer: Computer,
    before_ids: set[str | int],
    title_hint: str,
    timeout: float,
) -> WindowRef:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        windows = computer.list_windows("notepad")
        candidates = [
            window for window in windows
            if window.id not in before_ids or title_hint.casefold() in (window.title or "").casefold()
        ]
        if candidates:
            return candidates[0]
        time.sleep(0.1)
    raise AssertionError("Notepad did not expose a new or title-matched window before timeout")


def notepad_aumid() -> str:
    command = (
        "(Get-StartApps | Where-Object { $_.AppID -match 'WindowsNotepad' } "
        "| Select-Object -First 1).AppID"
    )
    result = subprocess.run(
        ["powershell.exe", "-NoProfile", "-Command", command],
        check=True,
        capture_output=True,
        text=True,
    )
    value = result.stdout.strip()
    assert value
    return value


def test_stage3_notepad_launch_list_get_and_four_observe_combinations() -> None:
    computer = Computer.connect()
    before = computer.list_windows("notepad")
    before_ids = {window.id for window in before}
    before_pids = {window.pid for window in before if window.pid is not None}
    fixture = data_root() / "fixtures" / "stage3-notepad.txt"
    fixture.parent.mkdir(parents=True, exist_ok=True)
    fixture.write_text("ADH Stage 3 Notepad fixture", encoding="utf-8")
    cleanup_pids: set[int] = set()
    session_closed = False
    try:
        if not before:
            aumid = notepad_aumid()
            activated = computer.launch_app(aumid=aumid, wait_for_window=10.0)
            if activated.app.pid is not None:
                cleanup_pids.add(activated.app.pid)
            for activated_window in activated.windows:
                if activated_window.pid is not None:
                    cleanup_pids.add(activated_window.pid)
            assert activated.started is True
            assert activated.app.id.casefold() in {
                aumid.casefold(),
                "notepad.exe",
            }

        launched = computer.launch_app(
            str(Path(os.environ["WINDIR"]) / "System32" / "notepad.exe"),
            args=[str(fixture)],
            wait_for_window=10.0,
        )
        if launched.app.pid is not None and launched.app.pid not in before_pids:
            cleanup_pids.add(launched.app.pid)
        for launched_window in launched.windows:
            if launched_window.pid is not None and launched_window.pid not in before_pids:
                cleanup_pids.add(launched_window.pid)

        target = launched.windows[0] if launched.windows else wait_for_new_notepad(
            computer,
            before_ids,
            fixture.stem,
            10.0,
        )
        if target.pid is not None and target.pid not in before_pids:
            cleanup_pids.add(target.pid)
        exact = computer.get_window(target)
        assert exact.id == target.id
        assert exact.app.casefold() == "notepad.exe"
        by_name = computer.launch_app("notepad.exe", wait_for_window=1.0)
        assert by_name.app.id.casefold() == "notepad.exe"
        assert by_name.windows

        observations = {}
        for include_screenshot, include_tree in (
            (False, False),
            (False, True),
            (True, False),
            (True, True),
        ):
            observed = computer.observe(
                exact,
                include_screenshot=include_screenshot,
                include_tree=include_tree,
            )
            observations[(include_screenshot, include_tree)] = observed
            assert (observed.screen is not None) is include_screenshot
            assert (observed.tree is not None) is include_tree
            assert any(item.kind == "image" for item in observed.artifacts) is include_screenshot
            assert any(item.kind == "tree" for item in observed.artifacts) is include_tree
            assert bool(observed.elements) is include_tree

            artifact_root = data_root() / "artifacts"
            for artifact in observed.artifacts:
                assert artifact.path is not None
                path = Path(artifact.path)
                assert path.parent == artifact_root
                assert path.is_file()
                assert artifact.size_bytes == path.stat().st_size
                if artifact.kind == "image":
                    assert observed.screen is not None
                    assert bmp_dimensions(path) == (
                        observed.screen.width,
                        observed.screen.height,
                    )
                if artifact.kind == "tree":
                    payload = json.loads(path.read_text(encoding="utf-8"))
                    assert len(payload["elements"]) == observed.element_count

        full = observations[(True, True)]
        assert full.screen is not None
        assert full.screen.coordinate_space == "window_screenshot"
        for element in full.elements:
            if element.bounds is None or "visible" not in element.states:
                continue
            assert element.bounds.x >= -8
            assert element.bounds.y >= -8
            assert element.bounds.x + element.bounds.width <= full.screen.width + 8
            assert element.bounds.y + element.bounds.height <= full.screen.height + 8

        assert computer.session_id is not None
        computer._client.request("session.close", {"session_id": computer.session_id})
        session_closed = True

        events_path = daemon_event_log_path()
        events = [
            json.loads(line)
            for line in events_path.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
        observe_events = {
            event.get("snapshot_id"): event
            for event in events
            if event.get("event") == "observe"
        }
        for observed in observations.values():
            assert observed.snapshot_id in observe_events
        event = observe_events[full.snapshot_id]
        assert event["capture"]["width"] == full.screen.width
        assert event["capture"]["height"] == full.screen.height
        assert event["kind"] == "observe"
        assert event["timestamp"].endswith("Z")
        assert {artifact["id"] for artifact in event["artifacts"]} == {
            artifact.id for artifact in full.artifacts
        }
        assert "path" not in json.dumps([
            item for item in events if item.get("event") == "artifact.created"
        ])
        current_observe_events = [
            item for item in events
            if item.get("event") == "observe"
            and item.get("snapshot_id") in {value.snapshot_id for value in observations.values()}
        ]
        assert all("title" not in item["window"] for item in current_observe_events)
        assert fixture.stem not in json.dumps(current_observe_events)

        positions = {
            (item.get("event"), item.get("artifact", {}).get("id")): index
            for index, item in enumerate(events)
            if item.get("event") == "artifact.created"
        }
        observe_positions = {
            item.get("snapshot_id"): index
            for index, item in enumerate(events)
            if item.get("event") == "observe"
        }
        for observed in observations.values():
            for artifact in observed.artifacts:
                assert positions[("artifact.created", artifact.id)] < observe_positions[observed.snapshot_id]

        evictions = [
            item for item in events
            if item.get("event") == "snapshot.evicted"
            and item.get("session_id") == computer.session_id
        ]
        assert {item["snapshot_id"] for item in evictions} == {
            value.snapshot_id for value in observations.values()
        }
        assert all(item["reason"] == "session_closed" for item in evictions)
        assert [item["snapshot_id"] for item in evictions] == sorted(
            item["snapshot_id"] for item in evictions
        )
    finally:
        if computer.session_id is not None and not session_closed:
            try:
                computer._client.request("session.close", {"session_id": computer.session_id})
            except Exception:
                pass
        for pid in cleanup_pids:
            subprocess.run(
                ["taskkill.exe", "/PID", str(pid), "/T"],
                check=False,
                capture_output=True,
            )
