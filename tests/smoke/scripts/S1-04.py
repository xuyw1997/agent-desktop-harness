import json
import os


sequence = json.loads(os.environ.get("ADH_SMOKE_CALCULATOR_SEQUENCE", '["1", "+", "2", "="]'))
window = computer.get_window(app="Calculator")
snapshots = []

for label in sequence:
    state = computer.observe(window, include_tree=True, include_screenshot=False)
    snapshots.append(state.snapshot_id)
    button = next(element for element in state.elements if element.role == "button" and element.name == label)
    computer.click(window, element=state.element(button.element_index))

after = computer.observe(window, include_tree=True, include_screenshot=True)
assert "3" in (after.tree or "")
emit({"steps": len(sequence), "snapshots": snapshots, "result_snapshot": after.snapshot_id})
