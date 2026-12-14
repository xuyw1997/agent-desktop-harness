from __future__ import annotations

from collections.abc import Iterable, Mapping, Sequence
from typing import Any, TypeAlias

import sys
import time

from adh.ipc.windows_client import NamedPipeTransport, WindowsPipeClient
from adh.ipc.windows_locator import resolve_endpoint

from ._generated_capabilities import READY_METHODS, UNAVAILABLE_METHODS
from .errors import ADHActionError, ADHError, ErrorInfo
from .models import (
    ActionResult,
    AppRef,
    DesktopObservation,
    DesktopRegion,
    DisplayRef,
    ElementRef,
    JSONValue,
    LaunchResult,
    Observation,
    Point,
    Rect,
    VerificationResult,
    WindowId,
    WindowRef,
)
from .protocol import app_ref, desktop_observation, display_ref, error_info, observation, window_ref

PointLike: TypeAlias = Point | tuple[float, float]


def _object(value: JSONValue, context: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ADHError(ErrorInfo(
            code="protocol_error", message=f"{context} response was not an object.",
            recovery="restart_daemon", retryable=True, details={},
        ))
    return value


def _key_token(value: str, context: str) -> str:
    if not isinstance(value, str):
        raise TypeError(f"{context} must be a string")
    if not value.strip():
        raise ValueError(f"{context} must be a non-empty string")
    if value != "+" and "+" in value and any(not part.strip() for part in value.split("+")):
        raise ValueError(
            f"{context} contains an empty chord token; use PLUS for a plus key inside a chord"
        )
    return value


def _key_sequence(values: Sequence[str]) -> list[str]:
    if isinstance(values, (str, bytes)):
        raise TypeError("keys must be a sequence of string tokens, not a string")
    result = list(values)
    if not result:
        raise ValueError("keys must contain at least one token")
    return [_key_token(value, f"keys[{index}]") for index, value in enumerate(result)]


class Computer:
    """Transport-neutral synchronous Computer SDK client."""

    def __init__(self, client: WindowsPipeClient, session_id: str | None = None):
        self._client = client
        self.session_id = session_id

    @classmethod
    def connect(cls, *, session_id: str | None = None) -> "Computer":
        if sys.platform != "win32":
            raise ADHError(ErrorInfo(
                code="platform_not_supported",
                message="The Windows named-pipe client is only available on Windows.",
                recovery=None,
                retryable=False,
                details={},
            ))
        try:
            endpoint = resolve_endpoint()
            client = WindowsPipeClient(NamedPipeTransport(endpoint.pipe_name), endpoint.identity)
            if session_id is None:
                result = _object(client.request("session.create"), "session.create")
                session_id = str(result["session_id"])
            else:
                client.request("session.attach", {"session_id": session_id})
            return cls(client, session_id)
        except ADHError:
            raise
        except (OSError, KeyError, ValueError) as exc:
            raise ADHError(ErrorInfo(
                code="daemon_unavailable",
                message=str(exc),
                recovery="install_or_start_daemon",
                retryable=True,
                details={},
            )) from exc

    @classmethod
    def _from_client(cls, client: WindowsPipeClient) -> "Computer":
        """Construct a client for contract tests without a Stage 2 daemon."""
        return cls(client)

    def _unavailable(self, method: str, *, action: bool = False) -> None:
        reason = UNAVAILABLE_METHODS.get(method, "not_ready")
        info = ErrorInfo(
            code="unsupported_action" if action else "platform_not_supported",
            message=f"{method} is unavailable on Windows: {reason}.",
            recovery=None,
            retryable=False,
            details={"method": method, "reason": reason},
        )
        if action:
            raise ADHActionError(info)
        raise ADHError(info)

    def _call(self, method: str, params: dict[str, JSONValue] | None = None) -> JSONValue:
        values = dict(params or {})
        if self.session_id is not None:
            values["session_id"] = self.session_id
        return self._client.request(f"computer.{method}", values)

    def close(self) -> None:
        """Close the desktop session owned by this client."""
        if self.session_id is None:
            return
        session_id = self.session_id
        self._client.request("session.close", {"session_id": session_id})
        self.session_id = None

    def list_apps(self) -> list[AppRef]:
        result = self._call("list_apps")
        if not isinstance(result, list):
            raise ADHError(ErrorInfo("protocol_error", "list_apps result must be an array.", "restart_daemon", True, {}))
        return [app_ref(_object(item, "app")) for item in result]

    def list_displays(self) -> list[DisplayRef]:
        result = self._call("list_displays")
        if not isinstance(result, list):
            raise ADHError(ErrorInfo(
                "protocol_error", "list_displays result must be an array.",
                "restart_daemon", True, {},
            ))
        return [display_ref(_object(item, "display")) for item in result]

    def get_display(
        self,
        display: DisplayRef | str | None = None,
        *,
        primary: bool = False,
        window: WindowRef | None = None,
    ) -> DisplayRef:
        selectors = sum((display is not None, primary, window is not None))
        if selectors != 1:
            raise ValueError("exactly one of display, primary=True, or window is required")
        result = self._call("get_display", {
            "display_id": display.id if isinstance(display, DisplayRef) else display,
            "window_id": None if window is None else window.id,
            "primary": primary,
        })
        return display_ref(_object(result, "get_display"))

    def list_windows(self, app: AppRef | str | None = None) -> list[WindowRef]:
        result = self._call("list_windows", {"app": app.id if isinstance(app, AppRef) else app})
        if not isinstance(result, list):
            raise ADHError(ErrorInfo("protocol_error", "list_windows result must be an array.", "restart_daemon", True, {}))
        return [window_ref(_object(item, "window")) for item in result]

    def get_window(
        self,
        window: WindowRef | WindowId | None = None,
        *,
        app: AppRef | str | None = None,
        title_contains: str | None = None,
        pid: int | None = None,
        exclude_ids: WindowRef | WindowId | Iterable[WindowRef | WindowId] | None = None,
        timeout: float = 0.0,
        interval: float = 0.2,
    ) -> WindowRef:
        excluded: set[WindowId] = set()
        raw_excluded: Iterable[WindowRef | WindowId]
        if isinstance(exclude_ids, (WindowRef, str, int)):
            raw_excluded = (exclude_ids,)
        else:
            raw_excluded = exclude_ids or ()
        for item in raw_excluded:
            value = item.id if isinstance(item, WindowRef) else item
            if isinstance(value, bool) or not isinstance(value, (str, int)):
                raise TypeError("exclude_ids must contain WindowRef, string, or integer ids")
            excluded.add(value)
        if window is None and app is None and title_contains is None and pid is None and not excluded:
            raise ValueError("at least one window query condition is required")
        for name, value, allow_zero in (
            ("timeout", timeout, True),
            ("interval", interval, False),
        ):
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise TypeError(f"{name} must be a number")
            if value < 0 or (not allow_zero and value == 0):
                comparison = "non-negative" if allow_zero else "greater than zero"
                raise ValueError(f"{name} must be {comparison}")
        window_value: JSONValue
        if isinstance(window, WindowRef):
            window_value = window.id
        else:
            window_value = window
        if timeout == 0 and not excluded:
            result = self._call("get_window", {
                "window_id": window_value,
                "app": app.id if isinstance(app, AppRef) else app,
                "title_contains": title_contains,
                "pid": pid,
            })
            return window_ref(_object(result, "get_window"))

        started = time.monotonic()
        deadline = started + float(timeout)
        while True:
            candidates = self.list_windows(None if window_value is not None else app)
            if window_value is not None:
                candidates = [item for item in candidates if item.id == window_value]
            else:
                if title_contains is not None:
                    title = title_contains.casefold()
                    candidates = [item for item in candidates if title in item.title.casefold()]
                if pid is not None:
                    candidates = [item for item in candidates if item.pid == pid]
            candidates = [item for item in candidates if item.id not in excluded]
            query: dict[str, JSONValue] = {
                "window_id": window_value,
                "app": app.id if isinstance(app, AppRef) else app,
                "title_contains": title_contains,
                "pid": pid,
                "exclude_ids": sorted(excluded, key=lambda value: (type(value).__name__, str(value))),
                "timeout_ms": round(float(timeout) * 1000),
                "interval_ms": round(float(interval) * 1000),
            }
            if len(candidates) == 1:
                return candidates[0]
            if len(candidates) > 1:
                raise ADHError(ErrorInfo(
                    "window_ambiguous",
                    "Multiple windows matched the supplied query.",
                    "add_window_query_condition",
                    True,
                    {
                        "query": query,
                        "candidate_count": len(candidates),
                        "candidates": [item.model_dump() for item in candidates[:8]],
                        "candidates_truncated": len(candidates) > 8,
                    },
                ))
            now = time.monotonic()
            if now >= deadline:
                raise ADHError(ErrorInfo(
                    "window_not_found",
                    "No window matched the supplied query before the wait timeout.",
                    "list_windows",
                    True,
                    {
                        "query": query,
                        "waited_ms": round((now - started) * 1000),
                        "candidate_count": 0,
                        "candidates": [],
                        "candidates_truncated": False,
                        "retry_same_query": False,
                    },
                ))
            time.sleep(min(float(interval), deadline - now))

    def launch_app(
        self,
        app: AppRef | str | None = None,
        *,
        bundle_id: str | None = None,
        aumid: str | None = None,
        args: Sequence[str] | None = None,
        wait_for_window: float = 10.0,
    ) -> LaunchResult:
        identities = sum(value is not None for value in (app, bundle_id, aumid))
        if identities != 1:
            raise ValueError("exactly one of app, bundle_id, or aumid is required")
        if bundle_id is not None:
            raise ADHError(ErrorInfo("platform_not_supported", "bundle_id is macOS-only.", None, False, {}))
        if wait_for_window < 0:
            raise ValueError("wait_for_window cannot be negative")
        result = _object(self._call("launch_app", {
            "app": app.id if isinstance(app, AppRef) else app,
            "aumid": aumid,
            "args": list(args) if args is not None else [],
            "wait_for_window_ms": round(wait_for_window * 1000),
        }), "launch_app")
        return LaunchResult(
            app=app_ref(_object(result["app"], "launch_app.app")),
            started=bool(result["started"]),
            windows=tuple(window_ref(_object(item, "launch_app.window")) for item in result.get("windows", [])),
        )

    def focus_window(self, window: WindowRef) -> ActionResult:
        return self._action("focus_window", {
            "window": window.model_dump(), "delivery": "foreground", "verify": "auto",
        })

    def observe(
        self,
        window: WindowRef,
        *,
        include_screenshot: bool = True,
        include_tree: bool = True,
        include_actions: bool = False,
    ) -> Observation:
        if include_actions and not include_tree:
            raise ValueError("include_actions=True requires include_tree=True")
        result = self._call("observe", {
            "window_id": window.id, "include_screenshot": include_screenshot,
            "include_tree": include_tree, "include_actions": include_actions,
        })
        return observation(_object(result, "observe"))

    def observe_desktop(self, display: DisplayRef) -> DesktopObservation:
        if not isinstance(display, DisplayRef):
            raise TypeError("display must be a DisplayRef")
        result = self._call("observe_desktop", {"display": display.model_dump()})
        return desktop_observation(_object(result, "observe_desktop"))

    def project_to_desktop(self, window_observation: Observation, rect: Rect) -> DesktopRegion:
        if not isinstance(window_observation, Observation):
            raise TypeError("window_observation must be an Observation")
        if not isinstance(rect, Rect):
            raise TypeError("rect must be a Rect")
        if rect.width <= 0 or rect.height <= 0:
            raise ValueError("rect dimensions must be positive")
        screen = window_observation.screen
        if screen is None or screen.coordinate_space != "window_screenshot" or screen.window_origin is None:
            raise ValueError("window observation must include a screenshot and window origin")
        absolute = Rect(
            x=screen.window_origin.x + rect.x,
            y=screen.window_origin.y + rect.y,
            width=rect.width,
            height=rect.height,
        )
        matches = [
            display for display in self.list_displays()
            if _contains(display.bounds, absolute)
        ]
        if len(matches) != 1:
            raise ADHError(ErrorInfo(
                code="cross_display_region",
                message=(
                    "The projected region does not fit within exactly one current display."
                ),
                recovery="move_window_to_one_display_and_observe_again",
                retryable=True,
                details={"candidate_count": len(matches), "absolute_rect": absolute.model_dump()},
            ))
        display = matches[0]
        return DesktopRegion(
            display=display,
            rect=Rect(
                x=absolute.x - display.bounds.x,
                y=absolute.y - display.bounds.y,
                width=absolute.width,
                height=absolute.height,
            ),
        )

    @staticmethod
    def _point(value: PointLike | None) -> dict[str, JSONValue] | None:
        if value is None:
            return None
        if isinstance(value, Point):
            return value.model_dump()
        if len(value) != 2:
            raise ValueError("point tuple must contain exactly two values")
        return {"x": float(value[0]), "y": float(value[1])}

    @staticmethod
    def _element(value: ElementRef | None) -> dict[str, JSONValue] | None:
        if value is None:
            return None
        if not isinstance(value, ElementRef):
            raise TypeError("element must be an ElementRef")
        return value.model_dump()

    @staticmethod
    def _action_options(delivery: str, verify: str | None = None) -> None:
        if delivery not in ("auto", "foreground"):
            code = "background_unavailable" if delivery == "background" else "invalid_argument"
            raise ADHActionError(ErrorInfo(code, f"delivery={delivery!r} is unavailable.", None, False, {
                "delivery": delivery, "reason": "not_in_windows_first_usable"
            }))
        if verify not in (None, "auto", "none"):
            raise ADHActionError(ErrorInfo(
                "platform_not_supported", f"verify={verify!r} is unavailable.", None, False, {
                    "verify": verify, "reason": "not_in_windows_first_usable"
                },
            ))

    def _action(self, method: str, params: dict[str, JSONValue]) -> ActionResult:
        try:
            result = _object(self._call(method, params), method)
        except ADHActionError:
            raise
        except ADHError as exc:
            raise ADHActionError(exc.info) from exc
        if result.get("ok") is not True:
            raise ADHError(ErrorInfo("protocol_error", "Successful action response must contain ok=true.", "restart_daemon", True, {}))
        return ActionResult(ok=True)

    def click(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        observation: Observation | None = None,
        max_age_ms: int = 5000,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        if (element is None) == (at is None):
            raise ValueError("exactly one of element or at is required")
        point = self._point(at)
        point_guard: dict[str, JSONValue] | None = None
        if observation is not None:
            if not isinstance(observation, Observation):
                raise TypeError("observation must be an Observation")
            if element is not None or point is None:
                raise ValueError("observation guard requires a point target")
            if observation.window.id != window.id:
                raise ValueError("observation belongs to a different window")
            if self.session_id is not None and observation.session_id != self.session_id:
                raise ValueError("observation belongs to a different session")
            screen = observation.screen
            if screen is None or screen.coordinate_space != "window_screenshot":
                raise ValueError("observation guard requires a window screenshot")
            if isinstance(max_age_ms, bool) or not isinstance(max_age_ms, int):
                raise TypeError("max_age_ms must be an integer")
            if not 1 <= max_age_ms <= 5000:
                raise ValueError("max_age_ms must be between 1 and 5000")
            if not (
                0 <= float(point["x"]) < screen.width
                and 0 <= float(point["y"]) < screen.height
            ):
                raise ValueError("point lies outside the observation screenshot")
            point_guard = {
                "snapshot_id": observation.snapshot_id,
                "max_age_ms": max_age_ms,
            }
        self._action_options(delivery, verify)
        return self._action("click", {
            "window": window.model_dump(),
            "element": self._element(element),
            "at": point,
            "point_guard": point_guard,
            "delivery": delivery,
            "verify": verify,
        })

    def double_click(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        if (element is None) == (at is None):
            raise ValueError("exactly one of element or at is required")
        self._action_options(delivery, verify)
        return self._action("double_click", {
            "window": window.model_dump(), "element": self._element(element),
            "at": self._point(at), "delivery": delivery, "verify": verify,
        })

    def hover(
        self,
        window: WindowRef,
        *,
        element: ElementRef | None = None,
        at: PointLike | None = None,
        observation: Observation | None = None,
        max_age_ms: int = 5000,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        if (element is None) == (at is None):
            raise ValueError("exactly one of element or at is required")
        point = self._point(at)
        point_guard: dict[str, JSONValue] | None = None
        if observation is not None:
            if not isinstance(observation, Observation):
                raise TypeError("observation must be an Observation")
            if element is not None or point is None:
                raise ValueError("observation guard requires a point target")
            if observation.window.id != window.id:
                raise ValueError("observation belongs to a different window")
            if self.session_id is not None and observation.session_id != self.session_id:
                raise ValueError("observation belongs to a different session")
            screen = observation.screen
            if screen is None or screen.coordinate_space != "window_screenshot":
                raise ValueError("observation guard requires a window screenshot")
            if isinstance(max_age_ms, bool) or not isinstance(max_age_ms, int):
                raise TypeError("max_age_ms must be an integer")
            if not 1 <= max_age_ms <= 5000:
                raise ValueError("max_age_ms must be between 1 and 5000")
            if not (
                0 <= float(point["x"]) < screen.width
                and 0 <= float(point["y"]) < screen.height
            ):
                raise ValueError("point lies outside the observation screenshot")
            point_guard = {
                "snapshot_id": observation.snapshot_id,
                "max_age_ms": max_age_ms,
            }
        self._action_options(delivery, verify)
        return self._action("hover", {
            "window": window.model_dump(),
            "element": self._element(element),
            "at": point,
            "point_guard": point_guard,
            "delivery": delivery,
            "verify": verify,
        })

    def perform_secondary(
        self,
        window: WindowRef,
        *,
        element: ElementRef,
        action: str,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        if not action.strip():
            raise ValueError("action cannot be empty")
        self._action_options(delivery, verify)
        return self._action("perform_secondary", {
            "window": window.model_dump(), "element": self._element(element),
            "action": action, "delivery": delivery, "verify": verify,
        })

    def type_text(self, window: WindowRef, text: str, *, element: ElementRef | None = None,
                  delivery: str = "auto", verify: str = "auto") -> ActionResult:
        self._action_options(delivery, verify)
        return self._action("type_text", {"window": window.model_dump(), "text": text,
                                          "element": self._element(element), "delivery": delivery, "verify": verify})

    def set_value(
        self,
        window: WindowRef,
        value: str,
        *,
        element: ElementRef,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        if not isinstance(value, str):
            raise TypeError("value must be a string")
        self._action_options(delivery, verify)
        return self._action("set_value", {
            "window": window.model_dump(), "value": value,
            "element": self._element(element), "delivery": delivery, "verify": verify,
        })

    def press_key(self, window: WindowRef, key: str | None = None, *, keys: Sequence[str] | None = None,
                  delivery: str = "auto", verify: str = "auto") -> ActionResult:
        if (key is None) == (keys is None):
            raise ValueError("exactly one of key or keys is required")
        key_value = _key_token(key, "key") if key is not None else None
        key_values = _key_sequence(keys) if keys is not None else None
        self._action_options(delivery, verify)
        return self._action("press_key", {"window": window.model_dump(), "key": key_value,
                                          "keys": key_values,
                                          "delivery": delivery, "verify": verify})

    def press_global_key(
        self,
        key: str,
        *,
        expected_foreground: WindowRef | None = None,
    ) -> ActionResult:
        key = _key_token(key, "key")
        if expected_foreground is not None and not isinstance(expected_foreground, WindowRef):
            raise TypeError("expected_foreground must be a WindowRef")
        return self._action("press_global_key", {
            "key": key,
            "expected_foreground": (
                None if expected_foreground is None else expected_foreground.model_dump()
            ),
        })

    def scroll(self, window: WindowRef, *, dy: float = 0, dx: float = 0, element: ElementRef | None = None,
               at: PointLike | None = None, delivery: str = "auto") -> ActionResult:
        if dy == 0 and dx == 0:
            raise ValueError("scroll requires non-zero dx or dy")
        if element is not None and at is not None:
            raise ValueError("element and at are mutually exclusive")
        self._action_options(delivery)
        return self._action("scroll", {"window": window.model_dump(), "dy": dy, "dx": dx,
                                       "element": self._element(element), "at": self._point(at), "delivery": delivery})

    def drag(
        self,
        window: WindowRef,
        *,
        start: PointLike,
        end: PointLike,
        delivery: str = "auto",
        verify: str = "auto",
    ) -> ActionResult:
        start_value = self._point(start)
        end_value = self._point(end)
        if start_value == end_value:
            raise ValueError("drag start and end must differ")
        self._action_options(delivery, verify)
        return self._action("drag", {
            "window": window.model_dump(), "start": start_value, "end": end_value,
            "delivery": delivery, "verify": verify,
        })

    def drag_desktop(
        self,
        observation: DesktopObservation,
        *,
        start: PointLike,
        end: PointLike,
    ) -> ActionResult:
        if not isinstance(observation, DesktopObservation):
            raise TypeError("observation must be a DesktopObservation")
        start_value = self._point(start)
        end_value = self._point(end)
        if start_value == end_value:
            raise ValueError("drag start and end must differ")
        assert start_value is not None and end_value is not None
        for name, point_value in (("start", start_value), ("end", end_value)):
            if not (
                0 <= float(point_value["x"]) < observation.screen.width
                and 0 <= float(point_value["y"]) < observation.screen.height
            ):
                raise ValueError(f"{name} lies outside the desktop observation")
        return self._action("drag_desktop", {
            "display": observation.display.model_dump(),
            "start": start_value,
            "end": end_value,
        })

    def verify(self, window: WindowRef, condition: Mapping[str, JSONValue]) -> VerificationResult:
        if not isinstance(condition, Mapping) or len(condition) != 1:
            raise ValueError("condition must contain exactly one verification condition")
        result = _object(self._call("verify", {
            "window": window.model_dump(), "condition": dict(condition),
        }), "verify")
        raw_error = result.get("error")
        return VerificationResult(
            ok=bool(result.get("ok")),
            matched=bool(result.get("matched")),
            attempts=int(result.get("attempts", 0)),
            last_snapshot_id=(
                str(result["last_snapshot_id"])
                if result.get("last_snapshot_id") is not None else None
            ),
            duration_ms=int(result.get("duration_ms", 0)),
            error=error_info(_object(raw_error, "verify.error")) if raw_error is not None else None,
        )


assert READY_METHODS == frozenset({
    "connect", "list_apps", "list_displays", "get_display", "list_windows", "get_window",
    "launch_app", "observe", "observe_desktop", "project_to_desktop",
    "focus_window", "click", "double_click", "hover", "perform_secondary", "type_text",
    "set_value", "press_key", "press_global_key", "scroll", "drag", "drag_desktop", "verify",
}), "generated Windows readiness inventory drifted from the public Computer surface"


def _contains(container: Rect, child: Rect) -> bool:
    return (
        child.x >= container.x
        and child.y >= container.y
        and child.x + child.width <= container.x + container.width
        and child.y + child.height <= container.y + container.height
    )
