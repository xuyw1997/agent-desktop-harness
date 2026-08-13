from __future__ import annotations

import json
from dataclasses import replace
from types import SimpleNamespace

import pytest

from adh.robot import ADHLibrary
from adh.robot.listener import RpaListener
from adh.execution_diagnostics import daemon_event_log_path
from adh.sdk.errors import ADHError
from adh.sdk.models import (
    ActionResult,
    AppRef,
    ArtifactRef,
    DesktopObservation,
    DesktopRegion,
    DisplayRef,
    ElementRef,
    ElementSummary,
    LaunchResult,
    Observation,
    Point,
    Rect,
    ScreenInfo,
    VerificationResult,
    WindowRef,
)
from adh.robot.runtime import RpaRunRecorder
import adh.robot.runtime as robot_runtime


WINDOW = WindowRef(app="msedge.exe", id="hwnd:1", title="百度一下", pid=42)
DISPLAY = DisplayRef(
    id="display:primary",
    name=r"\\.\DISPLAY1",
    primary=True,
    bounds=Rect(0, 0, 1920, 1080),
    work_area=Rect(0, 0, 1920, 1040),
    scale=1.0,
    topology_generation="topology:test",
)
DESKTOP = DesktopObservation(
    session_id="session-1",
    snapshot_id="desktop-1",
    platform="windows",
    capture_scope="display",
    display=DISPLAY,
    screen=ScreenInfo("display_screenshot", 1920, 1080, 1.0, None, Point(0, 0)),
    artifacts=(),
    foreground_window=WINDOW,
)


def observation(*, ready: bool = True) -> Observation:
    page_elements = (
        ElementSummary(
            element_index=5,
            role="document",
            name="百度一下，你就知道",
            value=None,
            bounds=Rect(0, 80, 1200, 620),
            states=("enabled", "visible"),
            actions=(),
            parent_index=None,
            depth=0,
        ),
        ElementSummary(
            element_index=8,
            role="textbox",
            name=None,
            value="",
            bounds=Rect(100, 120, 400, 40),
            states=("enabled", "visible"),
            actions=(),
            parent_index=5,
            depth=1,
        ),
        ElementSummary(
            element_index=9,
            role="button",
            name="百度一下",
            value=None,
            bounds=Rect(510, 120, 80, 40),
            states=("enabled", "visible"),
            actions=(),
            parent_index=5,
            depth=1,
        ),
    ) if ready else ()
    return Observation(
        session_id="session-1",
        snapshot_id="snapshot-1" if ready else "snapshot-0",
        platform="windows",
        window=WINDOW,
        screen=ScreenInfo("window_screenshot", 1280, 720, 1.0, Point(10, 20)),
        tree=(
            "[0] window 百度一下\n"
            "  [1] textbox 地址和搜索栏 https://www.baidu.com/\n"
            "  [5] document 百度一下，你就知道\n"
            "    [8] textbox\n"
            "    [9] button 百度一下\n"
            if ready
            else "[0] window 百度一下\n  [1] textbox 地址和搜索栏 https://www.baidu.com/\n"
        ),
        elements=(
            ElementSummary(
                element_index=1,
                role="textbox",
                name="地址和搜索栏",
                value="https://www.baidu.com/",
                bounds=None,
                states=("enabled", "visible"),
                actions=(),
                parent_index=None,
                depth=0,
            ),
        ) + page_elements,
        element_count=1 + len(page_elements),
        raw_node_count=1 + len(page_elements),
        text_truncated=False,
        artifacts=(),
        structure_stable=True,
        capture_attempts=1,
    )


