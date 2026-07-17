import os


app = os.environ["ADH_SMOKE_APP"]
text = os.environ.get("ADH_SMOKE_EDITOR_TEXT", "ADH smoke test")
window = computer.get_window(window=os.environ.get("ADH_SMOKE_WINDOW_ID"), app=None if os.environ.get("ADH_SMOKE_WINDOW_ID") else app)
before = computer.observe(window, include_tree=True, include_screenshot=True)
editable = max(
    (
        element
        for element in before.elements
        if element.role.lower() in {"document", "textbox", "text_area", "text_field"}
        and "enabled" in element.states
        and element.bounds is not None
    ),
    key=lambda element: element.bounds.width * element.bounds.height,
)
editor = before.element(editable.element_index)
computer.click(window, element=editor)
computer.type_text(window, text, element=editor)
after = computer.observe(window, include_tree=True, include_screenshot=False)
assert text in (after.tree or "")

emit({"before": before.snapshot_id, "after": after.snapshot_id, "element_index": editable.element_index})
