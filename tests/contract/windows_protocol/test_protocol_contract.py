from __future__ import annotations

import json
from dataclasses import FrozenInstanceError
from pathlib import Path

import pytest

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.python_runtime.protocol import FrameDecoder, FramingError, encode_frame
from adh.sdk import (
    ADHError,
    CellRequest,
    Computer,
    ElementRef,
    WindowRef,
    doctor_public_api_details,
)
from adh.sdk._generated_capabilities import READY_METHODS, UNAVAILABLE_METHODS
from adh.sdk.protocol import (
    ProtocolDecodeError,
    VersionIdentity,
    cell_request,
    cell_result,
    decode_request,
    decode_response,
    doctor_report,
    encode_json,
    observation,
    session_info,
    session_lease_result,
    worker_cell_request,
)

ROOT = Path(__file__).resolve().parents[3]
FIXTURES = ROOT / "tests/contract/windows_protocol/fixtures"
IDENTITY = VersionIdentity(
    "0.1.10", "adh-runtime-sha256-32e4a326b12c32a262e7f153c631d370797569395dfa7ef323e305d04d943505"
)


def fixture(name: str) -> dict:
    return json.loads((FIXTURES / name).read_text(encoding="utf-8"))


def test_request_and_response_round_trip_semantics() -> None:
    request_value = fixture("request_observe.json")
    request = decode_request(json.dumps(request_value))
    assert request.model_dump() == request_value

    response_value = fixture("response_error.json")
    response = decode_response(json.dumps(response_value))
    assert response.error is not None
    assert response.error.code == "stale_element"
    assert json.loads(encode_json({
        "id": response.id, "adh_version": response.adh_version, "runtime_id": response.runtime_id,
        "ok": response.ok, "result": response.result,
        "error": response.error.model_dump() if response.error else None,
    })) == response_value


def test_unknown_fields_are_ignored_but_malformed_input_is_rejected() -> None:
    value = fixture("request_observe.json")
    value["future_field"] = {"safe": True}
    assert decode_request(json.dumps(value)).method == "computer.observe"
    with pytest.raises(ProtocolDecodeError):
        decode_request("not-json")
    with pytest.raises(ProtocolDecodeError):
        decode_request('{"id":"missing-fields"}')
    with pytest.raises(ProtocolDecodeError):
        decode_response('{"id":"x","adh_version":"0.1.10","runtime_id":"x","ok":false,"error":null}')


def test_observation_is_immutable_and_element_ref_is_delayed() -> None:
    model = observation(fixture("observation.json"))
    assert model.model_dump() == fixture("observation.json")
    assert model.element(99) == ElementRef("snap_000123", 99)
    with pytest.raises(FrozenInstanceError):
        model.snapshot_id = "changed"  # type: ignore[misc]
    with pytest.raises(ValueError):
        model.element(-1)


def test_observation_exposes_structured_hierarchy_and_snapshot_geometry() -> None:
    value = fixture("observation.json")
    value["elements"].append({
        "element_index": 2,
        "parent_index": 1,
        "depth": 1,
        "role": "button",
        "name": "Download",
        "value": None,
        "automation_id": "downloadButton",
        "class_name": "Button",
        "bounds": {"x": 100.0, "y": 200.0, "width": 40.0, "height": 20.0},
        "states": ["enabled", "visible"],
        "actions": [],
    })
    value["element_count"] = 2
    model = observation(value)
    child = model.element(2)

    assert model.parent(child) == model.element_summary(1)
    assert model.ancestors(child) == (model.element_summary(1),)
    assert model.descendants(model.element(1), role="button") == (
        model.element_summary(2),
    )
    assert model.element_summary(child).automation_id == "downloadButton"
    assert model.element_summary(child).class_name == "Button"
    assert model.element_bounds(child).model_dump() == {
        "x": 100.0,
        "y": 200.0,
        "width": 40.0,
        "height": 20.0,
    }
    assert model.element_center(child).model_dump() == {"x": 120.0, "y": 210.0}


