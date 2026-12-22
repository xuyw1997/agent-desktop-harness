from __future__ import annotations

from typing import Any

import pytest

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.sdk import ADHError, Computer, Rect, WindowRef
from adh.sdk.protocol import VersionIdentity, decode_request, encode_json, observation


IDENTITY = VersionIdentity("0.1.10", "runtime-stage7")
EDGE = WindowRef("msedge.exe", "hwnd:0000000000001234", "Invoice", 1234)


def display(display_id: str, x: int, primary: bool, scale: float) -> dict[str, object]:
    return {
        "id": display_id,
        "name": display_id.removeprefix("display:"),
        "primary": primary,
        "bounds": {"x": float(x), "y": 0.0, "width": 1920.0, "height": 1080.0},
        "work_area": {"x": float(x), "y": 0.0, "width": 1920.0, "height": 1040.0},
        "scale": scale,
        "topology_generation": "topology:abc",
    }


LEFT = display("display:left", -1920, False, 1.5)
PRIMARY = display("display:primary", 0, True, 1.0)


def response(request: Any, result: Any) -> bytes:
    return encode_json({
        "id": request.id,
        "adh_version": IDENTITY.adh_version,
        "runtime_id": IDENTITY.runtime_id,
        "ok": True,
        "result": result,
        "error": None,
    })


def window_observation(origin_x: float = -1800.0) -> Any:
    return observation({
        "session_id": "session-stage7",
        "snapshot_id": "snapshot-window",
        "platform": "windows",
        "capture_scope": "window",
        "capture_failures": [],
        "window": EDGE.model_dump(),
        "screen": {
            "coordinate_space": "window_screenshot",
            "width": 1200,
            "height": 800,
            "scale": 1.5,
            "window_origin": {"x": origin_x, "y": 100.0},
            "display_origin": None,
        },
        "tree": None,
        "elements": [],
        "element_count": 0,
        "raw_node_count": 0,
        "text_truncated": False,
        "structure_stable": None,
        "capture_attempts": 0,
        "artifacts": [],
    })


def test_desktop_sdk_routes_display_observation_and_global_actions() -> None:
    calls: list[tuple[str, dict[str, Any]]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        params = dict(request.params)
        calls.append((request.method, params))
        if request.method == "computer.list_displays":
            return response(request, [LEFT, PRIMARY])
        if request.method == "computer.get_display":
            return response(request, LEFT)
        if request.method == "computer.observe_desktop":
            return response(request, {
                "session_id": "session-stage7",
                "snapshot_id": "snapshot-desktop",
                "platform": "windows",
                "capture_scope": "display",
                "foreground_window": EDGE.model_dump(),
                "display": LEFT,
                "screen": {
                    "coordinate_space": "display_screenshot",
                    "width": 1920,
                    "height": 1080,
                    "scale": 1.5,
                    "window_origin": None,
                    "display_origin": {"x": -1920.0, "y": 0.0},
                },
                "artifacts": [],
            })
        if request.method in {"computer.press_global_key", "computer.drag_desktop"}:
            return response(request, {"ok": True})
        raise AssertionError(request.method)

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage7",
    )
    displays = computer.list_displays()
    assert displays[0].bounds.x == -1920
    selected = computer.get_display(window=EDGE)
    desktop = computer.observe_desktop(selected)
    assert desktop.capture_scope == "display"
    assert desktop.foreground_window == EDGE
    assert desktop.screen.coordinate_space == "display_screenshot"
    assert computer.press_global_key("Win+Shift+T", expected_foreground=EDGE).ok
    assert computer.drag_desktop(desktop, start=(170, 150), end=(470, 350)).ok

    assert calls[1][1]["window_id"] == EDGE.id
    assert calls[2][1]["display"] == LEFT
    assert calls[3][1]["expected_foreground"] == EDGE.model_dump()
    assert calls[4][1]["display"]["topology_generation"] == "topology:abc"
    assert calls[4][1]["start"] == {"x": 170.0, "y": 150.0}
    assert all(params["session_id"] == "session-stage7" for _, params in calls)