def dynamic_table_observation(snapshot_id: str, offset: int) -> Observation:
    root_index = offset
    elements = [
        ElementSummary(
            element_index=root_index,
            role="grid",
            name="Invoices",
            value=None,
            bounds=Rect(20, 80, 1000, 500),
            states=("enabled", "visible"),
            actions=(),
            parent_index=None,
            depth=0,
        )
    ]
    invoices = ("INV-001", "INV-002", "INV-003", "INV-004")
    for row_number, invoice_id in enumerate(invoices, start=1):
        row_index = offset + row_number * 10
        y = 80 + row_number * 80
        elements.extend((
            ElementSummary(
                element_index=row_index,
                role="gridcell",
                name=f"Invoice row {row_number}",
                value=None,
                bounds=Rect(20, y, 1000, 60),
                states=("enabled", "visible"),
                actions=(),
                parent_index=root_index,
                depth=1,
            ),
            ElementSummary(
                element_index=row_index + 1,
                role="gridcell",
                name="Invoice ID",
                value=invoice_id,
                bounds=Rect(40, y, 220, 60),
                states=("enabled", "visible"),
                actions=(),
                parent_index=row_index,
                depth=2,
            ),
            ElementSummary(
                element_index=row_index + 2,
                role="gridcell",
                name="Due date",
                value=f"2026-08-{row_number + 10:02d}",
                bounds=Rect(280, y, 220, 60),
                states=("enabled", "visible"),
                actions=(),
                parent_index=row_index,
                depth=2,
            ),
            ElementSummary(
                element_index=row_index + 3,
                role="gridcell",
                name="Download",
                value=None,
                bounds=Rect(800, y, 120, 60),
                states=("enabled", "visible"),
                actions=(),
                parent_index=row_index,
                depth=2,
            ),
            ElementSummary(
                element_index=row_index + 4,
                role="link",
                name="Download",
                value=None,
                bounds=Rect(840, y + 10, 32, 32),
                states=("enabled", "visible", "keyboard_focusable"),
                actions=(),
                parent_index=row_index + 3,
                depth=3,
            ),
        ))
    return Observation(
        session_id="session-1",
        snapshot_id=snapshot_id,
        platform="windows",
        window=WINDOW,
        screen=ScreenInfo("window_screenshot", 1280, 720, 1.0, Point(10, 20)),
        tree="[0] grid Invoices\n",
        elements=tuple(elements),
        element_count=len(elements),
        raw_node_count=len(elements),
        text_truncated=False,
        artifacts=(),
        structure_stable=True,
        capture_attempts=2,
    )


class FakeComputer:
    def __init__(self, observations: list[Observation] | None = None) -> None:
        self.session_id = "session-1"
        self.observations = observations or [observation()]
        self.observe_calls: list[dict[str, bool]] = []
        self.action_calls: list[tuple[str, object]] = []
        self.windows = [WINDOW]
        self.closed = False

    def observe(self, window: WindowRef, **flags: bool) -> Observation:
        assert window == WINDOW
        self.observe_calls.append(flags)
        if len(self.observations) > 1:
            return self.observations.pop(0)
        return self.observations[0]

    def close(self) -> None:
        self.closed = True

    def list_windows(self, app: object = None) -> list[WindowRef]:
        return list(self.windows)

    def get_window(self, window=None, **values: object) -> WindowRef:
        self.action_calls.append(("get_window", {"window": window, **values}))
        return WINDOW

    def list_displays(self) -> list[DisplayRef]:
        return [DISPLAY]

    def get_display(self, display=None, *, primary=False, window=None) -> DisplayRef:
        del display, primary, window
        return DISPLAY

    def observe_desktop(self, display: DisplayRef) -> DesktopObservation:
        assert display == DISPLAY
        return DESKTOP

    def project_to_desktop(self, window_observation: Observation, rect: Rect) -> DesktopRegion:
        del window_observation
        return DesktopRegion(DISPLAY, rect)

    def press_key(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("press_key", values))
        if values.get("key") == "Alt+F4":
            self.windows = [item for item in self.windows if item.id != window.id]
        return ActionResult(ok=True)

    def press_global_key(self, key: str, **values: object) -> ActionResult:
        self.action_calls.append(("press_global_key", {"key": key, **values}))
        return ActionResult(ok=True)

    def click(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("click", values))
        return ActionResult(ok=True)

    def double_click(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("double_click", values))
        return ActionResult(ok=True)

    def hover(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("hover", values))
        return ActionResult(ok=True)

    def perform_secondary(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("perform_secondary", values))
        return ActionResult(ok=True)

    def scroll(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("scroll", values))
        return ActionResult(ok=True)

    def drag(self, window: WindowRef, **values: object) -> ActionResult:
        self.action_calls.append(("drag", values))
        return ActionResult(ok=True)

    def drag_desktop(self, observation: DesktopObservation, **values: object) -> ActionResult:
        assert observation == DESKTOP
        self.action_calls.append(("drag_desktop", values))
        return ActionResult(ok=True)

    def verify(self, window: WindowRef, condition: object) -> VerificationResult:
        self.action_calls.append(("verify", condition))
        return VerificationResult(True, True, 1, "snapshot-1", 1, None)

    def list_apps(self) -> list[AppRef]:
        return [
            AppRef(
                id=r"exe:C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                name="Microsoft Edge",
                platform="windows",
                is_running=False,
                pid=None,
                windows=(),
            )
        ]

    def launch_app(self, app: AppRef, *, args: list[str], wait_for_window: float) -> LaunchResult:
        assert app.name == "Microsoft Edge"
        assert args == ["--new-window", "https://www.baidu.com/"]
        assert wait_for_window == 15.0
        return LaunchResult(app=app, started=True, windows=(WINDOW,))


