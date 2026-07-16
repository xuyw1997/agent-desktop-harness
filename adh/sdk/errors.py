from __future__ import annotations

from .models import ErrorInfo
from ._generated_error_codes import SESSION_BUSY, SESSION_NOT_FOUND, STANDARD_ERROR_CODES


class ADHError(RuntimeError):
    def __init__(self, info: ErrorInfo):
        super().__init__(info.message)
        self.info = info


class ADHActionError(ADHError):
    def __init__(self, info: ErrorInfo):
        from .models import ActionResult

        super().__init__(info)
        self.result = ActionResult(ok=False)


__all__ = [
    "ADHActionError", "ADHError", "ErrorInfo", "SESSION_BUSY", "SESSION_NOT_FOUND", "STANDARD_ERROR_CODES"
]
