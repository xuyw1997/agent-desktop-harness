from __future__ import annotations

from typing import Any

import pytest

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.sdk import ADHActionError, Computer, ElementRef, WindowRef
from adh.sdk.protocol import VersionIdentity, decode_request, encode_json


IDENTITY = VersionIdentity("0.1.10", "runtime-stage4")
WINDOW = WindowRef("notepad.exe", "hwnd:0000000000001234", "Stage 4", 1234)
ELEMENT = ElementRef("snapshot-stage4", 7)


def successful(request: Any) -> bytes:
    return encode_json({
        "id": request.id,
        "adh_version": IDENTITY.adh_version,
        "runtime_id": IDENTITY.runtime_id,
        "ok": True,
        "result": {"ok": True},
        "error": None,
    })


def test_stage4_ready_actions_use_element_refs_and_normalized_dtos() -> None:
    calls: list[tuple[str, dict[str, Any]]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        calls.append((request.method, dict(request.params)))
        return successful(request)

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage4",
    )
    assert computer.click(WINDOW, element=ELEMENT).ok
    assert computer.hover(WINDOW, element=ELEMENT).ok
    assert computer.hover(WINDOW, at=(40, 50), verify="none").ok
    assert computer.type_text(WINDOW, "secret text", element=ELEMENT).ok
    assert computer.press_key(WINDOW, key="Control_L+s").ok
    assert computer.press_key(WINDOW, keys=["Alt", "h", "12", "Return"]).ok
    assert computer.scroll(WINDOW, dy=240, element=ELEMENT).ok
    assert computer.scroll(WINDOW, dx=-120, at=(25, 30)).ok

    assert [method for method, _ in calls] == [
        "computer.click",
        "computer.hover",
        "computer.hover",
        "computer.type_text",
        "computer.press_key",
        "computer.press_key",
        "computer.scroll",
        "computer.scroll",
    ]
    assert all(params["session_id"] == "session-stage4" for _, params in calls)
    assert calls[0][1]["element"] == {
        "snapshot_id": "snapshot-stage4",
        "element_index": 7,
    }
    assert "element_index" not in calls[0][1]
    assert calls[1][1]["element"] == calls[0][1]["element"]
    assert calls[2][1]["at"] == {"x": 40.0, "y": 50.0}
    assert calls[3][1]["text"] == "secret text"
    assert calls[4][1]["key"] == "Control_L+s"
    assert calls[5][1]["keys"] == ["Alt", "h", "12", "Return"]
    assert calls[6][1]["dy"] == 240
    assert calls[7][1]["at"] == {"x": 25.0, "y": 30.0}


@pytest.mark.parametrize(
    ("code", "recovery"),
    [
        ("missing_snapshot", "observe"),
        ("unknown_element_index", "observe"),
        ("stale_element", "observe"),
        ("unsupported_action", None),
        ("verification_failed", "observe"),
    ],
)
def test_stage4_remote_action_failures_raise_adh_action_error(
    code: str,
    recovery: str | None,
) -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        return encode_json({
            "id": request.id,
            "adh_version": IDENTITY.adh_version,
            "runtime_id": IDENTITY.runtime_id,
            "ok": False,
            "result": None,
            "error": {
                "code": code,
                "message": "action rejected",
                "recovery": recovery,
                "retryable": recovery is not None,
                "details": {"snapshot_id": ELEMENT.snapshot_id},
            },
        })

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage4",
    )
    with pytest.raises(ADHActionError) as raised:
        computer.click(WINDOW, element=ELEMENT)
    assert raised.value.info.code == code
    assert raised.value.info.recovery == recovery
    assert raised.value.result.ok is False


def test_stage4_invalid_action_options_fail_before_transport() -> None:
    def unexpected(raw: bytes, timeout_ms: int) -> bytes:
        del raw, timeout_ms
        raise AssertionError("invalid requests must not reach the daemon")

    computer = Computer(
        WindowsPipeClient(FakeTransport(unexpected), IDENTITY),
        "session-stage4",
    )
    with pytest.raises(ValueError):
        computer.click(WINDOW)
    with pytest.raises(ValueError):
        computer.click(WINDOW, element=ELEMENT, at=(1, 2))
    with pytest.raises(ValueError):
        computer.hover(WINDOW)
    with pytest.raises(ValueError):
        computer.hover(WINDOW, element=ELEMENT, at=(1, 2))
    with pytest.raises(ValueError):
        computer.press_key(WINDOW)
    with pytest.raises(ValueError, match="use PLUS"):
        computer.press_key(WINDOW, key="CTRL++")
    with pytest.raises(TypeError, match="not a string"):
        computer.press_key(WINDOW, keys="CTRL+S")
    with pytest.raises(ValueError, match="at least one"):
        computer.press_key(WINDOW, keys=[])
    with pytest.raises(ValueError, match="use PLUS"):
        computer.press_global_key("CTRL++")
    with pytest.raises(ValueError):
        computer.scroll(WINDOW)
    with pytest.raises(ADHActionError) as background:
        computer.click(WINDOW, element=ELEMENT, delivery="background")
    assert background.value.info.code == "background_unavailable"


def test_named_plus_chords_and_literal_plus_sequences_preserve_their_contract() -> None:
    calls: list[tuple[str, dict[str, Any]]] = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        calls.append((request.method, dict(request.params)))
        return successful(request)

    computer = Computer(
        WindowsPipeClient(FakeTransport(handler), IDENTITY),
        "session-stage4",
    )

    assert computer.press_key(WINDOW, key="CTRL+PLUS").ok
    assert computer.press_key(WINDOW, keys=["+", "12"]).ok

    assert calls[0][1]["key"] == "CTRL+PLUS"
    assert calls[0][1]["keys"] is None
    assert calls[1][1]["key"] is None
    assert calls[1][1]["keys"] == ["+", "12"]
