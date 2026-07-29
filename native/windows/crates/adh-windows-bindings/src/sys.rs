use std::ffi::{c_void, OsStr};
use std::io;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut, NonNull};

use crate::OwnedHandle;

type Handle = *mut c_void;
type Dword = u32;
type Bool = i32;

const TOKEN_QUERY: Dword = 0x0008;
const TOKEN_USER: Dword = 1;
const TOKEN_ELEVATION: Dword = 20;
const TOKEN_INTEGRITY_LEVEL: Dword = 25;
const TOKEN_UIACCESS: Dword = 26;
const UOI_NAME: i32 = 2;
const SM_REMOTESESSION: i32 = 0x1000;
const ERROR_ALREADY_EXISTS: Dword = 183;
const ERROR_PIPE_BUSY: Dword = 231;
const ERROR_PIPE_CONNECTED: Dword = 535;
const ERROR_BROKEN_PIPE: Dword = 109;
const GENERIC_READ: Dword = 0x8000_0000;
const GENERIC_WRITE: Dword = 0x4000_0000;
const OPEN_EXISTING: Dword = 3;
const CREATE_ALWAYS: Dword = 2;
const FILE_ATTRIBUTE_NORMAL: Dword = 0x80;
const PIPE_ACCESS_DUPLEX: Dword = 0x0000_0003;
const PIPE_TYPE_BYTE: Dword = 0;
const PIPE_READMODE_BYTE: Dword = 0;
const PIPE_WAIT: Dword = 0;
const PIPE_UNLIMITED_INSTANCES: Dword = 255;
const SDDL_REVISION_1: Dword = 1;
const MINIDUMP_NORMAL: Dword = 0;
const PROCESS_QUERY_LIMITED_INFORMATION: Dword = 0x1000;
const STILL_ACTIVE: Dword = 259;
const CREATE_NEW_PROCESS_GROUP: Dword = 0x0000_0200;
const CREATE_NO_WINDOW: Dword = 0x0800_0000;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: Dword = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: Dword = 0x0000_2000;
const BCRYPT_USE_SYSTEM_PREFERRED_RNG: Dword = 0x0000_0002;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const HKEY_CURRENT_USER: Handle = 0x8000_0001_usize as Handle;
const KEY_READ: Dword = 0x0002_0019;
const KEY_SET_VALUE: Dword = 0x0002;
const REG_OPTION_NON_VOLATILE: Dword = 0;
const REG_SZ: Dword = 1;
const REG_EXPAND_SZ: Dword = 2;
const REG_DWORD: Dword = 4;
const HWND_BROADCAST: Handle = 0xffff_usize as Handle;
const WM_SETTINGCHANGE: Dword = 0x001a;
const SMTO_ABORTIFHUNG: Dword = 0x0002;
const MOVEFILE_DELAY_UNTIL_REBOOT: Dword = 0x0000_0004;

