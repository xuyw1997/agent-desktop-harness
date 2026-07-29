from __future__ import annotations

import re
import shutil
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Sequence

from robot.api.deco import keyword, library
from robot.utils.robottime import timestr_to_secs

from adh.sdk import Computer
from adh.sdk.errors import ADHError, ErrorInfo
from adh.sdk.models import (
    AppRef,
    ArtifactRef,
    ElementRef,
    ElementSummary,
    LaunchResult,
    Observation,
    WindowRef,
)


_TREE_LINE = re.compile(r"^(?P<indent>\s*)\[(?P<index>\d+)\]\s+(?P<role>\S+)(?:\s+(?P<text>.*?))?\s*$")


@dataclass(frozen=True)
class _TreeNode:
    index: int
    role: str
    text: str


def _seconds(value: str | int | float | None, default: float) -> float:
    if value is None:
        return default
    if isinstance(value, bool):
        raise ValueError("duration cannot be a boolean")
    if isinstance(value, (int, float)):
        result = float(value)
    else:
        result = float(timestr_to_secs(str(value)))
    if result < 0:
        raise ValueError("duration cannot be negative")
    return result


def _truth(value: Any) -> bool:
    if isinstance(value, bool):
        return value
    normalized = str(value).strip().casefold()
    if normalized in {"true", "yes", "1", "on"}:
        return True
    if normalized in {"false", "no", "0", "off", "none", ""}:
        return False
    raise ValueError(f"expected boolean value, got {value!r}")


def _matches(actual: str | None, expected: str | None, contains: str | None) -> bool:
    value = actual or ""
    if expected is not None and value.casefold() != expected.casefold():
        return False
    if contains is not None and contains.casefold() not in value.casefold():
        return False
    return True


def _tree_ancestors(tree: str | None) -> dict[int, tuple[_TreeNode, ...]]:
    if not tree:
        return {}
    ancestors: dict[int, tuple[_TreeNode, ...]] = {}
    stack: list[tuple[int, _TreeNode]] = []
    for line in tree.splitlines():
        match = _TREE_LINE.match(line)
        if match is None:
            continue
        indent = len(match.group("indent"))
        while stack and stack[-1][0] >= indent:
            stack.pop()
        index = int(match.group("index"))
        ancestors[index] = tuple(item for _, item in stack)
        stack.append((indent, _TreeNode(index, match.group("role"), (match.group("text") or "").strip())))
    return ancestors


