import json
import os


report = json.loads(os.environ["ADH_SMOKE_DOCTOR_REPORT"])
cli_version = os.environ["ADH_SMOKE_CLI_VERSION"]
runtime_id = os.environ["ADH_SMOKE_RUNTIME_ID"]
component_identities = json.loads(os.environ["ADH_SMOKE_COMPONENT_IDENTITIES"])

assert report["ready"] is True
assert not any(issue["severity"] == "error" for issue in report["issues"])
assert report["adh_version"] == cli_version
assert report["install"]["runtime_id"] == runtime_id
assert report["install"]["install_channel"]
assert report["install"]["install_root"]
assert report["next_action"] is None or isinstance(report["next_action"], str)

for component in ("cli", "daemon", "driver", "worker", "manifest"):
    identity = component_identities[component]
    assert identity["adh_version"] == cli_version, component
    assert identity["runtime_id"] == runtime_id, component

result = {
    "adh_version": cli_version,
    "runtime_id": runtime_id,
    "ready": report["ready"],
    "identity_components": sorted(component_identities),
}
if "emit" in globals():
    emit(result)
else:
    print(json.dumps(result))
