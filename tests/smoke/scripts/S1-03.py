import os


app = os.environ.get("ADH_SMOKE_EDITOR_APP", "Notepad")
text = os.environ.get("ADH_SMOKE_EDITOR_TEXT", "ADH smoke test")
window = computer.get_window(app=app)
before = computer.observe(window, include_tree=True, include_screenshot=True)
assert before.platform == "windows"
assert before.screen is not None
editable = next(element for element in before.elements if "text" in element.role.lower() and element.bounds is not None)
assert editable.bounds.x >= 0 and editable.bounds.y >= 0
assert editable.bounds.x + editable.bounds.width <= before.screen.width
assert editable.bounds.y + editable.bounds.height <= before.screen.height
editor = before.element(editable.element_index)
computer.click(window, element=editor)
computer.type_text(window, text, element=editor)
after = computer.observe(window, include_tree=True, include_screenshot=False)
assert text in (after.tree or "")

emit({"snapshot_id": after.snapshot_id, "coordinate_space": before.screen.coordinate_space})
