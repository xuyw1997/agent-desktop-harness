//! Small safe wrappers around the Win32 ABI.
//!
//! All raw ABI calls live in `sys`; higher-level crates must not use raw handles.

mod action;
mod app_discovery;
mod capture;
mod control_overlay;
mod coordinate;
mod crash;
mod display;
mod hresult;
mod input;
mod job;
mod minidump;
mod named_mutex;
mod named_pipe;
mod owned_handle;
mod process;
mod random;
mod registry;
mod session;
mod signature;
mod sys;
mod uia;
mod windowing;

pub use action::{perform_uia_action, UiActionError, UiActionKind, UiActionResult, UiActionTarget};
pub use app_discovery::{
    discover_installed_apps, search_path_executable, AppLaunchKind, InstalledApp,
};
pub use capture::{capture_display_to_png, capture_window_to_png, CaptureResult};
pub use control_overlay::ControlOverlay;
pub use coordinate::{screen_rect_to_screenshot, NativeRect, PixelRect};
pub use crash::{install_crash_handler, write_crash_evidence};
pub use display::{display_for_window, enumerate_displays, resolve_display, DisplayInfo};
pub use hresult::{HResult, WindowsError};
pub use input::{
    ensure_foreground, focus_exposed_caption, focus_with_alt_unlock, input_desktop_available,
    send_key_tokens, send_mouse_click, send_mouse_double_click, send_mouse_drag, send_mouse_move,
    send_text_input, send_wheel_input, ForegroundState,
};
pub use job::ProcessJob;
pub use minidump::write_minidump;
pub use named_mutex::{NamedMutex, NamedMutexError};
pub use named_pipe::{
    NamedPipeClient, NamedPipeClientIdentity, NamedPipeConnection, NamedPipeServer,
};
pub use owned_handle::OwnedHandle;
pub use process::spawn_process_no_inherit;
pub use random::secure_random_bytes;
pub use registry::{
    broadcast_environment_change, delete_current_user_registry_tree,
    read_current_user_registry_string, read_current_user_registry_string_value,
    schedule_delete_on_reboot, set_current_user_registry_dword,
    set_current_user_registry_expand_string, set_current_user_registry_string,
};
pub use session::{
    current_process_security, current_session_identity, current_windows_version,
    process_is_running, process_security, ProcessSecurity, SessionIdentity, WindowsVersion,
};
pub use signature::verify_authenticode;
pub use uia::{
    read_control_tree, UiCaptureFailure, UiElement, UiSecondaryAction, UiTree, UiTreeError,
};
pub use windowing::{
    activate_application, enumerate_windows, foreground_window,
    initialize_per_monitor_dpi_awareness, parse_window_id, resolve_window, window_id, WindowInfo,
};