@library(scope="SUITE", auto_keywords=False)
class ADHLibrary:
    """Robot Framework adapter over the public ADH Computer SDK."""

    def __init__(
        self,
        session_name: str | None = None,
        artifact_policy: str = "on_failure",
        default_timeout: str | int | float = "30s",
    ) -> None:
        if artifact_policy not in {"always", "on_failure", "explicit"}:
            raise ValueError("artifact_policy must be always, on_failure, or explicit")
        self.session_name = session_name
        self.artifact_policy = artifact_policy
        self.default_timeout = _seconds(default_timeout, 30.0)
        self._computer: Computer | None = None

    def _require_computer(self) -> Computer:
        if self._computer is None:
            self.start_adh_session()
        assert self._computer is not None
        return self._computer

    @keyword("Start ADH Session")
    def start_adh_session(self, name: str | None = None) -> str:
        if self._computer is None:
            self._computer = Computer.connect()
        if name:
            self.session_name = name
        return str(self._computer.session_id)

    @keyword("Stop ADH Session")
    def stop_adh_session(self) -> None:
        if self._computer is not None:
            self._computer.close()
            self._computer = None

    @keyword("List Apps")
    def list_apps(self) -> list[AppRef]:
        return self._require_computer().list_apps()

    @keyword("List Windows")
    def list_windows(self, app: AppRef | str | None = None) -> list[WindowRef]:
        return self._require_computer().list_windows(app)

    @keyword("Get Window")
    def get_window(
        self,
        window: WindowRef | str | int | None = None,
        app: AppRef | str | None = None,
        title_contains: str | None = None,
        pid: int | None = None,
    ) -> WindowRef:
        return self._require_computer().get_window(
            window, app=app, title_contains=title_contains, pid=None if pid is None else int(pid)
        )

    @keyword("Open App")
    def open_app(
        self,
        app: AppRef | str,
        args: Sequence[str] | str | None = None,
        wait_for_window: str | int | float = "10s",
    ) -> LaunchResult:
        values = [args] if isinstance(args, str) else list(args or [])
        return self._require_computer().launch_app(
            app, args=values, wait_for_window=_seconds(wait_for_window, 10.0)
        )

    @keyword("Open Web Page")
    def open_web_page(
        self,
        url: str,
        browser: str = "Microsoft Edge",
        wait_for_window: str | int | float = "15s",
    ) -> WindowRef:
        if not re.match(r"^https?://", url, flags=re.IGNORECASE):
            raise ValueError("web URL must use http:// or https://")
        computer = self._require_computer()
        matches = [item for item in computer.list_apps() if item.name.casefold() == browser.casefold()]
        if len(matches) != 1:
            raise ADHError(ErrorInfo(
                code="app_not_found" if not matches else "app_ambiguous",
                message=f"Expected one browser named {browser!r}, found {len(matches)}.",
                recovery="select_canonical_app",
                retryable=False,
                details={"browser": browser, "candidate_count": len(matches)},
            ))
        # Edge commonly reuses an existing process and opens URLs as tabs. A new
        # top-level window gives the workflow an unambiguous WindowRef even when
        # the user already has other browser windows open.
        launch_args = ["--new-window", url] if browser.casefold() == "microsoft edge" else [url]
        launched = computer.launch_app(
            matches[0], args=launch_args, wait_for_window=_seconds(wait_for_window, 15.0)
        )
        if launched.windows:
            return launched.windows[0]
        return computer.get_window(app=matches[0])

    @keyword("Focus Window")
    def focus_window(self, window: WindowRef) -> None:
        self._require_computer().focus_window(window)

    @keyword("Observe Window")
    def observe_window(
        self,
        window: WindowRef,
        include_screenshot: bool | str = True,
        include_tree: bool | str = True,
        include_actions: bool | str = False,
    ) -> Observation:
        return self._require_computer().observe(
            window,
            include_screenshot=_truth(include_screenshot),
            include_tree=_truth(include_tree),
            include_actions=_truth(include_actions),
        )

    @keyword("Get Element")
    def get_element(self, observation: Observation, index: int | str) -> ElementRef:
        return observation.element(int(index))

    def _select(
        self,
        observation: Observation,
        *,
        role: str | None,
        name: str | None,
        name_contains: str | None,
        value: str | None,
        value_contains: str | None,
        ancestor_role: str | None,
        ancestor_name: str | None,
        ancestor_name_contains: str | None,
        enabled: bool,
        visible: bool,
    ) -> ElementRef:
        ancestry = _tree_ancestors(observation.tree)
        candidates: list[ElementSummary] = []
        for item in observation.elements:
            if role is not None and item.role.casefold() != role.casefold():
                continue
            if not _matches(item.name, name, name_contains):
                continue
            rendered_value = None if item.value is None else str(item.value)
            if not _matches(rendered_value, value, value_contains):
                continue
            if enabled and "enabled" not in item.states:
                continue
            if visible and "visible" not in item.states:
                continue
            if ancestor_role is not None or ancestor_name is not None or ancestor_name_contains is not None:
                matching_ancestor = any(
                    (ancestor_role is None or node.role.casefold() == ancestor_role.casefold())
                    and _matches(node.text, ancestor_name, ancestor_name_contains)
                    for node in ancestry.get(item.element_index, ())
                )
                if not matching_ancestor:
                    continue
            candidates.append(item)
        if len(candidates) != 1:
            code = "selector_not_found" if not candidates else "ambiguous_selector"
            details = [
                {"index": item.element_index, "role": item.role, "name": item.name, "value": item.value}
                for item in candidates[:8]
            ]
            raise ADHError(ErrorInfo(
                code=code,
                message=f"Stable selector matched {len(candidates)} elements.",
                recovery="modify_selector",
                retryable=True,
                details={"candidate_count": len(candidates), "candidates": details},
            ))
        return observation.element(candidates[0].element_index)

    @keyword("Find Element")
    def find_element(
        self,
        observation: Observation,
        role: str | None = None,
        name: str | None = None,
        name_contains: str | None = None,
        value: str | None = None,
        value_contains: str | None = None,
        ancestor_role: str | None = None,
        ancestor_name: str | None = None,
        ancestor_name_contains: str | None = None,
        enabled: bool | str = True,
        visible: bool | str = True,
    ) -> ElementRef:
        return self._select(
            observation,
            role=role,
            name=name,
            name_contains=name_contains,
            value=value,
            value_contains=value_contains,
            ancestor_role=ancestor_role,
            ancestor_name=ancestor_name,
            ancestor_name_contains=ancestor_name_contains,
            enabled=_truth(enabled),
            visible=_truth(visible),
        )

    def _poll(
        self,
        window: WindowRef,
        predicate: Callable[[Observation], Any],
        timeout: str | int | float | None,
        interval: str | int | float,
        failure: str,
    ) -> Any:
        timeout_seconds = _seconds(timeout, self.default_timeout)
        interval_seconds = _seconds(interval, 0.4)
        if interval_seconds <= 0:
            raise ValueError("poll interval must be greater than zero")
        deadline = time.monotonic() + timeout_seconds
        last_error: Exception | None = None
        while True:
            observation = self._require_computer().observe(
                window, include_screenshot=False, include_tree=True, include_actions=False
            )
            try:
                result = predicate(observation)
                if result is not None and result is not False:
                    return result
            except ADHError as exc:
                last_error = exc
            if time.monotonic() >= deadline:
                suffix = "" if last_error is None else f" Last selector error: {last_error}"
                raise AssertionError(f"[timeout] {failure}.{suffix}") from last_error
            time.sleep(interval_seconds)

    @keyword("Wait For Element")
    def wait_for_element(
        self,
        window: WindowRef,
        role: str | None = None,
        name: str | None = None,
        name_contains: str | None = None,
        value: str | None = None,
        value_contains: str | None = None,
        ancestor_role: str | None = None,
        ancestor_name: str | None = None,
        ancestor_name_contains: str | None = None,
        timeout: str | int | float | None = None,
        interval: str | int | float = "400ms",
    ) -> ElementRef:
        def select(observation: Observation) -> ElementRef:
            return self.find_element(
                observation,
                role=role,
                name=name,
                name_contains=name_contains,
                value=value,
                value_contains=value_contains,
                ancestor_role=ancestor_role,
                ancestor_name=ancestor_name,
                ancestor_name_contains=ancestor_name_contains,
            )

        return self._poll(window, select, timeout, interval, "Element did not become ready")

    @keyword("Click Element")
    def click_element(
        self,
        window: WindowRef,
        element: ElementRef,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> None:
        self._require_computer().click(window, element=element, delivery=delivery, verify=verify)

    @keyword("Type Text")
    def type_text(
        self,
        window: WindowRef,
        text: str,
        element: ElementRef | None = None,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> None:
        self._require_computer().type_text(
            window, text, element=element, delivery=delivery, verify=verify
        )

    @keyword("Set Field Value")
    def set_field_value(
        self,
        window: WindowRef,
        value: str,
        element: ElementRef,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> None:
        self._require_computer().set_value(
            window, value, element=element, delivery=delivery, verify=verify
        )

    @keyword("Press Key")
    def press_key(self, window: WindowRef, key: str, delivery: str = "auto") -> None:
        self._require_computer().press_key(window, key=key, delivery=delivery)

    @keyword("Hotkey")
    def hotkey(self, window: WindowRef, *keys: str, delivery: str = "auto") -> None:
        self._require_computer().press_key(window, keys=list(keys), delivery=delivery)

    @keyword("Window Title Should Contain")
    def window_title_should_contain(
        self,
        window: WindowRef,
        text: str,
        timeout: str | int | float | None = None,
        interval: str | int | float = "400ms",
    ) -> WindowRef:
        timeout_seconds = _seconds(timeout, self.default_timeout)
        interval_seconds = _seconds(interval, 0.4)
        deadline = time.monotonic() + timeout_seconds
        while True:
            current = self._require_computer().get_window(window)
            if text.casefold() in (current.title or "").casefold():
                return current
            if time.monotonic() >= deadline:
                raise AssertionError(
                    f"[timeout] Window title did not contain {text!r}; actual={current.title!r}"
                )
            time.sleep(interval_seconds)

    @keyword("Text Should Be Visible")
    def text_should_be_visible(
        self,
        observation_or_window: Observation | WindowRef,
        text: str,
        timeout: str | int | float | None = None,
        interval: str | int | float = "400ms",
    ) -> Observation:
        if isinstance(observation_or_window, Observation):
            if text.casefold() not in (observation_or_window.tree or "").casefold():
                raise AssertionError(f"[verification_failed] Text {text!r} was not visible")
            return observation_or_window

        def visible(observation: Observation) -> Observation | None:
            return observation if text.casefold() in (observation.tree or "").casefold() else None

        return self._poll(
            observation_or_window, visible, timeout, interval, f"Text {text!r} was not visible"
        )

    @keyword("Capture Screenshot")
    def capture_screenshot(self, window: WindowRef) -> ArtifactRef:
        observation = self._require_computer().observe(
            window, include_screenshot=True, include_tree=False, include_actions=False
        )
        for artifact in observation.artifacts:
            if artifact.kind == "image":
                return artifact
        raise AssertionError("[capture_unavailable] Observation did not return an image artifact")

    @keyword("Save Artifact")
    def save_artifact(self, artifact: ArtifactRef, destination: str | Path) -> str:
        if artifact.path is None:
            raise ValueError("artifact has no local path")
        source = Path(artifact.path).resolve()
        target = Path(destination).resolve()
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        return str(target)