#[derive(Clone, Copy)]
#[repr(C)]
struct SidAndAttributes {
    sid: *mut c_void,
    attributes: Dword,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct TokenUser {
    user: SidAndAttributes,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct TokenMandatoryLabel {
    label: SidAndAttributes,
}

#[repr(C)]
struct TokenElevation {
    token_is_elevated: Dword,
}

#[repr(C)]
struct SecurityAttributes {
    length: Dword,
    security_descriptor: *mut c_void,
    inherit_handle: Bool,
}

#[repr(C)]
struct StartupInfo {
    size: Dword,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: Dword,
    y: Dword,
    x_size: Dword,
    y_size: Dword,
    x_count_chars: Dword,
    y_count_chars: Dword,
    fill_attribute: Dword,
    flags: Dword,
    show_window: u16,
    reserved2_bytes: u16,
    reserved2: *mut u8,
    standard_input: Handle,
    standard_output: Handle,
    standard_error: Handle,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: Dword,
    thread_id: Dword,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct BasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: Dword,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: Dword,
    affinity: usize,
    priority_class: Dword,
    scheduling_class: Dword,
}

#[repr(C)]
struct ExtendedLimitInformation {
    basic_limit_information: BasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
extern "system" {
    #[link_name = "CloseHandle"]
    fn close_handle_raw(object: Handle) -> Bool;
    fn GetCurrentProcess() -> Handle;
    fn GetCurrentProcessId() -> Dword;
    fn GetCurrentThreadId() -> Dword;
    fn GetLastError() -> Dword;
    fn LocalFree(memory: Handle) -> Handle;
    fn ProcessIdToSessionId(process_id: Dword, session_id: *mut Dword) -> Bool;
    fn OpenProcess(desired_access: Dword, inherit_handle: Bool, process_id: Dword) -> Handle;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut Dword) -> Bool;
    fn CreateProcessW(
        application_name: *const u16,
        command_line: *mut u16,
        process_attributes: *const SecurityAttributes,
        thread_attributes: *const SecurityAttributes,
        inherit_handles: Bool,
        creation_flags: Dword,
        environment: *const c_void,
        current_directory: *const u16,
        startup_info: *mut StartupInfo,
        process_information: *mut ProcessInformation,
    ) -> Bool;
    fn CreateJobObjectW(attributes: *const SecurityAttributes, name: *const u16) -> Handle;
    fn SetInformationJobObject(
        job: Handle,
        information_class: Dword,
        information: *const c_void,
        information_length: Dword,
    ) -> Bool;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> Bool;
    fn CreateMutexW(
        attributes: *const SecurityAttributes,
        initial_owner: Bool,
        name: *const u16,
    ) -> Handle;
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: Dword,
        pipe_mode: Dword,
        maximum_instances: Dword,
        output_buffer_size: Dword,
        input_buffer_size: Dword,
        default_timeout: Dword,
        security_attributes: *const SecurityAttributes,
    ) -> Handle;
    fn ConnectNamedPipe(pipe: Handle, overlapped: *mut c_void) -> Bool;
    fn CreateFileW(
        name: *const u16,
        desired_access: Dword,
        share_mode: Dword,
        security_attributes: *const SecurityAttributes,
        creation_disposition: Dword,
        flags_and_attributes: Dword,
        template_file: Handle,
    ) -> Handle;
    fn WaitNamedPipeW(name: *const u16, timeout: Dword) -> Bool;
    fn GetNamedPipeClientProcessId(pipe: Handle, client_process_id: *mut Dword) -> Bool;
    fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: Dword)
        -> Bool;
    fn ReadFile(
        file: Handle,
        buffer: *mut c_void,
        bytes_to_read: Dword,
        bytes_read: *mut Dword,
        overlapped: *mut c_void,
    ) -> Bool;
    fn WriteFile(
        file: Handle,
        buffer: *const c_void,
        bytes_to_write: Dword,
        bytes_written: *mut Dword,
        overlapped: *mut c_void,
    ) -> Bool;
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(algorithm: Handle, buffer: *mut u8, count: Dword, flags: Dword) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn GetProcessWindowStation() -> Handle;
    fn GetThreadDesktop(thread_id: Dword) -> Handle;
    fn GetUserObjectInformationW(
        object: Handle,
        index: i32,
        information: *mut c_void,
        length: Dword,
        needed: *mut Dword,
    ) -> Bool;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SendMessageTimeoutW(
        window: Handle,
        message: Dword,
        word_param: usize,
        long_param: isize,
        flags: Dword,
        timeout: Dword,
        result: *mut usize,
    ) -> isize;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: Handle, desired_access: Dword, token: *mut Handle) -> Bool;
    fn GetTokenInformation(
        token: Handle,
        information_class: Dword,
        information: *mut c_void,
        information_length: Dword,
        return_length: *mut Dword,
    ) -> Bool;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> Bool;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        string_sd_revision: Dword,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut Dword,
    ) -> Bool;
    fn GetSidSubAuthorityCount(sid: *mut c_void) -> *mut u8;
    fn GetSidSubAuthority(sid: *mut c_void, sub_authority: Dword) -> *mut Dword;
    fn RegOpenKeyExW(
        key: Handle,
        subkey: *const u16,
        options: Dword,
        desired: Dword,
        result: *mut Handle,
    ) -> i32;
    fn RegCreateKeyExW(
        key: Handle,
        subkey: *const u16,
        reserved: Dword,
        class: *mut u16,
        options: Dword,
        desired: Dword,
        security_attributes: *const SecurityAttributes,
        result: *mut Handle,
        disposition: *mut Dword,
    ) -> i32;
    fn RegQueryValueExW(
        key: Handle,
        value_name: *const u16,
        reserved: *mut Dword,
        value_type: *mut Dword,
        data: *mut u8,
        data_size: *mut Dword,
    ) -> i32;
    fn RegSetValueExW(
        key: Handle,
        value_name: *const u16,
        reserved: Dword,
        value_type: Dword,
        data: *const u8,
        data_size: Dword,
    ) -> i32;
    fn RegDeleteTreeW(key: Handle, subkey: *const u16) -> i32;
    fn RegCloseKey(key: Handle) -> i32;
}