def test_projection_uses_display_local_pixels_with_negative_virtual_origin() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.list_displays"
        return response(request, [LEFT, PRIMARY])

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage7",
    )
    projected = computer.project_to_desktop(
        window_observation(),
        Rect(x=50, y=50, width=300, height=200),
    )
    assert projected.display.id == "display:left"
    assert projected.rect == Rect(x=170, y=150, width=300, height=200)


def test_projection_rejects_cross_display_regions_and_drag_bounds() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        if request.method == "computer.list_displays":
            return response(request, [LEFT, PRIMARY])
        if request.method == "computer.observe_desktop":
            return response(request, {
                "session_id": "session-stage7",
                "snapshot_id": "snapshot-desktop",
                "platform": "windows",
                "capture_scope": "display",
                "foreground_window": EDGE.model_dump(),
                "display": LEFT,
                "screen": {
                    "coordinate_space": "display_screenshot",
                    "width": 1920,
                    "height": 1080,
                    "scale": 1.5,
                    "window_origin": None,
                    "display_origin": {"x": -1920.0, "y": 0.0},
                },
                "artifacts": [],
            })
        raise AssertionError(request.method)

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage7",
    )
    with pytest.raises(ADHError) as raised:
        computer.project_to_desktop(
            window_observation(-100),
            Rect(x=0, y=0, width=300, height=200),
        )
    assert raised.value.info.code == "cross_display_region"

    left = computer.list_displays()[0]
    desktop = computer.observe_desktop(left)
    with pytest.raises(ValueError, match="outside"):
        computer.drag_desktop(desktop, start=(-1, 10), end=(20, 20))


def test_display_selector_validation_is_local() -> None:
    def unexpected(raw: bytes, timeout_ms: int) -> bytes:
        del raw, timeout_ms
        raise AssertionError("invalid requests must not reach the daemon")

    computer = Computer(
        WindowsPipeClient(FakeTransport(unexpected), IDENTITY),
        "session-stage7",
    )
    with pytest.raises(ValueError, match="exactly one"):
        computer.get_display()
    with pytest.raises(ValueError, match="exactly one"):
        computer.get_display("display:left", primary=True)
    with pytest.raises(ValueError, match="non-empty"):
        computer.press_global_key("")


def test_click_can_bind_a_point_to_a_fresh_window_observation() -> None:
    calls: list[dict[str, Any]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.click"
        calls.append(dict(request.params))
        return response(request, {"ok": True})

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage7",
    )
    state = window_observation()

    assert computer.click(
        EDGE,
        at=(320, 240),
        observation=state,
        max_age_ms=750,
        verify="none",
    ).ok
    assert calls[0]["point_guard"] == {
        "snapshot_id": "snapshot-window",
        "max_age_ms": 750,
    }
    assert calls[0]["at"] == {"x": 320.0, "y": 240.0}


def test_hover_can_bind_a_point_to_a_fresh_window_observation() -> None:
    calls: list[dict[str, Any]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.hover"
        calls.append(dict(request.params))
        return response(request, {"ok": True})

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage7",
    )
    state = window_observation()

    assert computer.hover(
        EDGE,
        at=(320, 240),
        observation=state,
        max_age_ms=750,
        verify="none",
    ).ok
    assert calls[0]["point_guard"] == {
        "snapshot_id": "snapshot-window",
        "max_age_ms": 750,
    }


def test_observed_point_validation_rejects_unsafe_local_inputs() -> None:
    def unexpected(raw: bytes, timeout_ms: int) -> bytes:
        del raw, timeout_ms
        raise AssertionError("invalid requests must not reach the daemon")

    computer = Computer(
        WindowsPipeClient(FakeTransport(unexpected), IDENTITY),
        "session-stage7",
    )
    state = window_observation()
    with pytest.raises(ValueError, match="outside"):
        computer.click(EDGE, at=(1200, 100), observation=state)
    with pytest.raises(ValueError, match="between 1 and 5000"):
        computer.click(EDGE, at=(100, 100), observation=state, max_age_ms=0)
    with pytest.raises(ValueError, match="different window"):
        computer.click(
            WindowRef("msedge.exe", "hwnd:other", "Other", 1234),
            at=(100, 100),
            observation=state,
        )
