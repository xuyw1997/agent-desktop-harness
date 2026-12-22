from __future__ import annotations

from typing import Any

import pytest

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.sdk import Computer, Observation, Rect, WindowRef
from adh.sdk.errors import ADHError
from adh.sdk.protocol import VersionIdentity, decode_request, encode_json


IDENTITY = VersionIdentity("0.1.10", "runtime-stage3")


def response(request: Any, result: Any) -> bytes:
    return encode_json({
        "id": request.id,
        "adh_version": IDENTITY.adh_version,
        "runtime_id": IDENTITY.runtime_id,
        "ok": True,
        "result": result,
        "error": None,
    })


def error_response(request: Any, error: dict[str, object]) -> bytes:
    return encode_json({
        "id": request.id,
        "adh_version": IDENTITY.adh_version,
        "runtime_id": IDENTITY.runtime_id,
        "ok": False,
        "result": None,
        "error": error,
    })


def window() -> dict[str, object]:
    return {
        "app": "notepad.exe",
        "id": "hwnd:0000000000001234",
        "title": "Stage 3 - Notepad",
        "pid": 1234,
        "bounds": {"x": -1920.0, "y": 50.0, "width": 800.0, "height": 600.0},
        "dpi": 144,
        "visible": True,
        "minimized": False,
        "maximized": True,
    }


def expected_window() -> WindowRef:
    return WindowRef(
        app="notepad.exe",
        id="hwnd:0000000000001234",
        title="Stage 3 - Notepad",
        pid=1234,
        bounds=Rect(x=-1920.0, y=50.0, width=800.0, height=600.0),
        dpi=144,
        visible=True,
        minimized=False,
        maximized=True,
    )


def observation(include_screenshot: bool, include_tree: bool) -> dict[str, object]:
    artifacts: list[dict[str, object]] = []
    if include_screenshot:
        artifacts.append({
            "id": "artifact_image",
            "kind": "image",
            "media_type": "image/png",
            "path": r"C:\ADH\artifacts\image.png",
            "size_bytes": 64,
            "sha256": None,
            "redacted": False,
            "truncated": False,
        })
    if include_tree:
        artifacts.append({
            "id": "artifact_tree",
            "kind": "tree",
            "media_type": "application/json",
            "path": r"C:\ADH\artifacts\tree.json",
            "size_bytes": 128,
            "sha256": None,
            "redacted": False,
            "truncated": False,
        })
    return {
        "session_id": "session-stage3",
        "snapshot_id": "snapshot-stage3",
        "platform": "windows",
        "capture_scope": "window",
        "capture_failures": (
            [
                {
                    "attempt": 1,
                    "stage": "build_updated_cache",
                    "message": "transient provider cache failure (0x80004005)",
                    "hresult": "0x80004005",
                }
            ]
            if include_tree
            else []
        ),
        "window": window(),
        "screen": {
            "coordinate_space": "window_screenshot",
            "width": 800,
            "height": 600,
            "scale": 1.5,
            "window_origin": {"x": -1920.0, "y": 50.0},
        } if include_screenshot else None,
        "tree": "[0] window Stage 3 - Notepad\n" if include_tree else None,
        "elements": [{
            "element_index": 0,
            "parent_index": None,
            "depth": 0,
            "role": "window",
            "name": "Stage 3 - Notepad",
            "value": None,
            "automation_id": "Stage3Window",
            "class_name": "Notepad",
            "bounds": {"x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0},
            "states": ["enabled", "visible", "keyboard_focusable", "focused"],
            "actions": [],
        }] if include_tree else [],
        "element_count": 1 if include_tree else 0,
        "raw_node_count": 1 if include_tree else 0,
        "text_truncated": False,
        "structure_stable": True if include_tree else None,
        "capture_attempts": 2 if include_tree else 0,
        "artifacts": artifacts,
    }


def test_stage3_sdk_routes_session_and_normalized_dtos() -> None:
    calls: list[tuple[str, dict[str, object]]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        params = dict(request.params)
        calls.append((request.method, params))
        assert params["session_id"] == "session-stage3"
        if request.method == "computer.list_windows":
            return response(request, [window()])
        if request.method == "computer.get_window":
            return response(request, window())
        if request.method == "computer.launch_app":
            return response(request, {
                "app": {
                    "id": "notepad.exe",
                    "name": "notepad.exe",
                    "platform": "windows",
                    "is_running": True,
                    "pid": 1234,
                    "windows": [window()],
                },
                "started": True,
                "windows": [window()],
            })
        raise AssertionError(request.method)

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )
    listed = computer.list_windows("notepad")
    assert listed == [expected_window()]
    assert computer.get_window(listed[0]) == listed[0]
    launched = computer.launch_app(
        r"C:\Windows\System32\notepad.exe",
        args=["file with spaces.txt"],
        wait_for_window=1.25,
    )
    assert launched.started is True
    assert calls[1][1]["window_id"] == "hwnd:0000000000001234"
    assert calls[2][1]["args"] == ["file with spaces.txt"]
    assert calls[2][1]["wait_for_window_ms"] == 1250


def test_get_window_waits_for_a_new_window_and_excludes_the_prior_inventory() -> None:
    calls = 0
    old = {
        **window(),
        "app": "chrome.exe",
        "title": "打开",
    }
    new = {
        **window(),
        "app": "chrome.exe",
        "id": "hwnd:0000000000005678",
        "title": "打开",
    }

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        nonlocal calls
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.list_windows"
        assert request.params["app"] == "chrome.exe"
        calls += 1
        return response(request, [old] if calls == 1 else [old, new])

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )
    found = computer.get_window(
        app="chrome.exe",
        title_contains="打开",
        exclude_ids={"hwnd:0000000000001234"},
        timeout=0.1,
        interval=0.001,
    )

    assert found.id == "hwnd:0000000000005678"
    assert found.title == "打开"
    assert calls == 2