#[repr(C)]
struct OsVersionInfo {
    size: Dword,
    major: Dword,
    minor: Dword,
    build: Dword,
    platform_id: Dword,
    service_pack: [u16; 128],
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(version: *mut OsVersionInfo) -> i32;
}

#[link(name = "dbghelp")]
extern "system" {
    fn MiniDumpWriteDump(
        process: Handle,
        process_id: Dword,
        file: Handle,
        dump_type: Dword,
        exception_param: *const c_void,
        user_stream_param: *const c_void,
        callback_param: *const c_void,
    ) -> Bool;
}

pub(crate) fn close_handle(handle: NonNull<c_void>) {
    // SAFETY: OwnedHandle only constructs this closer for an owned valid Win32 HANDLE.
    let _ = unsafe { close_handle_raw(handle.as_ptr()) };
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}

fn handle(raw: Handle) -> io::Result<OwnedHandle> {
    // SAFETY: successful Win32 constructors transfer ownership of a valid HANDLE.
    unsafe { OwnedHandle::from_raw(raw) }.ok_or_else(io::Error::last_os_error)
}

pub(crate) fn current_user_sid() -> io::Result<String> {
    process_user_sid(unsafe { GetCurrentProcess() })
}

fn process_user_sid(process: Handle) -> io::Result<String> {
    let mut raw_token = null_mut();
    // SAFETY: output pointer is valid and process is a live process handle.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw_token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = handle(raw_token)?;
    let mut required = 0;
    // SAFETY: the first call intentionally requests the required buffer size.
    let _ =
        unsafe { GetTokenInformation(token.as_raw(), TOKEN_USER, null_mut(), 0, &mut required) };
    if required < size_of::<TokenUser>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0_u8; required as usize];
    // SAFETY: buffer has the exact size requested by GetTokenInformation.
    if unsafe {
        GetTokenInformation(
            token.as_raw(),
            TOKEN_USER,
            buffer.as_mut_ptr().cast(),
            required,
            &mut required,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful TOKEN_USER query initializes this possibly unaligned structure.
    let token_user = unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<TokenUser>()) };
    let mut string_sid = null_mut();
    // SAFETY: token_user.user.sid is valid while buffer is alive.
    if unsafe { ConvertSidToStringSidW(token_user.user.sid, &mut string_sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = wide_pointer_to_string(string_sid);
    // SAFETY: ConvertSidToStringSidW allocates with LocalAlloc.
    let _ = unsafe { LocalFree(string_sid.cast()) };
    result
}

pub(crate) fn named_pipe_client_identity(
    pipe: &OwnedHandle,
) -> io::Result<crate::NamedPipeClientIdentity> {
    let mut process_id = 0;
    // SAFETY: pipe is a connected server-side named-pipe handle and output is writable.
    if unsafe { GetNamedPipeClientProcessId(pipe.as_raw(), &mut process_id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenProcess is called for the client PID with query-only access.
    let raw_process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    let process = handle(raw_process)?;
    let user_sid = process_user_sid(process.as_raw())?;
    let mut terminal_session_id = 0;
    // SAFETY: output pointer is valid for one DWORD.
    if unsafe { ProcessIdToSessionId(process_id, &mut terminal_session_id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(crate::NamedPipeClientIdentity {
        process_id,
        user_sid,
        terminal_session_id,
    })
}

pub(crate) fn current_terminal_session_id() -> io::Result<u32> {
    let mut session_id = 0;
    // SAFETY: output pointer is valid for one DWORD.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session_id) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(session_id)
}

pub(crate) fn current_window_station_name() -> io::Result<String> {
    // SAFETY: GetProcessWindowStation returns a borrowed handle valid for the process lifetime.
    user_object_name(unsafe { GetProcessWindowStation() })
}

pub(crate) fn current_desktop_name() -> io::Result<String> {
    // SAFETY: GetThreadDesktop returns a borrowed handle for the current thread.
    user_object_name(unsafe { GetThreadDesktop(GetCurrentThreadId()) })
}

fn user_object_name(object: Handle) -> io::Result<String> {
    let mut required = 0;
    // SAFETY: first call requests the required buffer size.
    let _ = unsafe { GetUserObjectInformationW(object, UOI_NAME, null_mut(), 0, &mut required) };
    if required == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0_u16; (required as usize).div_ceil(2)];
    // SAFETY: buffer is sized according to the API-provided byte count.
    if unsafe {
        GetUserObjectInformationW(
            object,
            UOI_NAME,
            buffer.as_mut_ptr().cast(),
            required,
            &mut required,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let end = buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(buffer.len());
    String::from_utf16(&buffer[..end]).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid UTF-16 user object name",
        )
    })
}

pub(crate) fn is_remote_session() -> bool {
    // SAFETY: GetSystemMetrics has no pointer preconditions.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

pub(crate) fn current_process_security() -> io::Result<crate::ProcessSecurity> {
    // SAFETY: GetCurrentProcess returns a valid pseudo-handle for this process.
    process_security_for_handle(unsafe { GetCurrentProcess() })
}

pub(crate) fn process_security(process_id: u32) -> io::Result<crate::ProcessSecurity> {
    // SAFETY: a concrete process id and a non-inheritable handle are requested.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = handle(process)?;
    process_security_for_handle(process.as_raw())
}

fn process_security_for_handle(process: Handle) -> io::Result<crate::ProcessSecurity> {
    let mut raw_token = null_mut();
    // SAFETY: process is a queryable process handle and the output pointer is valid.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw_token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = handle(raw_token)?;
    let integrity_buffer = token_information(&token, TOKEN_INTEGRITY_LEVEL)?;
    // SAFETY: a successful query initializes this possibly unaligned structure.
    let label = unsafe {
        std::ptr::read_unaligned(integrity_buffer.as_ptr().cast::<TokenMandatoryLabel>())
    };
    // SAFETY: the SID is valid while integrity_buffer remains alive.
    let count_pointer = unsafe { GetSidSubAuthorityCount(label.label.sid) };
    if count_pointer.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: count_pointer belongs to the valid SID.
    let count = unsafe { *count_pointer };
    if count == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "integrity SID has no sub-authority",
        ));
    }
    // SAFETY: the last sub-authority exists because count is nonzero.
    let rid_pointer = unsafe { GetSidSubAuthority(label.label.sid, u32::from(count - 1)) };
    if rid_pointer.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: rid_pointer belongs to the valid SID.
    let rid = unsafe { *rid_pointer };
    let integrity = match rid {
        0x0000..=0x0fff => "untrusted",
        0x1000..=0x1fff => "low",
        0x2000..=0x2fff => "medium",
        0x3000..=0x3fff => "high",
        _ => "system",
    }
    .to_owned();

    let elevation = token_information(&token, TOKEN_ELEVATION)?;
    // SAFETY: a successful TokenElevation query initializes TOKEN_ELEVATION.
    let elevated = unsafe { &*elevation.as_ptr().cast::<TokenElevation>() }.token_is_elevated != 0;
    let uiaccess = token_information(&token, TOKEN_UIACCESS)?;
    if uiaccess.len() < size_of::<Dword>() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "TokenUIAccess response is too small",
        ));
    }
    // SAFETY: the buffer is at least one DWORD and suitably aligned for byte storage reads.
    let uiaccess = unsafe { std::ptr::read_unaligned(uiaccess.as_ptr().cast::<Dword>()) } != 0;
    Ok(crate::ProcessSecurity {
        integrity,
        elevated,
        uiaccess,
    })
}

