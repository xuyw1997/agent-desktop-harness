//! Transport-neutral ADH protocol DTOs.
//!
//! This crate deliberately contains no Win32, COM, UIA, or native handle types.

pub mod action_result;
pub mod command;
pub mod diagnostics;
pub mod driver;
pub mod element_record;
pub mod error;
pub mod execution;
pub mod generated_capabilities;
pub mod generated_error_codes;
pub mod json;
pub mod observation;
pub mod response;
pub mod session;
pub mod version_identity;

pub use action_result::{ActionResult, VerificationResult};
pub use command::RequestEnvelope;
pub use diagnostics::{
    DoctorIssue, DoctorMode, DoctorReport, InstallChannel, InstallIdentity, IssueSeverity,
};
pub use driver::{
    DriverAction, DriverActionRequest, DriverActionResponse, DriverCapture,
    DriverDesktopDragRequest, DriverDesktopObservation, DriverElementTarget,
    DriverForegroundResult, DriverGetDisplayRequest, DriverGetWindowRequest,
    DriverGlobalKeyRequest, DriverLaunchRequest, DriverLaunchResponse, DriverListAppsRequest,
    DriverListDisplaysRequest, DriverListWindowsRequest, DriverObservation,
    DriverObserveDesktopRequest, DriverObserveRequest, DriverPointGuard, DriverRejectedPath,
    DriverTree, DriverWindow,
};
pub use element_record::{ElementRef, ElementSummary, SecondaryAction};
pub use error::ErrorInfo;
pub use execution::{
    CellRequest, CellResult, CellStatus, CloseSessionResult, CloseSessionStatus, EmitItem,
    EmitType, EntryAdapter, ResetResult, ResetStatus, StartSessionRequest, WorkerCapabilityContext,
    WorkerCellRequest, WorkerChildRequest, WorkerChildResult,
};
pub use observation::{
    AppRef, ArtifactRef, ArtifactType, CaptureScope, CoordinateSpace, DesktopObservation,
    DesktopRegion, DisplayRef, LaunchResult, Observation, Platform, Point, Rect, ScreenInfo,
    SessionInfo, SessionStatus, WindowId, WindowRef,
};
pub use response::ResponseEnvelope;
pub use session::{
    AttachSessionRequest, CloseSessionRequest, LeaseOwner, ReleaseSessionLeaseRequest,
    SessionLeaseRequest, SessionLeaseResult,
};
pub use version_identity::{IdentityError, VersionIdentity};