def library_with(computer: FakeComputer) -> ADHLibrary:
    library = ADHLibrary(default_timeout="20ms")
    library._computer = computer  # type: ignore[assignment]
    return library


def test_find_element_scopes_page_textbox_by_semantic_document_ancestor() -> None:
    library = library_with(FakeComputer())

    element = library.find_element(
        observation(),
        role="textbox",
        ancestor_role="document",
        ancestor_name_contains="百度",
    )

    assert element.snapshot_id == "snapshot-1"
    assert element.element_index == 8


def test_find_descendant_uses_structured_parent_hierarchy() -> None:
    library = library_with(FakeComputer())
    state = observation()
    document = state.element(5)

    element = library.find_descendant(
        state, document, role="button", name="百度一下"
    )

    assert element == state.element(9)
    assert state.parent(element) == state.element_summary(5)
    assert state.ancestors(element) == (state.element_summary(5),)


def test_robot_selector_ambiguity_exposes_details_and_supports_refinement() -> None:
    library = library_with(FakeComputer())
    state = observation()
    original = state.element_summary(9)
    elements = tuple(
        replace(item, automation_id="confirm", class_name="Button")
        if item.element_index == 9
        else item
        for item in state.elements
    ) + (
        replace(
            original,
            element_index=10,
            automation_id="secondary",
            class_name="SplitButton",
        ),
    )
    state = replace(state, elements=elements, element_count=len(elements))

    with pytest.raises(ADHError) as ambiguous:
        library.find_element(state, role="button", name="百度一下")

    candidates = ambiguous.value.info.details["candidates"]
    assert candidates[0]["automation_id"] == "confirm"
    assert candidates[1]["class_name"] == "SplitButton"
    selected = library.find_element(
        state,
        role="button",
        name="百度一下",
        automation_id="confirm",
        class_name="Button",
    )
    assert selected == state.element(9)
    assert library.get_element_details(state, selected)["automation_id"] == "confirm"


