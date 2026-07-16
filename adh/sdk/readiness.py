from __future__ import annotations

from ._generated_capabilities import (
    READY_METHOD_ORDER,
    READY_METHODS,
    READY_OPTIONS,
    UNAVAILABLE_METHODS,
    UNAVAILABLE_OPTIONS,
)
from .models import JSONValue


def doctor_public_api_details() -> dict[str, JSONValue]:
    """Return the generated DoctorReport `platform_details.public_api` projection."""
    return {
        "ready_methods": list(READY_METHOD_ORDER),
        "unavailable_methods": dict(UNAVAILABLE_METHODS),
        "ready_options": {name: list(values) for name, values in READY_OPTIONS.items()},
        "unavailable_options": dict(UNAVAILABLE_OPTIONS),
    }


__all__ = ["doctor_public_api_details"]
