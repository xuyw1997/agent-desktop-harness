import json
import os
from pathlib import Path


sequence = json.loads(os.environ.get("ADH_SMOKE_CALCULATOR_SEQUENCE", '["1", "+", "2", "="]'))
window = computer.get_window(window=os.environ.get("ADH_SMOKE_WINDOW_ID"), app=None if os.environ.get("ADH_SMOKE_WINDOW_ID") else "Calculator")
snapshots = []

for label in sequence:
    state = computer.observe(window, include_tree=True, include_screenshot=False)
    snapshots.append(state.snapshot_id)
    automation_ids = {
        "1": {"num1Button"},
        "+": {"plusButton"},
        "2": {"num2Button"},
        "=": {"equalButton"},
    }[label]
    tree_artifact = next(artifact for artifact in state.artifacts if artifact.kind == "tree")
    full_tree = json.loads(Path(tree_artifact.path).read_text(encoding="utf-8"))
    button = next(
        element
        for element in full_tree["elements"]
        if element.get("automation_id") in automation_ids
    )
    computer.click(window, element=state.element(button["element_index"]))

after = computer.observe(window, include_tree=True, include_screenshot=True)
assert "3" in (after.tree or "")
emit({"steps": len(sequence), "snapshots": snapshots, "result_snapshot": after.snapshot_id})