def test_get_window_wait_validates_durations_and_reports_timeout() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        return response(request, [])

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )

    with pytest.raises(ValueError, match="interval must be greater than zero"):
        computer.get_window(app="chrome.exe", timeout=1, interval=0)
    with pytest.raises(ADHError) as failure:
        computer.get_window(app="chrome.exe", timeout=0.001, interval=0.001)
    assert failure.value.info.code == "window_not_found"
    assert failure.value.info.details["query"]["timeout_ms"] == 1


def test_get_window_accepts_one_excluded_window_id() -> None:
    seen_requests = 0

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        nonlocal seen_requests
        del timeout_ms
        request = decode_request(raw)
        seen_requests += 1
        return response(request, [window()])

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )

    with pytest.raises(ADHError) as failure:
        computer.get_window(
            app="notepad.exe",
            exclude_ids="hwnd:0000000000001234",
        )
    assert failure.value.info.code == "window_not_found"
    assert seen_requests == 1


def test_stage3_observe_supports_all_four_artifact_flag_combinations() -> None:
    requested: list[tuple[bool, bool]] = []
    observations: dict[tuple[bool, bool], Observation] = {}

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        screenshot = bool(request.params["include_screenshot"])
        tree = bool(request.params["include_tree"])
        assert request.params["session_id"] == "session-stage3"
        assert request.params["window_id"] == "hwnd:0000000000001234"
        requested.append((screenshot, tree))
        return response(request, observation(screenshot, tree))

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )
    target = expected_window()
    for screenshot, tree in ((False, False), (False, True), (True, False), (True, True)):
        observed = computer.observe(
            target,
            include_screenshot=screenshot,
            include_tree=tree,
        )
        observations[(screenshot, tree)] = observed
        assert (observed.screen is not None) is screenshot
        assert observed.capture_scope == "window"
        assert (observed.tree is not None) is tree
        assert any(item.kind == "image" for item in observed.artifacts) is screenshot
        assert any(item.kind == "tree" for item in observed.artifacts) is tree
        if screenshot:
            assert observed.screen is not None
            assert observed.screen.coordinate_space == "window_screenshot"
            assert observed.screen.width == 800
            assert observed.screen.height == 600
        if tree:
            assert observed.element(0).snapshot_id == observed.snapshot_id
            element = observed.element_summary(0)
            assert element.states == (
                "enabled",
                "visible",
                "keyboard_focusable",
                "focused",
            )
            assert element.automation_id == "Stage3Window"
            assert element.class_name == "Notepad"
    assert requested == [(False, False), (False, True), (True, False), (True, True)]

    tree_only = observations[(False, True)]
    screenshot_and_tree = observations[(True, True)]
    assert tree_only.tree == screenshot_and_tree.tree
    assert tree_only.elements == screenshot_and_tree.elements
    assert tree_only.structure_stable == screenshot_and_tree.structure_stable
    assert tree_only.capture_attempts == screenshot_and_tree.capture_attempts
    assert tree_only.capture_failures[0]["attempt"] == 1


def test_stage3_observe_preserves_bounded_uia_provider_failure_facts() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        return error_response(request, {
            "code": "uia_observation_provider_failed",
            "message": "UIA provider/cache capture failed after 2 attempt(s)",
            "recovery": "observe_again",
            "retryable": True,
            "details": {
                "capture_attempts": 2,
                "provider_failures": [
                    {
                        "attempt": 1,
                        "stage": "build_updated_cache",
                        "message": "Malformed Cacheresponse pTreeStructure String (0x80004005)",
                        "hresult": "0x80004005",
                    },
                    {
                        "attempt": 2,
                        "stage": "walk_cached_tree",
                        "message": "provider cache traversal failed (0x80004005)",
                        "hresult": "0x80004005",
                    },
                ],
            },
        })

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )

    with pytest.raises(ADHError) as raised:
        computer.observe(expected_window())

    assert raised.value.info.code == "uia_observation_provider_failed"
    assert raised.value.info.retryable is True
    assert raised.value.info.details["capture_attempts"] == 2
    failures = raised.value.info.details["provider_failures"]
    assert isinstance(failures, list)
    assert failures[0]["hresult"] == "0x80004005"


def test_get_window_allows_exclude_ids_only_wait() -> None:
    old = dict(window(), id="hwnd:0000000000001234", title="Main")
    new = dict(window(), id="hwnd:0000000000005678", app="dialoghost.exe", title="Dialog")
    calls = 0

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        nonlocal calls
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.list_windows"
        assert request.params["app"] is None
        calls += 1
        return response(request, [old] if calls == 1 else [old, new])

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )
    found = computer.get_window(
        exclude_ids={"hwnd:0000000000001234"},
        timeout=0.1,
        interval=0.001,
    )
    assert found.id == "hwnd:0000000000005678"
    assert calls == 2


def test_observe_without_tree_fails_fast_on_element_queries() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        return response(request, observation(False, False))

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage3",
    )
    obs = computer.observe(expected_window(), include_screenshot=False, include_tree=False)
    assert obs.tree is None
    with pytest.raises(ValueError, match="include_tree=True"):
        obs.find(role="button", name="Save")
    with pytest.raises(ValueError, match="include_tree=True"):
        obs.element(0)
