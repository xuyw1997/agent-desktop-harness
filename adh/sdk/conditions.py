from __future__ import annotations

from collections.abc import Callable, Mapping
from typing import TypeAlias

from .models import JSONValue, Observation

ConditionSpec: TypeAlias = Mapping[str, JSONValue]
Condition: TypeAlias = ConditionSpec | Callable[[Observation], bool]

__all__ = ["Condition", "ConditionSpec"]