pub(crate) fn current_windows_version() -> io::Result<crate::WindowsVersion> {
    // SAFETY: zeroed is valid for OSVERSIONINFOEX-compatible layout.
    let mut version: OsVersionInfo = unsafe { zeroed() };
    version.size = size_of::<OsVersionInfo>() as u32;
    // SAFETY: version points to a writable structure with the correct size.
    let status = unsafe { RtlGetVersion(&mut version) };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    Ok(crate::WindowsVersion {
        major: version.major,
        minor: version.minor,
        build: version.build,
    })
}

pub(crate) fn process_is_running(process_id: u32) -> io::Result<bool> {
    // SAFETY: OpenProcess is called with a concrete PID and no inherited handle.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if raw.is_null() {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::PermissionDenied {
            Err(error)
        } else {
            Ok(false)
        };
    }
    let process = handle(raw)?;
    let mut exit_code = 0;
    // SAFETY: exit_code points to writable DWORD storage.
    if unsafe { GetExitCodeProcess(process.as_raw(), &mut exit_code) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(exit_code == STILL_ACTIVE)
}

pub(crate) fn create_process_no_inherit(
    executable: &Path,
    current_directory: &Path,
) -> io::Result<u32> {
    let application = wide(executable.as_os_str());
    let mut command_line = quoted_command_line(executable);
    let directory = wide(current_directory.as_os_str());
    // SAFETY: zero is a valid initial state for these Win32 output structures.
    let mut startup: StartupInfo = unsafe { zeroed() };
    startup.size = size_of::<StartupInfo>() as u32;
    // SAFETY: zero is a valid initial state populated by CreateProcessW.
    let mut information: ProcessInformation = unsafe { zeroed() };
    // SAFETY: all strings are NUL-terminated and handle inheritance is disabled.
    if unsafe {
        CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
            null(),
            directory.as_ptr(),
            &mut startup,
            &mut information,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let process_id = information.process_id;
    let process = handle(information.process)?;
    let thread = handle(information.thread)?;
    drop(thread);
    drop(process);
    Ok(process_id)
}

pub(crate) fn create_kill_on_close_job() -> io::Result<OwnedHandle> {
    // SAFETY: null security attributes and name create an unnamed, non-inheritable Job Object.
    let raw = unsafe { CreateJobObjectW(null(), null()) };
    let job = handle(raw)?;
    // SAFETY: zero is the documented starting state for JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
    let mut limits: ExtendedLimitInformation = unsafe { zeroed() };
    limits.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: information points to a correctly sized immutable limit structure.
    if unsafe {
        SetInformationJobObject(
            job.as_raw(),
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            (&limits as *const ExtendedLimitInformation).cast(),
            size_of::<ExtendedLimitInformation>() as Dword,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

pub(crate) fn assign_process_to_job(
    job: &OwnedHandle,
    child: &std::process::Child,
) -> io::Result<()> {
    let process = child.as_raw_handle().cast();
    // SAFETY: both handles remain valid for the duration of the call.
    if unsafe { AssignProcessToJobObject(job.as_raw(), process) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn fill_secure_random(buffer: &mut [u8]) -> io::Result<()> {
    let count = Dword::try_from(buffer.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "random buffer is too large"))?;
    // SAFETY: the buffer is writable for exactly count bytes; the system RNG needs no provider handle.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            buffer.as_mut_ptr(),
            count,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    Ok(())
}

fn quoted_command_line(executable: &Path) -> Vec<u16> {
    let text = executable.as_os_str().to_string_lossy();
    let escaped = text.replace('"', r#"\""#);
    wide(OsStr::new(&format!(r#""{escaped}""#)))
}

fn token_information(token: &OwnedHandle, class: Dword) -> io::Result<Vec<u8>> {
    let mut required = 0;
    // SAFETY: first call requests the required buffer size.
    let _ = unsafe { GetTokenInformation(token.as_raw(), class, null_mut(), 0, &mut required) };
    if required == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0_u8; required as usize];
    // SAFETY: buffer has the exact size requested by GetTokenInformation.
    if unsafe {
        GetTokenInformation(
            token.as_raw(),
            class,
            buffer.as_mut_ptr().cast(),
            required,
            &mut required,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(buffer)
}

pub(crate) fn create_named_mutex(name: &str) -> io::Result<(OwnedHandle, bool)> {
    let name = wide(OsStr::new(name));
    // SAFETY: the UTF-16 name is NUL-terminated and valid for the duration of the call.
    let raw = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    let handle = handle(raw)?;
    // SAFETY: GetLastError immediately follows CreateMutexW.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    Ok((handle, already_exists))
}

pub(crate) fn user_only_pipe_sddl(user_sid: &str) -> String {
    format!("D:P(A;;GA;;;{user_sid})")
}

pub(crate) fn create_named_pipe(
    pipe_name: &str,
    allowed_user_sid: &str,
) -> io::Result<OwnedHandle> {
    let name = wide(OsStr::new(pipe_name));
    let sddl = wide(OsStr::new(&user_only_pipe_sddl(allowed_user_sid)));
    let mut descriptor = null_mut();
    // SAFETY: SDDL string and output pointer are valid.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SecurityAttributes {
        length: size_of::<SecurityAttributes>() as u32,
        security_descriptor: descriptor,
        inherit_handle: 0,
    };
    // SAFETY: arguments remain valid during the call; CreateNamedPipeW transfers HANDLE ownership.
    let raw = unsafe {
        CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            65_536,
            65_536,
            5_000,
            &attributes,
        )
    };
    // SAFETY: the security descriptor was allocated by LocalAlloc.
    let _ = unsafe { LocalFree(descriptor) };
    handle(raw)
}

pub(crate) fn connect_named_pipe(handle: &OwnedHandle) -> io::Result<()> {
    // SAFETY: handle owns a valid named-pipe server instance.
    if unsafe { ConnectNamedPipe(handle.as_raw(), null_mut()) } != 0 {
        return Ok(());
    }
    // SAFETY: GetLastError immediately follows ConnectNamedPipe.
    if unsafe { GetLastError() } == ERROR_PIPE_CONNECTED {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn open_named_pipe(pipe_name: &str, timeout_ms: u32) -> io::Result<OwnedHandle> {
    let name = wide(OsStr::new(pipe_name));
    for attempt in 0..2 {
        // SAFETY: name is a valid NUL-terminated path.
        let raw = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        if let Ok(handle) = handle(raw) {
            return Ok(handle);
        }
        let error = io::Error::last_os_error();
        if attempt == 0 && error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) {
            // SAFETY: name remains valid throughout the wait.
            if unsafe { WaitNamedPipeW(name.as_ptr(), timeout_ms) } != 0 {
                continue;
            }
        }
        return Err(error);
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "named pipe did not become available",
    ))
}

pub(crate) fn read_exact(handle: &OwnedHandle, buffer: &mut [u8]) -> io::Result<()> {
    let mut offset = 0;
    while offset < buffer.len() {
        let chunk = u32::try_from(buffer.len() - offset).unwrap_or(u32::MAX);
        let mut read = 0;
        // SAFETY: the target slice is writable for chunk bytes.
        let ok = unsafe {
            ReadFile(
                handle.as_raw(),
                buffer[offset..].as_mut_ptr().cast(),
                chunk,
                &mut read,
                null_mut(),
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "named pipe closed",
                ));
            }
            return Err(error);
        }
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "named pipe returned zero bytes",
            ));
        }
        offset += read as usize;
    }
    Ok(())
}

pub(crate) fn write_all(handle: &OwnedHandle, buffer: &[u8]) -> io::Result<()> {
    let mut offset = 0;
    while offset < buffer.len() {
        let chunk = u32::try_from(buffer.len() - offset).unwrap_or(u32::MAX);
        let mut written = 0;
        // SAFETY: the source slice is readable for chunk bytes.
        if unsafe {
            WriteFile(
                handle.as_raw(),
                buffer[offset..].as_ptr().cast(),
                chunk,
                &mut written,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if written == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "named pipe wrote zero bytes",
            ));
        }
        offset += written as usize;
    }
    Ok(())
}

pub(crate) fn write_current_process_minidump(path: &Path) -> io::Result<()> {
    let path = wide(path.as_os_str());
    // SAFETY: path is NUL-terminated and all optional pointers are null.
    let raw_file = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            0,
            null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    let file = handle(raw_file)?;
    // SAFETY: all handles and identifiers describe the current process.
    if unsafe {
        MiniDumpWriteDump(
            GetCurrentProcess(),
            GetCurrentProcessId(),
            file.as_raw(),
            MINIDUMP_NORMAL,
            null(),
            null(),
            null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn read_current_user_registry_string(
    subkey: &str,
    value_name: &str,
) -> io::Result<Option<String>> {
    read_current_user_registry_string_value(subkey, value_name)
        .map(|value| value.map(|(text, _)| text))
}

pub(crate) fn read_current_user_registry_string_value(
    subkey: &str,
    value_name: &str,
) -> io::Result<Option<(String, bool)>> {
    let subkey = wide(OsStr::new(subkey));
    let value_name = wide(OsStr::new(value_name));
    let mut key = null_mut();
    // SAFETY: all string pointers are NUL-terminated and key is a valid output pointer.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    let result = (|| {
        let mut value_type = 0;
        let mut size = 0;
        // SAFETY: this size query intentionally supplies a null data pointer.
        let status = unsafe {
            RegQueryValueExW(
                key,
                value_name.as_ptr(),
                null_mut(),
                &mut value_type,
                null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        if !matches!(value_type, REG_SZ | REG_EXPAND_SZ) || size % 2 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "registry value is not a UTF-16 string",
            ));
        }
        let mut bytes = vec![0_u8; size as usize];
        // SAFETY: the byte buffer has exactly the size requested by the first query.
        let status = unsafe {
            RegQueryValueExW(
                key,
                value_name.as_ptr(),
                null_mut(),
                &mut value_type,
                bytes.as_mut_ptr(),
                &mut size,
            )
        };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        let mut units = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        while units.last() == Some(&0) {
            units.pop();
        }
        String::from_utf16(&units)
            .map(|value| Some((value, value_type == REG_EXPAND_SZ)))
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid registry UTF-16"))
    })();
    // SAFETY: RegOpenKeyExW returned this owned registry key handle.
    let _ = unsafe { RegCloseKey(key) };
    result
}

pub(crate) fn set_current_user_registry_string(
    subkey: &str,
    value_name: &str,
    value: &str,
) -> io::Result<()> {
    let units = wide(OsStr::new(value));
    let bytes = units
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    set_current_user_registry_value(subkey, value_name, REG_SZ, &bytes)
}

pub(crate) fn set_current_user_registry_expand_string(
    subkey: &str,
    value_name: &str,
    value: &str,
) -> io::Result<()> {
    let units = wide(OsStr::new(value));
    let bytes = units
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect::<Vec<_>>();
    set_current_user_registry_value(subkey, value_name, REG_EXPAND_SZ, &bytes)
}

pub(crate) fn set_current_user_registry_dword(
    subkey: &str,
    value_name: &str,
    value: u32,
) -> io::Result<()> {
    set_current_user_registry_value(subkey, value_name, REG_DWORD, &value.to_le_bytes())
}

fn set_current_user_registry_value(
    subkey: &str,
    value_name: &str,
    value_type: Dword,
    value: &[u8],
) -> io::Result<()> {
    let subkey = wide(OsStr::new(subkey));
    let value_name = wide(OsStr::new(value_name));
    let mut key = null_mut();
    let mut disposition = 0;
    // SAFETY: strings are NUL-terminated and output pointers are valid.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null_mut(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut key,
            &mut disposition,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    // SAFETY: the byte slice remains valid for the duration of the call.
    let status = unsafe {
        RegSetValueExW(
            key,
            value_name.as_ptr(),
            0,
            value_type,
            value.as_ptr(),
            u32::try_from(value.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "registry value too large")
            })?,
        )
    };
    // SAFETY: RegCreateKeyExW returned this owned registry key handle.
    let _ = unsafe { RegCloseKey(key) };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status));
    }
    Ok(())
}

