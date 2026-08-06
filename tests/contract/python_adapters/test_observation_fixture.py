from __future__ import annotations

import json
from dataclasses import replace
from pathlib import Path

import pytest

from adh.robot import ADHLibrary
from adh.rpa import validate_robot
from adh.sdk import export_observation_fixture, load_observation_fixture
from adh.sdk.models import (
    ArtifactRef,
    ElementSummary,
    Observation,
    Rect,
    ScreenInfo,
    WindowRef,
)


def _state(root: Path) -> tuple[Observation, tuple[Path, Path]]:
    image = root / "source.bmp"
    image.write_bytes(b"BM-fixture-image")
    compact = ElementSummary(
        element_index=0,
        role="window",
        name="Fixture Window",
        value=None,
        bounds=Rect(0, 0, 800, 600),
        states=("enabled", "visible"),
        actions=(),
        parent_index=None,
        depth=0,
    )
    child = ElementSummary(
        element_index=1,
        role="link",
        name="Download",
        value="invoice-11",
        bounds=Rect(100, 120, 80, 30),
        states=("enabled", "visible"),
        actions=(),
        parent_index=0,
        depth=1,
    )
    tree = root / "source-tree.json"
    tree.write_text(
        json.dumps(
            {
                "window": {
                    "app": "fixture.exe",
                    "id": "hwnd:fixture",
                    "title": "Fixture Window",
                    "pid": 42,
                },
                "elements": [
                    compact.model_dump(mode="json"),
                    child.model_dump(mode="json"),
                ],
                "raw_node_count": 2,
                "text_truncated": True,
                "structure_stable": True,
                "capture_attempts": 2,
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )
    state = Observation(
        session_id="session-fixture",
        snapshot_id="snapshot-fixture",
        platform="windows",
        window=WindowRef("fixture.exe", "hwnd:fixture", "Fixture Window", 42),
        screen=ScreenInfo("window_screenshot", 800, 600, 1.0, None),
        tree="[0] window Fixture Window\n... truncated ...",
        elements=(compact,),
        element_count=1,
        raw_node_count=2,
        text_truncated=True,
        artifacts=(
            ArtifactRef("image-fixture", "image", "image/bmp", str(image)),
            ArtifactRef("tree-fixture", "tree", "application/json", str(tree), truncated=True),
        ),
        structure_stable=True,
        capture_attempts=2,
    )
    return state, (image, tree)


def test_export_is_self_contained_and_loads_full_tree_without_live_refs(tmp_path: Path) -> None:
    state, sources = _state(tmp_path)

    manifest_path = Path(
        export_observation_fixture(state, "fixtures/smoke", output_root=tmp_path)
    )
    value = load_observation_fixture(manifest_path.parent)

    assert manifest_path == tmp_path / "fixtures" / "smoke" / "observation.fixture.json"
    assert value["schema_version"] == 1
    assert value["fixture_type"] == "adh.observation"
    assert value["actionable"] is False
    assert not isinstance(value, Observation)
    observation = value["observation"]
    assert isinstance(observation, dict)
    assert observation["session_id"] == state.session_id
    assert observation["snapshot_id"] == state.snapshot_id
    assert observation["capture_scope"] == "window"
    assert observation["capture_failures"] == []
    assert observation["element_count"] == 2
    assert [item["element_index"] for item in observation["elements"]] == [0, 1]
    artifacts = observation["artifacts"]
    assert isinstance(artifacts, list)
    assert all(not Path(item["path"]).is_absolute() for item in artifacts)
    assert all(item["sha256"] and item["size_bytes"] > 0 for item in artifacts)

    for source in sources:
        source.unlink()
    assert load_observation_fixture(manifest_path)["observation"] == observation


def test_export_is_atomic_and_rejects_unavailable_or_out_of_scope_data(tmp_path: Path) -> None:
    state, sources = _state(tmp_path)
    outside = tmp_path.parent / f"{tmp_path.name}-outside-fixture"
    with pytest.raises(ValueError, match="outside output_root"):
        export_observation_fixture(state, outside, output_root=tmp_path)
    assert not outside.exists()

    existing = tmp_path / "existing"
    existing.mkdir()
    with pytest.raises(FileExistsError, match="already exists"):
        export_observation_fixture(state, existing, output_root=tmp_path)

    sources[0].unlink()
    destination = tmp_path / "missing-artifact"
    with pytest.raises(FileNotFoundError, match="artifact is unavailable"):
        export_observation_fixture(state, destination, output_root=tmp_path)
    assert not destination.exists()
    assert not list(tmp_path.glob(".missing-artifact.tmp-*"))


def test_loader_rejects_artifact_tampering_and_path_escape(tmp_path: Path) -> None:
    state, _ = _state(tmp_path)
    fixture = Path(export_observation_fixture(state, "fixture", output_root=tmp_path)).parent
    manifest_path = fixture / "observation.fixture.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    relative = manifest["observation"]["artifacts"][0]["path"]
    artifact = fixture / relative
    artifact.write_bytes(b"tampered")
    with pytest.raises(ValueError, match="size mismatch"):
        load_observation_fixture(fixture)

    artifact.write_bytes(b"XX-fixture-image")
    with pytest.raises(ValueError, match="checksum mismatch"):
        load_observation_fixture(fixture)

    artifact.write_bytes(b"BM-fixture-image")
    manifest["observation"]["artifacts"][0]["path"] = "../outside.bmp"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    with pytest.raises(ValueError, match="path is not relative"):
        load_observation_fixture(fixture)


def test_robot_keyword_uses_fixed_runner_output_scope_without_observing_again(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    state, _ = _state(tmp_path)
    output = tmp_path / "run-output"
    output.mkdir()
    monkeypatch.setenv("ADH_RPA_OUTPUT_DIR", str(output))
    library = ADHLibrary()

    manifest = library.export_observation_fixture(state, "fixtures/smoke")

    assert Path(manifest) == output / "fixtures" / "smoke" / "observation.fixture.json"
    loaded = load_observation_fixture(manifest)
    assert loaded["actionable"] is False

    monkeypatch.delenv("ADH_RPA_OUTPUT_DIR")
    with pytest.raises(ValueError, match="fixed RPA runner output scope"):
        library.export_observation_fixture(replace(state, artifacts=()), "other")


def test_fixed_robot_runner_recognizes_export_observation_fixture_keyword(
    tmp_path: Path,
) -> None:
    source = tmp_path / "task.robot"
    source.write_text(
        "*** Settings ***\n"
        "Library    adh.robot.ADHLibrary\n\n"
        "*** Tasks ***\n"
        "Fixture Export Contract\n"
        "    Export Observation Fixture    ${None}    fixtures/smoke\n",
        encoding="utf-8",
    )

    result = validate_robot(source)

    assert result["ok"] is True
