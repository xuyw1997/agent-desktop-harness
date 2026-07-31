from __future__ import annotations

import json

from adh.robot import ADHLibrary
from adh.sdk.models import (
    ActionResult,
    AppRef,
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
    display=DISPLAY,
    screen=ScreenInfo("display_screenshot", 1920, 1080, 1.0, None, Point(0, 0)),
    artifacts=(),
)


def observation(*, ready: bool = True) -> Observation:
    page_elements = (
        ElementSummary(
            element_index=8,
            role="textbox",
            name=None,
            value="",
            bounds=None,
            states=("enabled", "visible"),
            actions=(),
        ),
        ElementSummary(
            element_index=9,
            role="button",
            name="百度一下",
            value=None,
            bounds=None,
            states=("enabled", "visible"),
            actions=(),
        ),
    ) if ready else ()
    return Observation(
        session_id="session-1",
        snapshot_id="snapshot-1" if ready else "snapshot-0",
        platform="windows",
        window=WINDOW,
        screen=None,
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
            ),
        ) + page_elements,
        element_count=1 + len(page_elements),
        raw_node_count=1 + len(page_elements),
        text_truncated=False,
        artifacts=(),
        structure_stable=True,
        capture_attempts=1,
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


def test_open_web_page_resolves_edge_by_canonical_app_inventory() -> None:
    library = library_with(FakeComputer())

    assert library.open_web_page("https://www.baidu.com/") == WINDOW


def test_stop_session_is_idempotent() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    library.stop_adh_session()
    library.stop_adh_session()

    assert computer.closed is True


def test_stop_session_closes_only_window_created_by_rpa() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    library.open_web_page("https://www.baidu.com/")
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
    library.perform_secondary_action(WINDOW, element, "invoke")
    library.scroll(WINDOW, dy=120)
    library.drag(WINDOW, 1, 2, 3, 4)
    library.element_should_exist(WINDOW, "button", "百度一下")

    assert [name for name, _ in computer.action_calls] == [
        "click",
        "double_click",
        "double_click",
        "perform_secondary",
        "scroll",
        "drag",
        "verify",
    ]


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
        )
    ]


def test_library_exposes_global_desktop_keywords() -> None:
    computer = FakeComputer()
    library = library_with(computer)

    assert library.list_displays() == [DISPLAY]
    assert library.get_display(window=WINDOW) == DISPLAY
    assert library.observe_desktop(DISPLAY) == DESKTOP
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
    action_start = next(item for item in events if item["event"] == "robot.action.start")
    action_end = next(item for item in events if item["event"] == "robot.action.end")
    assert action_start["parent_event_id"] == keyword_id
    assert action_end["parent_event_id"] == action_start["event_id"]
    evidence = json.loads((tmp_path / "adh-rpa-evidence.json").read_text(encoding="utf-8"))
    assert evidence["completed_action_count"] == 1
    assert evidence["partial_effects"] is True
