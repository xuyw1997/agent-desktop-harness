import json
import os


report = json.loads(os.environ["ADH_SMOKE_DOCTOR_REPORT"])
assert report["platform"] == "windows"
details = report["platform_details"]
assert details["ipc"]["reachable"] is True
assert details["runtime"]["daemon_pid"] > 0
assert details["runtime"]["driver_pid"] > 0
assert details["runtime"]["arch"] in {"x64", "arm64"}
assert report["adh_version"] == os.environ["ADH_SMOKE_CLI_VERSION"]
assert report["install"]["runtime_id"] == os.environ["ADH_SMOKE_RUNTIME_ID"]

result = {"daemon_pid": details["runtime"]["daemon_pid"], "driver_pid": details["runtime"]["driver_pid"]}
if "emit" in globals():
    emit(result)
else:
    print(json.dumps(result))