def test_dynamic_table_reobserves_hierarchy_before_selecting_one_of_four_links() -> None:
    library = library_with(FakeComputer())
    first = dynamic_table_observation("table-snapshot-1", 0)
    second = dynamic_table_observation("table-snapshot-2", 100)

    assert len(first.descendants(first.element(0), role="link", name="Download")) == 4
    first_id_cell = next(item for item in first.elements if item.value == "INV-003")
    first_row = first.parent(first_id_cell.element_index)
    assert first_row is not None
    first_link = library.find_descendant(
        first,
        first.element(first_row.element_index),
        role="link",
        name="Download",
    )
    assert first_link.element_index == 34

    with pytest.raises(ADHError) as stale:
        second.descendants(first.element(first_row.element_index), role="link")
    assert stale.value.info.code == "stale_element"

    second_id_cell = next(item for item in second.elements if item.value == "INV-003")
    second_row = second.parent(second_id_cell.element_index)
    assert second_row is not None
    second_link = library.find_descendant(
        second,
        second.element(second_row.element_index),
        role="link",
        name="Download",
    )
    assert second_link.element_index == 134


def test_robot_get_element_bounds_and_center_are_observation_bound() -> None:
    library = library_with(FakeComputer())
    state = observation()
    element = state.element(9)

    assert library.get_element_bounds(state, element) == Rect(510, 120, 80, 40)
    assert library.get_element_center(state, element) == Point(550, 140)


def test_wait_for_element_polls_without_screenshots_and_with_interval() -> None:
    computer = FakeComputer([observation(ready=False), observation(ready=True)])
    library = library_with(computer)

    element = library.wait_for_element(
        WINDOW,
        role="button",
        name="百度一下",
        ancestor_role="document",
        timeout="20ms",
        interval="1ms",
    )

    assert element.element_index == 9
    assert len(computer.observe_calls) == 2
    assert all(call["include_screenshot"] is False for call in computer.observe_calls)


def test_open_app_accepts_agent_selected_canonical_app_and_arguments() -> None:
    computer = FakeComputer()
    library = library_with(computer)
    app = computer.list_apps()[0]

    launched = library.open_app(
        app,
        args=["--new-window", "https://www.baidu.com/"],
        wait_for_window="15s",
    )

    assert launched.windows == (WINDOW,)
    assert not hasattr(library, "open_web_page")


def test_stop_session_is_idempotent() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    library.stop_adh_session()
    library.stop_adh_session()

    assert computer.closed is True


def test_stop_session_closes_only_window_created_by_rpa() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    library.open_app(
        computer.list_apps()[0],
        args=["--new-window", "https://www.baidu.com/"],
        wait_for_window="15s",
    )
    library.stop_adh_session()

    assert computer.windows == []
    assert computer.closed is True
    assert (
        "press_key",
        {"key": "Alt+F4", "delivery": "foreground", "verify": "none"},
    ) in computer.action_calls


def test_library_exposes_remaining_computer_action_and_verify_keywords() -> None:
    computer = FakeComputer()
    library = library_with(computer)
    element = ElementRef("snapshot-1", 8)

    library.click_point(WINDOW, 10, 20)
    library.double_click_element(WINDOW, element)
    library.double_click_point(WINDOW, 20, 30)
    library.hover_element(WINDOW, element)
    library.hover_point(WINDOW, 40, 50)
    library.perform_secondary_action(WINDOW, element, "invoke")
    library.scroll(WINDOW, dy=120)
    library.drag(WINDOW, 1, 2, 3, 4)
    library.element_should_exist(WINDOW, "button", "百度一下")

    assert [name for name, _ in computer.action_calls] == [
        "click",
        "double_click",
        "double_click",
        "hover",
        "hover",
        "perform_secondary",
        "scroll",
        "drag",
        "verify",
    ]


def test_robot_hotkey_builds_one_chord_and_uses_named_plus() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    library.hotkey(WINDOW, "CTRL", "PLUS")

    assert computer.action_calls == [
        ("press_key", {"key": "CTRL+PLUS", "delivery": "auto"})
    ]

    with pytest.raises(ValueError, match="at least one"):
        library.hotkey(WINDOW)


