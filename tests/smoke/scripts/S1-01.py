import os


app = os.environ["ADH_SMOKE_APP"]
window = computer.get_window(window=os.environ.get("ADH_SMOKE_WINDOW_ID"), app=None if os.environ.get("ADH_SMOKE_WINDOW_ID") else app)
full = computer.observe(window, include_screenshot=True, include_tree=True, include_actions=False)
artifact_kinds = {artifact.kind for artifact in full.artifacts}
assert full.snapshot_id
assert full.tree is not None
assert full.screen is not None
assert "image" in artifact_kinds
assert "tree" in artifact_kinds or "jsonl" in artifact_kinds

metadata_only = computer.observe(window, include_screenshot=False, include_tree=False, include_actions=False)
metadata_kinds = {artifact.kind for artifact in metadata_only.artifacts}
assert metadata_only.screen is None
assert metadata_only.tree is None
assert "image" not in metadata_kinds
assert "tree" not in metadata_kinds
assert "jsonl" not in metadata_kinds

emit({"full_snapshot": full.snapshot_id, "metadata_snapshot": metadata_only.snapshot_id})
