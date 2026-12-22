use adh_protocol::{
    CellRequest, CellResult, DoctorReport, Observation, RequestEnvelope, ResponseEnvelope,
    SessionInfo, SessionLeaseResult, VersionIdentity, WorkerCellRequest,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

fn round_trip<T>(source: &str)
where
    T: DeserializeOwned + Serialize,
{
    let original: Value = serde_json::from_str(source).expect("fixture is valid JSON");
    let decoded: T = serde_json::from_value(original.clone()).expect("fixture matches Rust DTO");
    let encoded = serde_json::to_value(decoded).expect("Rust DTO encodes");
    assert_eq!(original, encoded);
}

#[test]
fn request_round_trip_matches_golden_semantics() {
    round_trip::<RequestEnvelope>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/request_observe.json"
    ));
}

#[test]
fn response_round_trip_matches_golden_semantics() {
    let source =
        include_str!("../../../../../tests/contract/windows_protocol/fixtures/response_error.json");
    round_trip::<ResponseEnvelope>(source);
    let response: ResponseEnvelope = serde_json::from_str(source).unwrap();
    assert!(response.validate().is_ok());
}

#[test]
fn observation_round_trip_matches_golden_semantics() {
    round_trip::<Observation>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/observation.json"
    ));
}

#[test]
fn execution_dtos_match_golden_semantics() {
    round_trip::<CellRequest>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/cell_request.json"
    ));
    round_trip::<CellResult>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/cell_result.json"
    ));
    round_trip::<WorkerCellRequest>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/worker_cell_request.json"
    ));
    round_trip::<SessionInfo>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/session_info.json"
    ));
    round_trip::<SessionLeaseResult>(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/session_lease.json"
    ));
}

#[test]
fn doctor_fixture_is_canonical_and_unready() {
    let source = include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/doctor_native_only.json"
    );
    round_trip::<DoctorReport>(source);
    let report: DoctorReport = serde_json::from_str(source).unwrap();
    assert!(!report.ready);
    assert!(report.validate().is_ok());
}

#[test]
fn unknown_fields_are_forward_compatible() {
    let mut value: Value = serde_json::from_str(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/request_observe.json"
    ))
    .unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert("future_field".into(), Value::Bool(true));
    let request: RequestEnvelope = serde_json::from_value(value).unwrap();
    assert_eq!(request.method, "computer.observe");
}

#[test]
fn malformed_input_is_rejected() {
    assert!(serde_json::from_str::<RequestEnvelope>(r#"{"id":"missing-fields"}"#).is_err());
    assert!(serde_json::from_str::<CellRequest>(r#"{"code":42}"#).is_err());

    let mut doctor: Value = serde_json::from_str(include_str!(
        "../../../../../tests/contract/windows_protocol/fixtures/doctor_native_only.json"
    ))
    .unwrap();
    doctor["mode"] = Value::String("unknown".into());
    assert!(serde_json::from_value::<DoctorReport>(doctor).is_err());
}

#[test]
fn identity_mismatch_codes_are_stable() {
    let expected = VersionIdentity {
        adh_version: "0.1.10".into(),
        runtime_id: "runtime-a".into(),
    };
    let version_error = expected
        .validate_peer(&VersionIdentity {
            adh_version: "0.2.0".into(),
            runtime_id: "runtime-a".into(),
        })
        .unwrap_err();
    assert_eq!(version_error.code(), "version_mismatch");
    let runtime_error = expected
        .validate_peer(&VersionIdentity {
            adh_version: "0.1.10".into(),
            runtime_id: "runtime-b".into(),
        })
        .unwrap_err();
    assert_eq!(runtime_error.code(), "runtime_identity_mismatch");
}