def test_robot_observed_point_passes_snapshot_guard_to_computer() -> None:
    computer = FakeComputer()
    library = library_with(computer)
    state = Observation(
        session_id="session-1",
        snapshot_id="snapshot-guarded",
        platform="windows",
        window=WINDOW,
        screen=ScreenInfo("window_screenshot", 1280, 720, 1.0, Point(10, 20)),
        tree=None,
        elements=(),
        element_count=0,
        raw_node_count=0,
        text_truncated=False,
        artifacts=(),
    )

    library.click_observed_point(WINDOW, state, 300, 200, max_age="750ms")
    library.hover_observed_point(WINDOW, state, 310, 210, max_age="750ms")

    assert computer.action_calls == [
        (
            "click",
            {
                "at": (300.0, 200.0),
                "observation": state,
                "max_age_ms": 750,
                "delivery": "auto",
                "verify": "none",
            },
        ),
        (
            "hover",
            {
                "at": (310.0, 210.0),
                "observation": state,
                "max_age_ms": 750,
                "delivery": "auto",
                "verify": "none",
            },
        ),
    ]


def test_robot_get_window_forwards_bounded_wait_and_exclusions() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    found = library.get_window(
        app="chrome.exe",
        title_contains="打开",
        exclude_windows=[WINDOW],
        timeout="10s",
        interval="200ms",
    )

    assert found == WINDOW
    assert computer.action_calls == [(
        "get_window",
        {
            "window": None,
            "app": "chrome.exe",
            "title_contains": "打开",
            "pid": None,
            "exclude_ids": [WINDOW],
            "timeout": 10.0,
            "interval": 0.2,
        },
    )]


def test_library_exposes_global_desktop_keywords() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    assert library.list_displays() == [DISPLAY]
    assert library.get_display(window=WINDOW) == DISPLAY
    assert library.observe_desktop(DISPLAY) == DESKTOP
    assert library.observe_desktop(DISPLAY).capture_scope == "display"
    assert library.observe_desktop(DISPLAY).foreground_window == WINDOW
    assert library.observe_window(WINDOW).capture_scope == "window"
    assert library.project_to_desktop(observation(), Rect(10, 20, 30, 40)) == DesktopRegion(
        DISPLAY, Rect(10, 20, 30, 40)
    )
    library.press_global_key("Win+Shift+T", expected_foreground=WINDOW)
    library.drag_desktop(DESKTOP, 10, 20, 30, 40)

    assert computer.action_calls == [
        ("press_global_key", {"key": "Win+Shift+T", "expected_foreground": WINDOW}),
        ("drag_desktop", {"start": (10.0, 20.0), "end": (30.0, 40.0)}),
    ]


def test_action_events_are_children_of_robot_keyword_and_report_partial_effects(
    tmp_path,
) -> None:
    run = RpaRunRecorder(tmp_path / "events.jsonl", "run-1", tmp_path)
    old = robot_runtime._RECORDER
    robot_runtime._RECORDER = run
    try:
        computer = FakeComputer()
        library = library_with(computer)
        keyword_id = run.start_keyword("Click Element")
        library.click_element(WINDOW, ElementRef("snapshot-1", 8))
        run.end_keyword("Click Element", False)
        run.finalize("failed")
    finally:
        robot_runtime._RECORDER = old

    events = [json.loads(line) for line in (tmp_path / "events.jsonl").read_text(encoding="utf-8").splitlines()]
    action_start = next(item for item in events if item["kind"] == "action.start")
    action_end = next(item for item in events if item["kind"] == "action.end")
    assert action_start["parent_event_id"] == keyword_id
    assert action_end["parent_event_id"] == action_start["event_id"]
    summary = next(item for item in events if item["kind"] == "robot.run.summary")
    assert summary["payload"]["completed_action_count"] == 1
    assert summary["payload"]["partial_effects"] is True
    assert not (tmp_path / "adh-rpa-evidence.json").exists()


