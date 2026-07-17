from __future__ import annotations

import os
import sys
from pathlib import Path
from typing import Mapping


class EnvironmentSwitchRejected(ValueError):
    """Raised when a caller tries to replace the product runtime."""


_BLOCKED_ENVIRONMENT_KEYS = frozenset(
    {
        "PYTHONHOME",
        "PYTHONPATH",
        "PYTHONUSERBASE",
        "VIRTUAL_ENV",
        "CONDA_PREFIX",
        "CONDA_DEFAULT_ENV",
    }
)


def sanitize_environment(source: Mapping[str, str] | None = None) -> dict[str, str]:
    """Return an environment that cannot redirect the embedded interpreter."""

    environment = dict(os.environ if source is None else source)
    for key in tuple(environment):
        if key.upper() in _BLOCKED_ENVIRONMENT_KEYS:
            del environment[key]
    environment.update(
        {
            "PYTHONNOUSERSITE": "1",
            "PYTHONDONTWRITEBYTECODE": "1",
            "PYTHONSAFEPATH": "1",
        }
    )
    return environment


def resolve_runtime(executable: str | Path) -> Path:
    """Resolve only the sibling python-runtime directory of a native binary."""

    native = Path(executable).resolve(strict=True)
    runtime = native.parent / "python-runtime"
    python = runtime / "python.exe"
    dll = runtime / "python312.dll"
    manifest = runtime / "runtime-manifest.json"
    if not (python.is_file() and dll.is_file() and manifest.is_file()):
        raise FileNotFoundError(f"incomplete embedded Python runtime: {runtime}")
    return runtime


def fixed_module_paths(runtime: str | Path) -> tuple[str, ...]:
    runtime = Path(runtime).resolve(strict=True)
    return (
        str(runtime / "base-packages"),
        str(runtime / "Lib"),
    )


def apply_fixed_environment(runtime: str | Path) -> tuple[str, ...]:
    paths = fixed_module_paths(runtime)
    sys.path[:] = list(paths)
    return paths


def reject_environment_switch(*, python: str | None = None, environment: str | None = None) -> None:
    if python is not None or environment is not None:
        raise EnvironmentSwitchRejected(
            "ADH uses its release-locked embedded Python; environment switching is unavailable"
        )
