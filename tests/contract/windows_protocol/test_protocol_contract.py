from __future__ import annotations

import json
from dataclasses import FrozenInstanceError
from pathlib import Path

import pytest

from adh.ipc.windows_client import FakeTransport, WindowsPipeClient
from adh.python_runtime.protocol import FrameDecoder, FramingError, encode_frame
from adh.sdk import (
    ADHActionError,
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
    "0.1.0", "adh-runtime-sha256-32e4a326b12c32a262e7f153c631d370797569395dfa7ef323e305d04d943505"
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
        decode_response('{"id":"x","adh_version":"0.1.0","runtime_id":"x","ok":false,"error":null}')


def test_observation_is_immutable_and_element_ref_is_delayed() -> None:
    model = observation(fixture("observation.json"))
    assert model.model_dump() == fixture("observation.json")
    assert model.element(99) == ElementRef("snap_000123", 99)
    with pytest.raises(FrozenInstanceError):
        model.snapshot_id = "changed"  # type: ignore[misc]
    with pytest.raises(ValueError):
        model.element(-1)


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
        IDENTITY.validate_peer(VersionIdentity("0.1.0", "other"))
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


def test_computer_fake_transport_and_deferred_methods() -> None:
    def handler(raw: bytes, timeout_ms: int) -> bytes:
        del timeout_ms
        request = decode_request(raw)
        assert request.method == "computer.list_windows"
        return encode_json({
            "id": request.id, "adh_version": IDENTITY.adh_version, "runtime_id": IDENTITY.runtime_id,
            "ok": True,
            "result": [{"app": "notepad.exe", "id": 5678, "title": "Untitled - Notepad", "pid": 1234}],
            "error": None,
        })

    computer = Computer._from_client(WindowsPipeClient(FakeTransport(handler), IDENTITY))
    assert computer.list_windows()[0] == WindowRef("notepad.exe", 5678, "Untitled - Notepad", 1234)
    with pytest.raises(ADHError) as error:
        computer.list_apps()
    assert error.value.info.code == "platform_not_supported"
    with pytest.raises(ADHActionError) as error:
        computer.double_click(WindowRef("notepad.exe", 1, None, None))
    assert error.value.info.code == "unsupported_action"
    assert error.value.result.ok is False


def test_generated_method_inventory_matches_public_surface() -> None:
    expected = {
        "connect", "list_apps", "list_windows", "get_window", "launch_app", "focus_window", "observe",
        "click", "double_click", "perform_secondary", "type_text", "set_value", "press_key", "scroll", "drag", "verify",
    }
    assert READY_METHODS | set(UNAVAILABLE_METHODS) == expected
    assert len(READY_METHODS) == 9
    assert all(hasattr(Computer, name) for name in expected)