def test_rpa_action_event_projects_daemon_dispatch_evidence(
    tmp_path, monkeypatch
) -> None:
    monkeypatch.setenv("ADH_DATA_ROOT", str(tmp_path / "data"))
    daemon_log = daemon_event_log_path()

    class LoggingComputer(FakeComputer):
        def click(self, window: WindowRef, **values: object) -> ActionResult:
            daemon_log.parent.mkdir(parents=True, exist_ok=True)
            daemon_log.write_text(
                json.dumps({
                    "event_id": "daemon-action-end",
                    "kind": "action.end",
                    "session_id": self.session_id,
                    "payload": {
                        "method": "click",
                        "dispatch": {"action_path": "windows.uia.invoke"},
                        "outcome": {"ok": True, "verified": True},
                    },
                })
                + "\n",
                encoding="utf-8",
            )
            return super().click(window, **values)

    run = RpaRunRecorder(tmp_path / "events.jsonl", "run-1", tmp_path)
    old = robot_runtime._RECORDER
    robot_runtime._RECORDER = run
    try:
        library = library_with(LoggingComputer())
        run.start_keyword("Click Element")
        library.click_element(WINDOW, ElementRef("snapshot-1", 8))
        run.end_keyword("Click Element", False)
    finally:
        robot_runtime._RECORDER = old

    events = [
        json.loads(line)
        for line in (tmp_path / "events.jsonl").read_text(encoding="utf-8").splitlines()
    ]
    action_end = next(item for item in events if item["kind"] == "action.end")
    assert action_end["payload"]["daemon_event_id"] == "daemon-action-end"
    assert action_end["payload"]["dispatch"]["action_path"] == "windows.uia.invoke"


def test_listener_captures_last_observation_for_arbitrary_helper_failure(tmp_path) -> None:
    screenshot = tmp_path / "source.bmp"
    screenshot.write_bytes(b"BM-test")
    state = replace(
        observation(),
        artifacts=(
            ArtifactRef(
                id="image-1",
                kind="image",
                media_type="image/bmp",
                path=str(screenshot),
            ),
        ),
    )
    run = RpaRunRecorder(tmp_path / "events.jsonl", "run-1", tmp_path)
    old = robot_runtime._RECORDER
    robot_runtime._RECORDER = run
    try:
        library = library_with(FakeComputer([state]))
        assert library.observe_window(WINDOW) == state
        listener = RpaListener()
        task = SimpleNamespace(name="OCR Task", source="task.robot", lineno=10)
        keyword = SimpleNamespace(name="Python Helper", source="helper.py", lineno=42)
        running = SimpleNamespace(status=None, message=None)
        failed = SimpleNamespace(status="FAIL", message="row parsing failed")

        listener.start_test(task, running)
        listener.start_keyword(keyword, running)
        listener.end_keyword(keyword, failed)
        listener.end_test(task, failed)
        run.finalize("failed")
    finally:
        robot_runtime._RECORDER = old

    evidence_dirs = list((tmp_path / "failure-evidence").iterdir())
    assert len(evidence_dirs) == 1
    failure_dir = evidence_dirs[0]
    saved_observation = json.loads(
        (failure_dir / "observation.json").read_text(encoding="utf-8")
    )
    events = [
        json.loads(line)
        for line in (tmp_path / "events.jsonl").read_text(encoding="utf-8").splitlines()
    ]
    failure_event = next(item for item in events if item["kind"] == "robot.failure.evidence")
    metadata = failure_event["payload"]
    assert metadata["task"] == "OCR Task"
    assert metadata["keyword"] == "Python Helper"
    assert metadata["source"] == "helper.py"
    assert metadata["line"] == 42
    assert metadata["keyword_stack"] == ["Python Helper"]
    assert metadata["snapshot_id"] == state.snapshot_id
    assert saved_observation["snapshot_id"] == state.snapshot_id
    assert saved_observation["capture_scope"] == "window"
    assert (failure_dir / "tree.txt").is_file()
    assert (failure_dir / "screenshot.bmp").read_bytes() == b"BM-test"
    assert len(failure_event["artifacts"]) == 3
    assert not (failure_dir / "failure.json").exists()
    assert not (tmp_path / "adh-rpa-evidence.json").exists()