def test_observation_ambiguity_returns_compact_candidate_differences() -> None:
    value = fixture("observation.json")
    value["elements"].extend([
        {
            "element_index": 2,
            "parent_index": 1,
            "depth": 1,
            "role": "button",
            "name": "Open",
            "value": None,
            "automation_id": "confirm",
            "class_name": "Button",
            "bounds": {"x": 100.0, "y": 200.0, "width": 40.0, "height": 20.0},
            "states": ["enabled", "visible"],
            "actions": [],
        },
        {
            "element_index": 3,
            "parent_index": 1,
            "depth": 1,
            "role": "button",
            "name": "Open",
            "value": None,
            "automation_id": "secondary",
            "class_name": "SplitButton",
            "bounds": {"x": 150.0, "y": 200.0, "width": 40.0, "height": 20.0},
            "states": ["enabled", "visible"],
            "actions": [],
        },
    ])
    value["element_count"] = 3
    model = observation(value)

    with pytest.raises(ADHError) as ambiguous:
        model.find(role="button", name="Open")

    candidates = ambiguous.value.info.details["candidates"]
    assert candidates[0]["automation_id"] == "confirm"
    assert candidates[0]["class_name"] == "Button"
    assert candidates[0]["parent_index"] == 1
    assert candidates[0]["bounds"]["x"] == 100.0
    assert candidates[0]["ancestors"][0]["element_index"] == 1
    assert model.find(role="button", name="Open", automation_id="confirm") == model.element(2)
    assert model.element_details(model.element(2))["automation_id"] == "confirm"


def test_observation_rejects_cross_snapshot_or_invalid_element_bounds() -> None:
    model = observation(fixture("observation.json"))

    with pytest.raises(ADHError) as stale:
        model.element_bounds(ElementRef("another-snapshot", 1))
    assert stale.value.info.code == "element_bounds_unavailable"
    assert stale.value.info.details["reason"] == "snapshot_mismatch"

    value = fixture("observation.json")
    value["elements"][0]["bounds"]["x"] = 850.0
    invalid = observation(value)
    with pytest.raises(ADHError) as outside:
        invalid.element_center(invalid.element(1))
    assert outside.value.info.code == "element_bounds_unavailable"
    assert outside.value.info.details["reason"] == "outside_screenshot"

    value = fixture("observation.json")
    value["elements"][0]["parent_index"] = 99
    with pytest.raises(ValueError, match="same observation"):
        observation(value)


def test_cell_dtos_and_worker_framing_round_trip() -> None:
    request = cell_request(fixture("cell_request.json"))
    worker_request = worker_cell_request(fixture("worker_cell_request.json"))
    result = cell_result(fixture("cell_result.json"))
    assert request.model_dump() == fixture("cell_request.json")
    assert result.model_dump() == fixture("cell_result.json")

    assert worker_request.model_dump() == fixture("worker_cell_request.json")

    framed = encode_frame(worker_request) + encode_frame(result)
    decoder = FrameDecoder()
    decoded = decoder.feed(framed[:3]) + decoder.feed(framed[3:17]) + decoder.feed(framed[17:])
    decoder.finish()
    assert decoded == [worker_request, result]
    with pytest.raises(ValueError):
        CellRequest("pass", timeout_ms=0)


def test_session_registry_dtos_round_trip() -> None:
    assert session_info(fixture("session_info.json")).model_dump() == fixture("session_info.json")
    assert session_lease_result(fixture("session_lease.json")).model_dump() == fixture("session_lease.json")


def test_worker_framing_rejects_oversize_and_eof() -> None:
    decoder = FrameDecoder(max_frame_bytes=3)
    with pytest.raises(FramingError):
        decoder.feed(b"\x00\x00\x00\x04")
    decoder = FrameDecoder()
    decoder.feed(b"\x00\x00\x00\x04{}")
    with pytest.raises(FramingError):
        decoder.finish()


def test_doctor_native_only_fixture_has_required_unavailable_state() -> None:
    report = doctor_report(fixture("doctor_native_only.json"))
    assert report.ready is False
    assert report.next_action == "repair_python_runtime"
    assert report.issues[0].code == "embedded_runtime_not_staged"
    assert report.platform_details["python_execution"]["worker_ready"] is False
    assert report.platform_details["python_execution"]["cli_adapter_ready"] is False
    assert report.platform_details["python_execution"]["mcp_adapter_ready"] is False
    assert report.platform_details["public_api"] == doctor_public_api_details()
    invalid = fixture("doctor_native_only.json")
    invalid["mode"] = "unknown"
    with pytest.raises(ValueError):
        doctor_report(invalid)


def test_identity_mismatch_is_rejected_before_result_use() -> None:
    with pytest.raises(ADHError) as error:
        IDENTITY.validate_peer(VersionIdentity("0.2.0", IDENTITY.runtime_id))
    assert error.value.info.code == "version_mismatch"
    with pytest.raises(ADHError) as error:
        IDENTITY.validate_peer(VersionIdentity("0.1.10", "other"))
    assert error.value.info.code == "runtime_identity_mismatch"