pub(crate) fn delete_current_user_registry_tree(subkey: &str) -> io::Result<()> {
    let subkey = wide(OsStr::new(subkey));
    // SAFETY: the subkey pointer is NUL-terminated.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey.as_ptr()) };
    if matches!(status, 0 | ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

pub(crate) fn broadcast_environment_change() -> io::Result<()> {
    let environment = wide(OsStr::new("Environment"));
    let mut result = 0_usize;
    // SAFETY: the string remains valid for the synchronous timeout call.
    let _ = unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            environment.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5_000,
            &mut result,
        )
    };
    Ok(())
}

pub(crate) fn schedule_delete_on_reboot(path: &Path) -> io::Result<()> {
    let path = wide(path.as_os_str());
    // SAFETY: the source path is NUL-terminated and a null destination requests deletion.
    if unsafe { MoveFileExW(path.as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide_pointer_to_string(pointer: *const u16) -> io::Result<String> {
    if pointer.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "null UTF-16 pointer",
        ));
    }
    let mut length = 0;
    // SAFETY: pointer refers to a NUL-terminated string returned by Win32.
    while unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: length was determined by scanning the same allocation.
    let slice = unsafe { std::slice::from_raw_parts(pointer, length) };
    String::from_utf16(slice)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-16 string"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::quoted_command_line;

    #[test]
    fn process_command_line_quotes_paths_with_spaces() {
        let command = quoted_command_line(Path::new(
            r"C:\Users\operator\Programs\ADH\payload\adhd.exe",
        ));
        let end = command.iter().position(|value| *value == 0).unwrap();
        assert_eq!(
            String::from_utf16(&command[..end]).unwrap(),
            r#""C:\Users\operator\Programs\ADH\payload\adhd.exe""#
        );
    }
}
