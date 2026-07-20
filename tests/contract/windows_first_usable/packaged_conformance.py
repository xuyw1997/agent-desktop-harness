from adh.sdk._generated_capabilities import READY_METHOD_ORDER, UNAVAILABLE_METHODS, UNAVAILABLE_OPTIONS
from adh.sdk.errors import ADHError


launched = computer.launch_app("notepad.exe")
window = launched.windows[0] if launched.windows else computer.get_window(app="Notepad")
windows = computer.list_windows("Notepad")
assert any(item.id == window.id for item in windows)
window = computer.get_window(window=window.id)
observation = computer.observe(window, include_tree=True, include_screenshot=True)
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
assert computer.type_text(window, "ADH Stage 7", element=editable, verify="none").ok
assert computer.press_key(window, key="Control_L+a", verify="none").ok
assert computer.press_key(window, key="BackSpace", verify="none").ok
assert computer.scroll(window, dy=-120, element=editable).ok

calls = {
    "list_apps": lambda: computer.list_apps(),
    "focus_window": lambda: computer.focus_window(window),
    "double_click": lambda: computer.double_click(window),
    "perform_secondary": lambda: computer.perform_secondary(window),
    "set_value": lambda: computer.set_value(window, "x"),
    "drag": lambda: computer.drag(window),
    "verify": lambda: computer.verify(window, {}),
}
for name, reason in UNAVAILABLE_METHODS.items():
    try:
        calls[name]()
    except ADHError as error:
        assert error.info.details.get("reason") == reason
    else:
        raise AssertionError(f"{name} unexpectedly succeeded")

option_calls = {
    "observe.include_actions": lambda: computer.observe(window, include_actions=True),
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