def test_fake_transport_correlation_timeout_and_malformed_response() -> None:
    def mismatch(raw: bytes, timeout_ms: int) -> bytes:
        del raw, timeout_ms
        return encode_json({
            "id": "wrong", "adh_version": IDENTITY.adh_version, "runtime_id": IDENTITY.runtime_id,
            "ok": True, "result": {}, "error": None,
        })

    with pytest.raises(ADHError) as error:
        WindowsPipeClient(FakeTransport(mismatch), IDENTITY).request("doctor")
    assert error.value.info.code == "protocol_correlation_mismatch"

    def timeout(raw: bytes, timeout_ms: int) -> bytes:
        del raw, timeout_ms
        raise TimeoutError

    with pytest.raises(ADHError) as error:
        WindowsPipeClient(FakeTransport(timeout), IDENTITY).request("doctor", timeout_ms=1)
    assert error.value.info.code == "timeout"

    client = WindowsPipeClient(FakeTransport(lambda raw, timeout: b"not-json"), IDENTITY)
    with pytest.raises(ProtocolDecodeError):
        client.request("doctor")


def test_computer_fake_transport_lists_apps_and_windows() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        result = (
            [{
                "id": r"exe:C:\\Windows\\System32\\notepad.exe",
                "name": "Notepad",
                "platform": "windows",
                "is_running": True,
                "pid": 1234,
                "windows": [],
            }]
            if request.method == "computer.list_apps"
            else [{
                "app": "notepad.exe", "id": 5678, "title": "Untitled - Notepad", "pid": 1234,
                "bounds": {"x": 20, "y": 30, "width": 800, "height": 600},
                "dpi": 144, "visible": True, "minimized": False, "maximized": True,
            }]
        )
        return encode_json({
            "id": request.id, "adh_version": IDENTITY.adh_version, "runtime_id": IDENTITY.runtime_id,
            "ok": True,
            "result": result,
            "error": None,
        })

    computer = Computer._from_client(WindowsPipeClient(FakeTransport(handler), IDENTITY))
    assert computer.list_apps()[0].name == "Notepad"
    window = computer.list_windows()[0]
    assert window.app == "notepad.exe" and window.id == 5678
    assert window.bounds is not None
    assert window.bounds.width == 800 and window.bounds.height == 600
    assert window.dpi == 144 and window.visible is True
    assert window.minimized is False and window.maximized is True


def test_computer_completed_actions_and_verify_payloads() -> None:
    requests = []

    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        requests.append(request)
        result = (
            {
                "ok": True,
                "matched": True,
                "attempts": 1,
                "last_snapshot_id": "snap_verify",
                "duration_ms": 7,
                "error": None,
            }
            if request.method == "computer.verify"
            else {"ok": True}
        )
        return encode_json({
            "id": request.id, "adh_version": IDENTITY.adh_version, "runtime_id": IDENTITY.runtime_id,
            "ok": True, "result": result, "error": None,
        })

    computer = Computer._from_client(WindowsPipeClient(FakeTransport(handler), IDENTITY))
    window = WindowRef("notepad.exe", 1, "Untitled - Notepad", 1234)
    element = ElementRef("snap_1", 4)

    assert computer.focus_window(window).ok
    assert computer.double_click(window, element=element, verify="none").ok
    assert computer.hover(window, element=element, verify="none").ok
    assert computer.perform_secondary(window, element=element, action="invoke", verify="none").ok
    assert computer.set_value(window, "replacement", element=element, verify="none").ok
    assert computer.drag(window, start=(10, 20), end=(30, 40), verify="none").ok
    verified = computer.verify(window, {"text_visible": "replacement"})
    assert verified.ok and verified.matched and verified.attempts == 1
    assert verified.last_snapshot_id == "snap_verify"

    assert [request.method for request in requests] == [
        "computer.focus_window",
        "computer.double_click",
        "computer.hover",
        "computer.perform_secondary",
        "computer.set_value",
        "computer.drag",
        "computer.verify",
    ]
    assert requests[3].params["action"] == "invoke"
    assert requests[4].params["value"] == "replacement"
    assert requests[5].params["start"] == {"x": 10.0, "y": 20.0}
    assert requests[6].params["condition"] == {"text_visible": "replacement"}


def test_generated_method_inventory_matches_public_surface() -> None:
    expected = {
        "connect", "list_apps", "list_displays", "get_display", "list_windows", "get_window",
        "launch_app", "focus_window", "observe", "observe_desktop", "project_to_desktop",
        "click", "double_click", "hover", "perform_secondary", "type_text", "set_value", "press_key",
        "press_global_key", "scroll", "drag", "drag_desktop", "verify",
    }
    assert READY_METHODS | set(UNAVAILABLE_METHODS) == expected
    assert len(READY_METHODS) == 23
    assert all(hasattr(Computer, name) for name in expected)
