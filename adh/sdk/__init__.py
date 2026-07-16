from .errors import ADHActionError, ADHError, ErrorInfo
from .models import (
    ActionResult,
    AppRef,
    ArtifactRef,
    CellRequest,
    CellResult,
    CloseSessionResult,
    DoctorIssue,
    DoctorReport,
    ElementRef,
    ElementSummary,
    EmitItem,
    InstallIdentity,
    LaunchResult,
    Observation,
    Point,
    Rect,
    ResetResult,
    ScreenInfo,
    SecondaryAction,
    SessionInfo,
    SessionLeaseResult,
    StartSessionRequest,
    VerificationResult,
    WindowRef,
)
from .readiness import doctor_public_api_details


def __getattr__(name: str):
    if name == "Computer":
        from .computer import Computer

        return Computer
    raise AttributeError(name)

__all__ = [
    "ADHActionError", "ADHError", "ActionResult", "AppRef", "ArtifactRef", "CellRequest",
    "CellResult", "CloseSessionResult", "Computer", "DoctorIssue", "DoctorReport", "ElementRef",
    "ElementSummary", "EmitItem", "ErrorInfo", "InstallIdentity", "LaunchResult", "Observation",
    "Point", "Rect", "ResetResult", "ScreenInfo", "SecondaryAction", "SessionInfo",
    "SessionLeaseResult",
    "StartSessionRequest", "VerificationResult", "WindowRef",
    "doctor_public_api_details",
]
