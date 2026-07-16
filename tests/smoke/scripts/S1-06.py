import json
import os
from pathlib import Path
import socket
import subprocess
import sys

import jinja2
import jsonschema
import pydantic
import robot
import rich
import typer


data_root = Path(os.environ["ADH_DATA_ROOT"])
scratch = data_root / "smoke" / os.environ.get("ADH_SMOKE_RUN_ID", "S1-06")
scratch.mkdir(parents=True, exist_ok=True)
probe = scratch / "trusted-python.txt"
probe.write_text("trusted", encoding="utf-8")
assert probe.read_text(encoding="utf-8") == "trusted"

child = subprocess.run(
    [sys.executable, "-c", "import json; print(json.dumps({'child': 'ok'}))"],
    check=True,
    capture_output=True,
    text=True,
)
assert json.loads(child.stdout)["child"] == "ok"
assert socket.AF_INET

result = {
    "executable": sys.executable,
    "python": sys.version.split()[0],
    "packages": [typer.__name__, pydantic.__name__, jinja2.__name__, robot.__name__, jsonschema.__name__, rich.__name__],
    "scratch": str(scratch),
}
if "emit" in globals():
    emit(result)
else:
    print(json.dumps(result))
