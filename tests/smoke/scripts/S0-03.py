import json
import os


report = json.loads(os.environ["ADH_SMOKE_DOCTOR_REPORT"])
assert report["platform"] == "macos"
details = report["platform_details"]
identity = details["app_identity"]
permissions = details["permissions"]
assert identity["stable_install_location"] is True
assert identity["code_signature"]["signed"] is True
assert details["ipc"]["reachable"] is True
assert permissions["accessibility"]["granted"] is True
assert permissions["screen_recording"]["granted"] is True

result = {"bundle_id": identity["bundle_id"], "permissions": "ready"}
if "emit" in globals():
    emit(result)
else:
    print(json.dumps(result))
