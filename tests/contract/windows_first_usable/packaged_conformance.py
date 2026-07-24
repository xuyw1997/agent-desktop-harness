from adh.sdk._generated_capabilities import READY_METHOD_ORDER, UNAVAILABLE_METHODS, UNAVAILABLE_OPTIONS
from adh.sdk.errors import ADHError


apps = computer.list_apps()
assert apps
notepad_app = next(
    (app for app in apps if "notepad" in app.name.casefold() or "notepad" in app.id.casefold()),
    None,
)
launched = computer.launch_app(notepad_app or "notepad.exe")
window = launched.windows[0] if launched.windows else computer.get_window(app="Notepad")
windows = computer.list_windows("Notepad")
assert any(item.id == window.id for item in windows)
window = computer.get_window(window=window.id)
assert computer.focus_window(window).ok
observation = computer.observe(
    window, include_tree=True, include_screenshot=True, include_actions=True
)
editable_summary = max(
    (
        element
        for element in observation.elements
        if element.role.lower() in {"document", "textbox", "text_area", "text_field"}
        and element.bounds is not None
        and "enabled" in element.states
    ),
    key=lambda element: element.bounds.width * element.bounds.height,
)
editable = observation.element(editable_summary.element_index)
assert computer.click(window, element=editable, delivery="foreground", verify="none").ok
assert computer.set_value(window, "ADH Stage 7", element=editable, verify="none").ok
verification = computer.verify(window, {"text_visible": "ADH Stage 7"})
assert verification.ok and verification.matched and verification.attempts == 1
assert computer.double_click(window, element=editable, verify="none").ok
start = (editable_summary.bounds.x + 8, editable_summary.bounds.y + 8)
end = (editable_summary.bounds.x + 28, editable_summary.bounds.y + 8)
assert computer.drag(window, start=start, end=end, verify="none").ok
safe_secondary = next(
    (
        (element, action)
        for element in observation.elements
        for action in element.actions
        if action.id in {"toggle", "expand", "collapse", "select"}
    ),
    None,
)
if safe_secondary is not None:
    summary, secondary = safe_secondary
    assert computer.perform_secondary(
        window,
        element=observation.element(summary.element_index),
        action=secondary.id,
        verify="none",
    ).ok
assert computer.type_text(window, " append", element=editable, verify="none").ok
assert computer.press_key(window, key="Control_L+a", verify="none").ok
assert computer.press_key(window, key="BackSpace", verify="none").ok
assert computer.scroll(window, dy=-120, element=editable).ok

calls = {
    "list_apps": lambda: computer.list_apps(),
}
for name, reason in UNAVAILABLE_METHODS.items():
    try:
        calls[name]()
    except ADHError as error:
        assert error.info.details.get("reason") == reason
    else:
        raise AssertionError(f"{name} unexpectedly succeeded")

option_calls = {
    "action.delivery.background": lambda: computer.click(window, element=editable, delivery="background"),
    "action.verify.tree": lambda: computer.click(window, element=editable, verify="tree"),
    "action.verify.screenshot": lambda: computer.click(window, element=editable, verify="screenshot"),
}
for option, reason in UNAVAILABLE_OPTIONS.items():
    try:
        option_calls[option]()
    except ADHError as error:
        assert error.info.details.get("reason") == reason
    else:
        raise AssertionError(f"{option} unexpectedly succeeded")

computer.press_key(window, key="Alt+F4", verify="none")
emit({"ready_methods": list(READY_METHOD_ORDER), "deferred_methods": sorted(UNAVAILABLE_METHODS), "deferred_options": sorted(UNAVAILABLE_OPTIONS)})
