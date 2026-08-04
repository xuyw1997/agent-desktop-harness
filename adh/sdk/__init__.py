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
    DesktopObservation,
    DesktopRegion,
    DisplayRef,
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
from .observation_fixture import export_observation_fixture, load_observation_fixture
from .readiness import doctor_public_api_details


def __getattr__(name: str):
    if name == "Computer":
        from .computer import Computer

        return Computer
    if name in {"PythonSession", "start_session"}:
        from .execution import PythonSession, start_session

        return {"PythonSession": PythonSession, "start_session": start_session}[name]
    raise AttributeError(name)

__all__ = [
    "ADHActionError", "ADHError", "ActionResult", "AppRef", "ArtifactRef", "CellRequest",
    "CellResult", "CloseSessionResult", "Computer", "DesktopObservation", "DesktopRegion",
    "DisplayRef", "DoctorIssue", "DoctorReport", "ElementRef",
    "ElementSummary", "EmitItem", "ErrorInfo", "InstallIdentity", "LaunchResult", "Observation",
    "Point", "Rect", "ResetResult", "ScreenInfo", "SecondaryAction", "SessionInfo",
    "SessionLeaseResult",
    "PythonSession", "StartSessionRequest", "VerificationResult", "WindowRef",
    "start_session",
    "doctor_public_api_details",
    "export_observation_fixture", "load_observation_fixture",
]
