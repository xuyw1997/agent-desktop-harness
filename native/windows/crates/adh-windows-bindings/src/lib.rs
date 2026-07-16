//! Small safe wrappers around the Win32 ABI.
//!
//! All raw ABI calls live in `sys`; higher-level crates must not use raw handles.

mod crash;
mod hresult;
mod minidump;
mod named_mutex;
mod named_pipe;
mod owned_handle;
mod process;
mod session;
mod sys;

pub use crash::{install_crash_handler, write_crash_evidence};
pub use hresult::{HResult, WindowsError};
pub use minidump::write_minidump;
pub use named_mutex::{NamedMutex, NamedMutexError};
pub use named_pipe::{
    NamedPipeClient, NamedPipeClientIdentity, NamedPipeConnection, NamedPipeServer,
};
pub use owned_handle::OwnedHandle;
pub use process::spawn_process_no_inherit;
pub use session::{
    current_process_security, current_session_identity, current_windows_version,
    process_is_running, ProcessSecurity, SessionIdentity, WindowsVersion,
};
