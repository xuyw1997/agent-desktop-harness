from __future__ import annotations

import json
from pathlib import Path

import pytest

from adh.rpa import run_robot, validate_robot
from adh.rpa_source_health import scan_rpa_source_health


def _task(path: Path, body: str = "    Log    healthy\n") -> Path:
    source = path / "task.robot"
    source.write_text(f"*** Tasks ***\nHealth Check\n{body}", encoding="utf-8")
    return source


@pytest.mark.parametrize("name", ["helper.py", "defaults.yaml", "input.json"])
def test_validator_rejects_non_utf8_source_without_crashing(
    tmp_path: Path,
    name: str,
) -> None:
    _task(tmp_path)
    (tmp_path / name).write_bytes(b"value = '\xff'\n")

    result = validate_robot(tmp_path)

    assert result["ok"] is False
    assert result["issues"] == [f"invalid_source_utf8:{name}:1"]
    finding = result["diagnostics"]["source_health"]["findings"][0]
    assert finding == {
        "severity": "error",
        "code": "invalid_source_utf8",
        "path": name,
        "line": 1,
        "message": "source file cannot be decoded as UTF-8",
    }


def test_validator_rejects_non_utf8_robot_without_secondary_missing_tasks_issue(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_bytes(b"*** Tasks ***\nBroken\n    Log    \xff\n")

    result = validate_robot(source)

    assert result["issues"] == ["invalid_source_utf8:task.robot:3"]


def test_validator_reports_replacement_character_and_question_mark_corruption(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Variables ***\n"
        "${BROKEN_LABEL}    \ufffd\n"
        "${BROKEN_SELECTOR}    ???\n\n"
        "*** Tasks ***\n"
        "Health Check\n"
        "    Log    ${BROKEN_LABEL} ${BROKEN_SELECTOR}\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["issues"] == [
        "unicode_replacement_character:task.robot:2",
        "possible_encoding_corruption:task.robot:3",
    ]


def test_ephemeral_persistence_check_ignores_live_property_reads_and_inert_fixtures(
    tmp_path: Path,
) -> None:
    _task(tmp_path)
    (tmp_path / "helper.py").write_text(
        "def current_index(item):\n    return item.element_index\n",
        encoding="utf-8",
    )
    (tmp_path / "cached.json").write_text(
        json.dumps({"snapshot_id": "snapshot_123", "element_index": 7}),
        encoding="utf-8",
    )
    fixture_dir = tmp_path / "fixtures"
    fixture_dir.mkdir()
    (fixture_dir / "observation.fixture.json").write_text(
        json.dumps({
            "fixture_type": "adh.observation",
            "actionable": False,
            "observation": {"snapshot_id": "snapshot_history", "element_index": 4},
        }),
        encoding="utf-8",
    )

    result = validate_robot(tmp_path)

    assert result["issues"] == ["ephemeral_element_reference:cached.json"]
    findings = result["diagnostics"]["source_health"]["findings"]
    assert {item["path"] for item in findings} == {"cached.json"}


def test_observed_point_is_traceable_from_current_observation_geometry(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Safe Coordinate Fallback\n"
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Observe Window    ${window}\n"
        "    ${element}=    Get Element    ${observation}    0\n"
        "    ${center}=    Get Element Center    ${observation}    ${element}\n"
        "    Click Observed Point    ${window}    ${observation}    ${center.x}    ${center.y}\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
    assert result["issues"] == []
    assert result["warnings"] == []


def test_hover_observed_point_uses_the_same_traceability_rule(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Safe Hover\n"
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Observe Window    ${window}\n"
        "    ${element}=    Get Element    ${observation}    0\n"
        "    ${center}=    Get Element Center    ${observation}    ${element}\n"
        "    Hover Observed Point    ${window}    ${observation}    ${center.x}    ${center.y}\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
    assert result["issues"] == []


def test_observed_point_rejects_untraceable_observation_and_coordinates(tmp_path: Path) -> None:
    source = _task(
        tmp_path,
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Set Variable    historical\n"
        "    ${x}=    Set Variable    10\n"
        "    ${y}=    Set Variable    20\n"
        "    Click Observed Point    ${window}    ${observation}    ${x}    ${y}\n",
    )

    result = validate_robot(source)

    assert result["issues"] == ["untraceable_observed_point:task.robot:7"]


def test_annotated_pure_coordinate_helper_is_an_accepted_source(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Pure Helper Coordinate\n"
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Observe Window    ${window}\n"
        "    ${point}=    Compute Point    ${observation}    # adh: pure-coordinate-helper\n"
        "    Click Observed Point    ${window}    ${observation}    ${point.x}    ${point.y}\n\n"
        "*** Keywords ***\n"
        "Compute Point\n"
        "    [Arguments]    ${observation}\n"
        "    ${point}=    Evaluate    type('Point', (), {'x': 1, 'y': 1})()\n"
        "    RETURN    ${point}\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
    assert result["issues"] == []


def test_unused_selector_is_a_nonblocking_warning(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Unused Selector\n"
        "    ${window}=    Evaluate    None\n"
        "    ${observation}=    Observe Window    ${window}\n"
        "    ${unused}=    Find Element    ${observation}    role=button\n"
        "    Log    selector was not consumed\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
    assert result["issues"] == []
    assert result["warnings"] == ["unused_ui_selector:task.robot:8"]
    assert scan_rpa_source_health(source).warnings == tuple(result["warnings"])


def test_validator_rejects_invalid_literal_key_chord_before_execution(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Chord Health\n"
        "    Press Global Key    CTRL+-\n"
        "    Press Global Key    CTRL+PLUS\n"
        "    Press Global Key    CTRL+MINUS\n"
        "    Press Global Key    Win+Shift+T\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["issues"] == ["invalid_key_chord:task.robot:6"]
    finding = next(
        item
        for item in result["diagnostics"]["source_health"]["findings"]
        if item["code"] == "invalid_key_chord"
    )
    assert finding["line"] == 6
    assert "PLUS or MINUS" in finding["message"]


def test_validator_does_not_guess_dynamic_key_chord(tmp_path: Path) -> None:
    source = _task(
        tmp_path,
        "    ${key}=    Set Variable    CTRL+S\n"
        "    Press Global Key    ${key}\n",
    )

    result = validate_robot(source)

    assert not any("key_chord" in issue for issue in result["issues"])


def test_validator_rejects_doubled_robot_if_variable_quotes(tmp_path: Path) -> None:
    source = _task(
        tmp_path,
        "    ${status}=    Set Variable    PASS\n"
        "    IF    ''${status}'' == ''PASS''\n"
        "        Log    unreachable\n"
        "    END\n",
    )

    result = validate_robot(source)

    assert result["issues"] == ["invalid_robot_expression_quoting:task.robot:4"]


def test_validator_rejects_element_ref_summary_attribute_access(tmp_path: Path) -> None:
    source = _task(
        tmp_path,
        "    ${observation}=    Evaluate    None\n"
        "    ${element}=    Find Element    ${observation}    role=button\n"
        "    Log    ${element.name}\n",
    )

    result = validate_robot(source)

    assert result["issues"] == ["invalid_element_ref_attribute:task.robot:5"]
    finding = next(
        item
        for item in result["diagnostics"]["source_health"]["findings"]
        if item["code"] == "invalid_element_ref_attribute"
    )
    assert "Get Element Details" in finding["message"]


def test_validator_allows_element_ref_identity_fields_and_element_details(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Health Check\n"
        "    ${observation}=    Evaluate    None\n"
        "    ${element}=    Find Element    ${observation}    role=button\n"
        "    Log    ${element.snapshot_id}:${element.element_index}\n"
        "    ${details}=    Get Element Details    ${observation}    ${element}\n"
        "    Log    ${details.name}\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
    assert result["issues"] == []


def test_python_helper_missing_common_module_import_is_a_warning(tmp_path: Path) -> None:
    _task(tmp_path)
    (tmp_path / "helper.py").write_text(
        "def wait_briefly():\n    time.sleep(0.1)\n",
        encoding="utf-8",
    )

    result = validate_robot(tmp_path)

    assert result["ok"] is True
    assert result["warnings"] == ["possible_undefined_python_name:helper.py:2"]
    finding = next(
        item
        for item in result["diagnostics"]["source_health"]["findings"]
        if item["code"] == "possible_undefined_python_name"
    )
    assert finding["severity"] == "warning"
    assert finding["message"] == "'time' is used as a module but is not imported"


def test_nonblocking_warning_is_recorded_by_successful_run(tmp_path: Path) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Tasks ***\n"
        "Warning Run\n"
        "    ${unused}=    Find Element\n"
        "    Log    run continues\n\n"
        "*** Keywords ***\n"
        "Find Element\n"
        "    RETURN    synthetic-selector\n",
        encoding="utf-8",
    )
    output = tmp_path / "out"

    result = run_robot(source, output_dir=output, output_root=tmp_path)

    assert result["ok"] is True
    assert result["warnings"] == ["unused_ui_selector:task.robot:3"]
    summary = json.loads(
        (Path(result["output_dir"]) / "adh-rpa-run.json").read_text(encoding="utf-8")
    )
    assert summary["validation_warnings"] == result["warnings"]
