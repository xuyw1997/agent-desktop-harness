from __future__ import annotations

from adh.robot import ADHLibrary
from adh.sdk.models import (
    AppRef,
    ElementSummary,
    LaunchResult,
    Observation,
    WindowRef,
)


WINDOW = WindowRef(app="msedge.exe", id="hwnd:1", title="百度一下", pid=42)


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
        self.closed = False

    def observe(self, window: WindowRef, **flags: bool) -> Observation:
        assert window == WINDOW
        self.observe_calls.append(flags)
        if len(self.observations) > 1:
            return self.observations.pop(0)
        return self.observations[0]

    def close(self) -> None:
        self.closed = True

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
