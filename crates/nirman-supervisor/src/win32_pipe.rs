//! The single scoped Win32 FFI module for named-pipe security descriptors,
//! session-discriminated naming, and post-accept peer identity (TA §57.3,
//! §57.11; **ADR-267**).
//!
//! ADR-267 admits exactly one `unsafe` module in this workspace because three
//! operations `SupervisorConnection` must perform have no safe-Rust or `std`
//! expression:
//!
//! 1. `ProcessIdToSessionId`, to derive a pipe name no other Windows session
//!    shares ([`current_session_id`]);
//! 2. an explicit DACL built from a SID list, applied to the pipe at creation
//!    ([`create_supervisor_pipe`], [`create_worker_pipe`]);
//! 3. resolving an accepted client's process id to its image path and token
//!    user SID ([`peer_identity`]).
//!
//! The four rules of that decision are enforced here:
//!
//! - **Rule 1.** This is the only file in the workspace carrying
//!   `#![allow(unsafe_code)]`. The workspace lint stays `unsafe_code =
//!   "forbid"`; this crate lowers it to `deny` because `forbid` cannot be
//!   narrowed by an inner `allow`, and every other module of every crate
//!   therefore still rejects `unsafe` outright.
//! - **Rule 2.** The surface is limited to those operations and nothing else.
//! - **Rule 3.** No `unsafe` item is `pub`, no raw handle, `SID` pointer, or
//!   security-descriptor pointer crosses the module boundary, and every failure
//!   path closes the handle it opened. A caller cannot request a DACL that
//!   omits the user ACE, adds `ALL APPLICATION PACKAGES`, or widens access
//!   beyond the two named ACEs: the user ACE is always minted from the calling
//!   process's own token, the grant rights are fixed constants, and the only
//!   caller-supplied SID is an AppContainer SID validated by
//!   [`validate_container_sid`].
//! - **Rule 4.** Nothing here decides admission. [`peer_identity`] observes and
//!   returns; the verdict belongs to `SupervisorConnection`.
//!
//! The DACL is applied *at creation* through the security attributes, so a pipe
//! instance is never briefly reachable under the process default DACL.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};

use nirman_policy::SandboxProfile;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

// --- Win32 constants -------------------------------------------------------

/// `TOKEN_QUERY`: read a token's user.
const TOKEN_QUERY: u32 = 0x0008;
/// `TokenUser`: the token's user SID information class.
const TOKEN_USER_CLASS: i32 = 1;
/// `PROCESS_QUERY_LIMITED_INFORMATION`: read a process's image name.
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// `SDDL_REVISION_1`: the revision both SDDL conversions speak.
const SDDL_REVISION_1: u32 = 1;
/// `DACL_SECURITY_INFORMATION`: read a pipe's discretionary ACL.
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
/// `SE_KERNEL_OBJECT`: a named pipe is a kernel object.
const SE_KERNEL_OBJECT: i32 = 6;
/// The `ALL APPLICATION PACKAGES` group SID (TA §57.3, §57.11). No DACL built
/// here may name it: it is the SID that would reopen the pipe to every peer
/// AppContainer.
const ALL_APPLICATION_PACKAGES_SID: &str = "S-1-15-2-1";
/// The AppContainer SID prefix. A per-lease worker container SID is
/// `S-1-15-2-<derived components>`.
const APPCONTAINER_SID_PREFIX: &str = "S-1-15-2-";
/// `FILE_GENERIC_READ`: read access a worker needs on its own pipe.
const FILE_GENERIC_READ: &str = "FR";
/// `FILE_GENERIC_WRITE`: write access a worker needs on its own pipe.
const FILE_GENERIC_WRITE: &str = "FW";

// --- Win32 types and imports ----------------------------------------------

/// A Win32 `HANDLE` (`*mut c_void`).
type Handle = *mut c_void;
/// A Win32 `PSID` (`*mut c_void`).
type Psid = *mut c_void;
/// A Win32 `BOOL` (`i32`).
type Bool = i32;

/// `SECURITY_ATTRIBUTES`, as `CreateNamedPipeW` consumes it.
#[repr(C)]
struct SecurityAttributes {
    n_length: u32,
    security_descriptor: *mut c_void,
    inherit_handle: Bool,
}

/// `SID_AND_ATTRIBUTES`, the value of `TOKEN_USER`.
#[repr(C)]
struct SidAndAttributes {
    sid: Psid,
    attributes: u32,
}

/// `TOKEN_USER`, the `TokenUser` information class.
#[repr(C)]
struct TokenUser {
    user: SidAndAttributes,
}

/// `THREADENTRY32`, the thread-list entry `Thread32First`/`Thread32Next` fill.
#[repr(C)]
struct ThreadEntry32 {
    dw_size: u32,
    cnt_usage: u32,
    th32_thread_id: u32,
    th32_owner_process_id: u32,
    tp_base_pri: i32,
    tp_delta_pri: i32,
    flags: u32,
}

/// `CREATE_SUSPENDED`: start the child with its initial thread suspended so it
/// can be assigned to its [`SandboxJob`] before it executes.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// `CREATE_NO_WINDOW`: a console child must not flash a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// `STARTF_USESTDHANDLES`: the standard handles in `STARTUPINFO` are real.
const STARTF_USESTDHANDLES: u32 = 0x0000_0100;
/// `TOKEN_ASSIGN_PRIMARY`: the token may be given to a new process.
const TOKEN_ASSIGN_PRIMARY: u32 = 0x0001;
/// `TOKEN_DUPLICATE`: the token may be duplicated or restricted.
const TOKEN_DUPLICATE: u32 = 0x0002;
/// `TOKEN_ADJUST_GROUPS`: the token's groups may be changed.
const TOKEN_ADJUST_GROUPS: u32 = 0x0040;
/// `TOKEN_ADJUST_DEFAULT`: the token's default DACL may be changed.
const TOKEN_ADJUST_DEFAULT: u32 = 0x0080;
/// `DISABLE_MAX_PRIVILEGE`: drop every privilege from the restricted token.
const DISABLE_MAX_PRIVILEGE: u32 = 0x0000_0001;
/// `BUILTIN\Users`: the group whose read/execute grants let system images and
/// libraries load under the restricted token's second access check.
const BUILTIN_USERS_SID: &str = "S-1-5-32-545";
/// `NT AUTHORITY\RESTRICTED`: the SID the desktop and window station DACLs
/// grant to restricted-token processes; without it the child dies at startup
/// with `STATUS_ACCESS_DENIED`.
const RESTRICTED_CODE_SID: &str = "S-1-5-12";
/// `CREATE_UNICODE_ENVIRONMENT`: the supplied environment block is UTF-16.
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
/// `INFINITE` for `WaitForSingleObject`.
const WAIT_INFINITE: u32 = u32::MAX;

/// `TH32CS_SNAPTHREAD`: snapshot every thread of the system.
const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
/// `THREAD_SUSPEND_RESUME`: the access `ResumeThread` needs.
const THREAD_SUSPEND_RESUME: u32 = 0x0000_0002;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> Handle;
    fn ProcessIdToSessionId(process_id: u32, session_id: *mut u32) -> Bool;
    fn CloseHandle(handle: Handle) -> Bool;
    fn OpenProcess(access: u32, inherit: Bool, process_id: u32) -> Handle;
    fn QueryFullProcessImageNameW(
        process: Handle,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> Bool;
    fn GetNamedPipeClientProcessId(pipe: Handle, client_process_id: *mut u32) -> Bool;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CreateJobObjectW(security: *mut SecurityAttributes, name: *const u16) -> Handle;
    fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, length: u32) -> Bool;
    fn QueryInformationJobObject(
        job: Handle,
        class: i32,
        info: *mut c_void,
        length: u32,
        return_length: *mut u32,
    ) -> Bool;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> Bool;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> Bool;
    fn CreatePipe(
        read_pipe: *mut Handle,
        write_pipe: *mut Handle,
        security: *mut SecurityAttributes,
        size: u32,
    ) -> Bool;
    fn CreatePseudoConsole(
        size: Coord,
        input: Handle,
        output: Handle,
        flags: u32,
        hpc: *mut Handle,
    ) -> i32;
    fn ResizePseudoConsole(hpc: Handle, size: Coord) -> i32;
    fn ClosePseudoConsole(hpc: Handle);
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        attribute_count: u32,
        flags: u32,
        size: *mut usize,
    ) -> Bool;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *const c_void,
        size: usize,
        previous_value: *mut c_void,
        return_size: *mut usize,
    ) -> Bool;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        application_name: *const u16,
        command_line: *mut u16,
        process_attributes: *mut SecurityAttributes,
        thread_attributes: *mut SecurityAttributes,
        inherit_handles: Bool,
        creation_flags: u32,
        environment: *const c_void,
        current_directory: *const u16,
        startup_info: *const StartupInfoExW,
        process_information: *mut ProcessInformation,
    ) -> Bool;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn WriteFile(
        file: Handle,
        buffer: *const u8,
        bytes_to_write: u32,
        bytes_written: *mut u32,
        overlapped: *mut c_void,
    ) -> Bool;
    fn ResumeThread(thread: Handle) -> u32;
    fn OpenThread(access: u32, inherit: Bool, thread_id: u32) -> Handle;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> Handle;
    fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry32) -> Bool;
    fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry32) -> Bool;
    fn TerminateProcess(process: Handle, exit_code: u32) -> Bool;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> Bool;
}

/// Resume the initial thread of a process started with [`CREATE_SUSPENDED`].
///
/// The child is started suspended, assigned to its [`SandboxJob`], and only
/// then resumed, so no instruction runs outside the job. The caller must not
/// resume a process that is not its own suspended child.
///
/// # Errors
///
/// Returns the OS error when the thread snapshot, thread open, or resume fails,
/// and `NotFound` when the process has no thread to resume.
pub fn resume_suspended_process(process_id: u32) -> io::Result<()> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot.is_null() || snapshot as isize == -1 {
        return Err(io::Error::last_os_error());
    }
    let mut entry = ThreadEntry32 {
        dw_size: std::mem::size_of::<ThreadEntry32>() as u32,
        cnt_usage: 0,
        th32_thread_id: 0,
        th32_owner_process_id: 0,
        tp_base_pri: 0,
        tp_delta_pri: 0,
        flags: 0,
    };
    let mut outcome = Err(io::Error::new(
        io::ErrorKind::NotFound,
        "the suspended process has no thread to resume",
    ));
    let mut more = unsafe { Thread32First(snapshot, &raw mut entry) };
    while more != 0 {
        if entry.th32_owner_process_id == process_id {
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32_thread_id) };
            if !thread.is_null() {
                let previous = unsafe { ResumeThread(thread) };
                let error = if previous == u32::MAX {
                    Some(io::Error::last_os_error())
                } else {
                    None
                };
                unsafe {
                    CloseHandle(thread);
                }
                outcome = match error {
                    Some(error) => Err(error),
                    None => Ok(()),
                };
                break;
            }
        }
        more = unsafe { Thread32Next(snapshot, &raw mut entry) };
    }
    unsafe {
        CloseHandle(snapshot);
    }
    outcome
}

/// Derive the deterministic per-lease AppContainer SID for a worker (TA §57.11).
///
/// Every worker of one lease shares one container SID and two leases never
/// share one; the SID is the `S-1-15-2-<component>` form the two-ACE pipe DACL
/// names as its second access-allowed entry.
#[must_use]
pub fn derive_worker_container_sid(lease_id: &str) -> String {
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in b"nirman-worker-appcontainer:"
        .iter()
        .chain(lease_id.as_bytes())
    {
        state ^= u64::from(*byte);
        state = state.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut components = [0u32; 8];
    for slot in &mut components {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        *slot = (z % 3_000_000_000) as u32 + 1;
    }
    format!(
        "S-1-15-2-{}-{}-{}-{}-{}-{}-{}-{}",
        components[0],
        components[1],
        components[2],
        components[3],
        components[4],
        components[5],
        components[6],
        components[7]
    )
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> Bool;
    fn GetTokenInformation(
        token: Handle,
        class: i32,
        information: *mut c_void,
        length: u32,
        returned: *mut u32,
    ) -> Bool;
    fn ConvertSidToStringSidW(sid: Psid, string: *mut *mut u16) -> Bool;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> Bool;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
        descriptor: *mut c_void,
        revision: u32,
        information: u32,
        string: *mut *mut u16,
        length: *mut u32,
    ) -> Bool;
    fn GetSecurityInfo(
        handle: Handle,
        object_type: i32,
        information: u32,
        owner: *mut Psid,
        group: *mut Psid,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        descriptor: *mut *mut c_void,
    ) -> u32;
    fn ConvertStringSidToSidW(string: *const u16, sid: *mut Psid) -> Bool;
    fn CreateRestrictedToken(
        base_token: Handle,
        flags: u32,
        disable_count: u32,
        disable_sids: *mut SidAndAttributes,
        delete_count: u32,
        delete_sids: *mut SidAndAttributes,
        restrict_count: u32,
        restrict_sids: *mut SidAndAttributes,
        new_token: *mut Handle,
    ) -> Bool;
    fn CreateProcessAsUserW(
        token: Handle,
        application_name: *const u16,
        command_line: *mut u16,
        process_attributes: *mut SecurityAttributes,
        thread_attributes: *mut SecurityAttributes,
        inherit_handles: Bool,
        creation_flags: u32,
        environment: *const c_void,
        current_directory: *const u16,
        startup_info: *const StartupInfoW,
        process_information: *mut ProcessInformation,
    ) -> Bool;
}

// --- Observed peer identity ------------------------------------------------

/// What the supervisor observed about an accepted pipe client (TA §57.3).
///
/// The module reports; it never admits. `SupervisorConnection` compares these
/// observations with the installation's own identity and decides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerIdentity {
    /// The client process id the pipe reports.
    pub process_id: u32,
    /// The client's Windows session.
    pub session_id: u32,
    /// The client's full image path, as the kernel reports it.
    pub image_path: PathBuf,
    /// The string form of the client token's user SID.
    pub user_sid: String,
}

// --- Pure decision helpers (no FFI) ---------------------------------------

/// Whether a string is a syntactically valid string-form SID.
///
/// Only `S-` followed by hyphen-separated decimal components is accepted. This
/// is what keeps an SDDL built here from being injectable: every SID that
/// reaches [`supervisor_sddl`] or [`worker_sddl`] passes this check first, so no
/// caller-supplied text can add an ACE.
#[must_use]
pub fn is_sid_string(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("S-") else {
        return false;
    };
    let mut components = rest.split('-');
    components.next().is_some_and(|revision| {
        !revision.is_empty() && revision.bytes().all(|b| b.is_ascii_digit())
    }) && components
        .all(|component| !component.is_empty() && component.bytes().all(|b| b.is_ascii_digit()))
}

/// Validate a caller-supplied per-lease AppContainer SID (TA §57.11).
///
/// The worker pipe's second ACE names exactly one AppContainer. A SID that is
/// not an AppContainer SID would name a principal the DACL was never reviewed
/// for, and `ALL APPLICATION PACKAGES` would reopen the pipe to every peer
/// container, so both are refused here.
///
/// # Errors
///
/// Returns `InvalidInput` for an empty value, a malformed SID, a SID outside
/// the AppContainer range, or `ALL APPLICATION PACKAGES`.
pub fn validate_container_sid(container_sid: &str) -> io::Result<()> {
    if container_sid.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the worker container SID is empty",
        ));
    }
    if !is_sid_string(container_sid) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the worker container SID is not a valid string-form SID",
        ));
    }
    if container_sid.eq_ignore_ascii_case(ALL_APPLICATION_PACKAGES_SID) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ALL APPLICATION PACKAGES is never granted on a worker pipe",
        ));
    }
    if !container_sid.starts_with(APPCONTAINER_SID_PREFIX) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the worker container SID is not an AppContainer SID",
        ));
    }
    Ok(())
}

/// The SDDL for the supervisor pipe: exactly one access-allowed ACE, full
/// control, for the invoking user (TA §57.3).
///
/// `D:P` marks the DACL protected, so no inherited ACE from a parent directory
/// or the process default DACL is added.
///
/// # Errors
///
/// Returns `InvalidInput` when `user_sid` is not a string-form SID.
pub fn supervisor_sddl(user_sid: &str) -> io::Result<String> {
    if !is_sid_string(user_sid) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the current user SID is not a valid string-form SID",
        ));
    }
    Ok(format!("D:P(A;;GA;;;{user_sid})"))
}

/// The SDDL for a worker pipe: exactly two access-allowed ACEs — full control
/// for the invoking user, and read/write for the per-lease AppContainer
/// (TA §57.11).
///
/// # Errors
///
/// Returns `InvalidInput` when either SID is malformed or when the container SID
/// is not an admissible per-lease AppContainer SID.
pub fn worker_sddl(user_sid: &str, container_sid: &str) -> io::Result<String> {
    if !is_sid_string(user_sid) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the current user SID is not a valid string-form SID",
        ));
    }
    validate_container_sid(container_sid)?;
    Ok(format!(
        "D:P(A;;GA;;;{user_sid})(A;;{FILE_GENERIC_READ}{FILE_GENERIC_WRITE};;;{container_sid})"
    ))
}

// --- The three licensed operations ----------------------------------------

/// The Windows session this supervisor process runs in.
///
/// TA §57.3 derives the pipe name from the current user's session through
/// `ProcessIdToSessionId`, so two users on one host can never share a pipe name
/// even when they share an installation identity.
///
/// # Errors
///
/// Returns the last Windows error when the session cannot be resolved.
pub fn current_session_id() -> io::Result<u32> {
    let mut session_id = 0u32;
    // SAFETY: `GetCurrentProcessId` takes no arguments and cannot fail; the
    // out-pointer is a live stack slot for the duration of the call.
    let succeeded = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session_id) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(session_id)
}

/// The string form of the invoking process's own user SID.
///
/// This is `CURRENT_USER_SID`: the principal every DACL built here grants, and
/// the value a peer's token user SID is compared with (TA §57.3, §57.11).
///
/// # Errors
///
/// Returns the last Windows error when the process token cannot be opened or its
/// user SID cannot be read or converted.
pub fn current_user_sid() -> io::Result<String> {
    let mut token: Handle = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that is never closed;
    // `token` is a live out-pointer.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(io::Error::last_os_error());
    }
    // The handle is closed on every path below; `user_sid_of_token` owns no
    // handle.
    let result = user_sid_of_token(token);
    // SAFETY: `token` was opened by `OpenProcessToken` above and is closed
    // exactly once, here.
    unsafe {
        CloseHandle(token);
    }
    result
}

/// The string form of a process token's user SID.
fn user_sid_of_token(token: Handle) -> io::Result<String> {
    let mut needed = 0u32;
    // SAFETY: a null buffer with zero length is the documented size query.
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0u8; needed as usize];
    let mut returned = 0u32;
    // SAFETY: `buffer` is `needed` bytes of writable storage and `returned`
    // points at a live `u32`.
    let read = unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buffer.as_mut_ptr().cast::<c_void>(),
            needed,
            &mut returned,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: on success `GetTokenInformation` wrote a `TOKEN_USER` whose first
    // field is a `SID_AND_ATTRIBUTES`; the buffer is at least that large and
    // correctly aligned because the system services aligned the allocation
    // request in `needed`. The SID pointer is owned by `buffer`, which outlives
    // the copy made below.
    let sid = unsafe { (*buffer.as_ptr().cast::<TokenUser>()).user.sid };
    sid_to_string(sid)
}

/// Convert a live `PSID` to its string form.
fn sid_to_string(sid: Psid) -> io::Result<String> {
    if sid.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the token carries no user SID",
        ));
    }
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` is a live SID owned by the caller's buffer; `text` is a live
    // out-pointer that the system allocates with `LocalAlloc`.
    let converted = unsafe { ConvertSidToStringSidW(sid, &mut text) };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = wide_ptr_to_string(text);
    // SAFETY: `text` was allocated by `ConvertSidToStringSidW`, which documents
    // `LocalFree` (not `free`) as its release.
    unsafe {
        LocalFree(text.cast::<c_void>());
    }
    result
}

/// Create one supervisor pipe instance whose DACL grants the current user only.
///
/// TA §57.3: the descriptor carries exactly one access-allowed ACE, full
/// control for `CURRENT_USER_SID`, with no inherited and no broad ACE, so no
/// other user's process and no AppContainer — including a `NirmanWorker.exe` —
/// can open it.
///
/// # Errors
///
/// Returns the fault that refused the descriptor, the session, or the pipe.
pub fn create_supervisor_pipe(
    pipe_name: &str,
    first_instance: bool,
) -> io::Result<NamedPipeServer> {
    let user_sid = current_user_sid()?;
    create_pipe(pipe_name, first_instance, &supervisor_sddl(&user_sid)?)
}

/// Create one worker pipe instance whose DACL grants the current user and, when
/// the lease declares one, exactly one per-lease AppContainer SID (TA §57.11).
///
/// A worker that is not confined to an AppContainer has no container SID to
/// name, and the DACL then carries the user ACE alone; it still refuses
/// `ALL APPLICATION PACKAGES`, so no peer container opens it.
///
/// # Errors
///
/// Returns the fault that refused the descriptor, the container SID, or the
/// pipe.
pub fn create_worker_pipe(
    pipe_path: &str,
    container_sid: Option<&str>,
    first_instance: bool,
) -> io::Result<NamedPipeServer> {
    let user_sid = current_user_sid()?;
    let sddl = match container_sid {
        Some(container_sid) => worker_sddl(&user_sid, container_sid)?,
        None => supervisor_sddl(&user_sid)?,
    };
    create_pipe(pipe_path, first_instance, &sddl)
}

/// Create a named pipe instance from an SDDL string.
///
/// The descriptor is built, applied through the `SECURITY_ATTRIBUTES` of
/// `CreateNamedPipeW`, and released before returning; the pipe keeps its own
/// copy.
fn create_pipe(pipe_name: &str, first_instance: bool, sddl: &str) -> io::Result<NamedPipeServer> {
    let sddl_wide = to_wide(sddl);
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    let mut descriptor_len = 0u32;
    // SAFETY: `sddl_wide` is a NUL-terminated UTF-16 buffer that outlives the
    // call; both out-pointers are live stack slots.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            &mut descriptor_len,
        )
    };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut attributes = SecurityAttributes {
        n_length: u32::try_from(std::mem::size_of::<SecurityAttributes>()).unwrap_or_default(),
        security_descriptor: descriptor,
        inherit_handle: 0,
    };
    let path = pipe_path(pipe_name);
    let created = {
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(first_instance)
            .reject_remote_clients(true);
        // SAFETY: `attributes` names a valid self-relative security descriptor
        // that `ConvertStringSecurityDescriptorToSecurityDescriptorW` produced
        // and that lives until after this call; the API copies what it needs.
        // `attributes` is a `SECURITY_ATTRIBUTES` with a correct `nLength`, as
        // the named-pipe constructor requires.
        unsafe {
            options.create_with_security_attributes_raw(
                &path,
                std::ptr::addr_of_mut!(attributes).cast::<c_void>(),
            )
        }
    };
    // SAFETY: `descriptor` was allocated by
    // `ConvertStringSecurityDescriptorToSecurityDescriptorW`, which documents
    // `LocalFree` as its release, and it is released exactly once on both the
    // success and the failure path.
    unsafe {
        LocalFree(descriptor);
    }
    created
}

/// The kernel namespace path of a pipe name.
///
/// A name that already carries the `\\.\pipe\` prefix is used as given, so the
/// caller keeps its own spelling.
#[must_use]
pub fn pipe_path(pipe_name: &str) -> String {
    if pipe_name.starts_with(r"\\.\pipe\") {
        pipe_name.to_owned()
    } else {
        format!(r"\\.\pipe\{pipe_name}")
    }
}

/// Observe the identity of the client an accepted pipe instance is connected
/// to (TA §57.3).
///
/// The observation is: the client process id, its session, its full image path,
/// and the string form of its token user SID. None of them is a decision; the
/// caller compares them with the installation's own identity.
///
/// # Errors
///
/// Returns the last Windows error when the client process id, the image name, or
/// the token user SID cannot be read — which is itself a refusal the caller
/// treats as an authentication failure.
pub fn peer_identity(server: &NamedPipeServer) -> io::Result<PeerIdentity> {
    use std::os::windows::io::AsRawHandle as _;
    let pipe = server.as_raw_handle().cast::<c_void>();

    let mut process_id = 0u32;
    // SAFETY: `pipe` is the live handle of `server`, borrowed for the call, and
    // `process_id` is a live out-pointer.
    let read = unsafe { GetNamedPipeClientProcessId(pipe, &mut process_id) };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    if process_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the pipe reports no client process",
        ));
    }

    let mut session_id = 0u32;
    // SAFETY: same arguments as `current_session_id`; `session_id` is live.
    if unsafe { ProcessIdToSessionId(process_id, &mut session_id) } == 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: opening a process by id is the documented query path; the handle
    // is closed on every path below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let image_path = process_image_path(process);
    let user_sid = process_user_sid(process);
    // SAFETY: `process` was opened above and is closed exactly once, here.
    unsafe {
        CloseHandle(process);
    }
    Ok(PeerIdentity {
        process_id,
        session_id,
        image_path: image_path?,
        user_sid: user_sid?,
    })
}

/// The full image path of an open process.
fn process_image_path(process: Handle) -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    let mut length = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: `buffer` is `length` writable UTF-16 units and `length` is a live
    // `u32`; flag 0 asks for the Win32 (not NT) path form.
    let read = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length) };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }
    let text = String::from_utf16_lossy(&buffer[..length as usize]);
    Ok(PathBuf::from(text))
}

/// The string form of an open process token's user SID.
fn process_user_sid(process: Handle) -> io::Result<String> {
    let mut token: Handle = std::ptr::null_mut();
    // SAFETY: `process` is a live handle borrowed for the call; `token` is a
    // live out-pointer, closed exactly once below.
    let opened = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) };
    if opened == 0 {
        return Err(io::Error::last_os_error());
    }
    let result = user_sid_of_token(token);
    // SAFETY: `token` was opened by `OpenProcessToken` above.
    unsafe {
        CloseHandle(token);
    }
    result
}

/// Read back the DACL a pipe instance actually carries, as SDDL.
///
/// This is the verification half of ADR-267 rule 3: a caller (and a test) can
/// confirm the descriptor Windows accepted, instead of trusting the string that
/// was requested. It observes and returns; it decides nothing.
///
/// # Errors
///
/// Returns the last Windows error when the security information or its string
/// form cannot be read.
pub fn pipe_dacl_sddl(server: &NamedPipeServer) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle as _;
    let pipe = server.as_raw_handle().cast::<c_void>();
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: `pipe` is a live handle; the five out-pointers are live stack
    // slots. Only the descriptor is read; owner, group, dacl, and sacl are
    // reported into throwaway slots because the API requires them.
    let status = unsafe {
        GetSecurityInfo(
            pipe,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let mut text: *mut u16 = std::ptr::null_mut();
    let mut length = 0u32;
    // SAFETY: `descriptor` is the self-relative descriptor `GetSecurityInfo`
    // allocated; `text` and `length` are live out-pointers.
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            &mut length,
        )
    };
    let result = if converted == 0 {
        Err(io::Error::last_os_error())
    } else {
        wide_ptr_to_string(text)
    };
    if !text.is_null() {
        // SAFETY: `text` was allocated by
        // `ConvertSecurityDescriptorToStringSecurityDescriptorW`, which
        // documents `LocalFree` as its release.
        unsafe {
            LocalFree(text.cast::<c_void>());
        }
    }
    // SAFETY: `descriptor` was allocated by `GetSecurityInfo`, which documents
    // `LocalFree` as its release.
    unsafe {
        LocalFree(descriptor);
    }
    result
}

// --- String helpers -------------------------------------------------------

/// A NUL-terminated UTF-16 copy of `text`.
fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A Rust string from a NUL-terminated UTF-16 pointer the system allocated.
fn wide_ptr_to_string(pointer: *const u16) -> io::Result<String> {
    if pointer.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the system returned no string",
        ));
    }
    let mut length = 0usize;
    // SAFETY: `pointer` is NUL-terminated by contract of both callers, so the
    // scan stops inside the allocation.
    while unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the first `length` units were just read and are non-NUL.
    let slice = unsafe { std::slice::from_raw_parts(pointer, length) };
    Ok(String::from_utf16_lossy(slice))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_formed_sid_is_recognised_and_a_malformed_one_is_not() {
        for good in ["S-1-5-21-1-2-3-1001", "S-1-5-18", "S-1-15-2-1"] {
            assert!(is_sid_string(good), "{good}");
        }
        for bad in [
            "",
            "S-",
            "S-1-",
            "S-1-5-21-abc",
            "1-5-21",
            "S-1-5-21-1)",
            "S-1-5-21-1)(A;;GA;;;WD",
            "Administrator",
        ] {
            assert!(!is_sid_string(bad), "{bad}");
        }
    }

    #[test]
    fn the_supervisor_dacl_is_exactly_one_user_ace() {
        let sddl = supervisor_sddl("S-1-5-21-1-2-3-1001").expect("sddl");
        assert_eq!(sddl, "D:P(A;;GA;;;S-1-5-21-1-2-3-1001)");
        assert_eq!(sddl.matches("(A;;").count(), 1, "one access-allowed ACE");
        assert!(!names_sid(&sddl, ALL_APPLICATION_PACKAGES_SID));
        assert!(sddl.starts_with("D:P"), "the DACL is protected");
    }

    #[test]
    fn the_worker_dacl_is_exactly_the_user_and_one_container_ace() {
        let container = "S-1-15-2-1860-3060-4100-2245-2696-310-1745-3060";
        let sddl = worker_sddl("S-1-5-21-1-2-3-1001", container).expect("sddl");
        assert_eq!(
            sddl,
            format!("D:P(A;;GA;;;S-1-5-21-1-2-3-1001)(A;;FRFW;;;{container})")
        );
        assert_eq!(sddl.matches("(A;;").count(), 2, "two access-allowed ACEs");
        assert!(!names_sid(&sddl, ALL_APPLICATION_PACKAGES_SID));
        assert!(names_sid(&sddl, "S-1-5-21-1-2-3-1001"));
        assert!(names_sid(&sddl, container));
    }

    /// Whether an SDDL names exactly `sid` in an ACE. A containment test on the
    /// bare SID would match a longer SID that starts with it, which is why every
    /// `ALL APPLICATION PACKAGES` assertion in this module uses this.
    fn names_sid(sddl: &str, sid: &str) -> bool {
        sddl.contains(&format!(";;;{sid})"))
    }

    #[test]
    fn a_container_sid_that_is_not_a_per_lease_appcontainer_is_refused() {
        // The SID that would reopen the pipe to every peer container.
        assert!(validate_container_sid(ALL_APPLICATION_PACKAGES_SID).is_err());
        // A user SID is not an AppContainer SID.
        assert!(validate_container_sid("S-1-5-21-1-2-3-1001").is_err());
        assert!(validate_container_sid("S-1-15-2-").is_err());
        assert!(validate_container_sid("").is_err());
        // An injected ACE cannot ride along inside the container SID slot.
        assert!(worker_sddl("S-1-5-21-1-2-3-1001", "S-1-15-2-1)(A;;GA;;;WD").is_err());
        assert!(worker_sddl("S-1-5-21-1-2-3-1001", "S-1-15-2-77").is_ok());
    }

    #[test]
    fn a_pipe_name_is_normalised_once() {
        assert_eq!(
            pipe_path("nirman-supervisor"),
            r"\\.\pipe\nirman-supervisor"
        );
        assert_eq!(
            pipe_path(r"\\.\pipe\nirman-supervisor"),
            r"\\.\pipe\nirman-supervisor"
        );
    }

    #[test]
    fn the_session_and_user_are_read_from_the_running_process() {
        let session = current_session_id().expect("session");
        let user = current_user_sid().expect("user sid");
        assert!(is_sid_string(&user), "{user}");
        // The session is stable for this process.
        assert_eq!(current_session_id().expect("session again"), session);
    }

    /// The real Win32 path, exercised end to end in-process: create a
    /// supervisor pipe, read back the DACL Windows accepted, connect a client
    /// from this process, and observe the peer identity the kernel reports.
    #[tokio::test]
    async fn the_real_pipe_carries_one_ace_and_reports_its_peer() {
        let name = format!(
            r"nirman-win32-pipe-test-{}-{}",
            std::process::id(),
            current_session_id().expect("session")
        );
        let server = create_supervisor_pipe(&name, true).expect("pipe created");
        let dacl = pipe_dacl_sddl(&server).expect("dacl read back");
        let user = current_user_sid().expect("user sid");
        assert!(names_sid(&dacl, &user), "the DACL grants this user: {dacl}");
        assert!(
            !names_sid(&dacl, ALL_APPLICATION_PACKAGES_SID),
            "no ALL APPLICATION PACKAGES ACE: {dacl}"
        );
        assert_eq!(
            dacl.matches("(A;;").count(),
            1,
            "exactly one access-allowed ACE: {dacl}"
        );

        // A second instance of the same name is admitted only when the caller
        // does not claim the first instance.
        assert!(create_supervisor_pipe(&name, true).is_err());

        // `ClientOptions::open` blocks until a server instance accepts, so the
        // client runs on its own OS thread: the accept below must not wait for
        // the connect it is admitting.
        let path = pipe_path(&name);
        let connecting = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("client runtime");
            let client = runtime.block_on(async move {
                tokio::net::windows::named_pipe::ClientOptions::new()
                    .open(&path)
                    .expect("client connects")
            });
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(client);
        });
        tokio::time::timeout(std::time::Duration::from_secs(5), server.connect())
            .await
            .expect("the accept completes")
            .expect("accepted");

        let peer = peer_identity(&server).expect("peer identity");
        assert_eq!(peer.process_id, std::process::id(), "this process");
        assert_eq!(peer.session_id, current_session_id().expect("session"));
        assert_eq!(peer.user_sid, user, "the same user token");
        let image = std::env::current_exe().expect("current exe");
        assert_eq!(
            peer.image_path.file_name(),
            image.file_name(),
            "the image is this test harness"
        );
        connecting.join().expect("client thread");
    }

    /// The worker pipe's second ACE is accepted by the kernel when a per-lease
    /// AppContainer SID is named.
    #[tokio::test]
    async fn a_worker_pipe_carries_the_user_and_container_aces() {
        let name = format!(
            r"nirman-win32-pipe-worker-test-{}-{}",
            std::process::id(),
            current_session_id().expect("session")
        );
        let container = "S-1-15-2-1860-3060-4100-2245-2696-310-1745-3060";
        let server = create_worker_pipe(&name, Some(container), true).expect("pipe created");
        let dacl = pipe_dacl_sddl(&server).expect("dacl read back");
        assert_eq!(
            dacl.matches("(A;;").count(),
            2,
            "two access-allowed ACEs: {dacl}"
        );
        assert!(
            names_sid(&dacl, container),
            "the container ACE is present: {dacl}"
        );
        assert!(
            !names_sid(&dacl, ALL_APPLICATION_PACKAGES_SID),
            "no ALL APPLICATION PACKAGES ACE: {dacl}"
        );
        drop(server);

        let without = format!("{name}-none");
        let server = create_worker_pipe(&without, None, true).expect("pipe created");
        let dacl = pipe_dacl_sddl(&server).expect("dacl read back");
        assert_eq!(
            dacl.matches("(A;;").count(),
            1,
            "without a container the user ACE alone: {dacl}"
        );
    }

    #[test]
    fn sandbox_job_enforces_profile_limits_on_windows() {
        let job = SandboxJob::create(SandboxProfile::RestrictedProcess).expect("job");
        let limits = job.query_limits().expect("query");
        assert!(limits.kill_on_job_close);
        assert_eq!(limits.active_process_limit, Some(16));
        assert_eq!(limits.process_memory_limit, Some(2 * 1024 * 1024 * 1024));

        let strict = SandboxJob::create(SandboxProfile::HighRiskRestrictedProcess).expect("strict");
        let strict_limits = strict.query_limits().expect("query strict");
        assert!(strict_limits.kill_on_job_close);
        assert_eq!(strict_limits.active_process_limit, Some(4));
        assert!(strict_limits.process_memory_limit == Some(512 * 1024 * 1024));
    }

    #[test]
    fn conpty_spawns_resizes_and_captures_output() {
        let (pty, mut output) = ConPtySession::spawn(
            "cmd.exe",
            &["/Q", "/K"],
            100,
            30,
            None,
            SandboxProfile::RestrictedProcess,
        )
        .expect("conpty spawn");
        pty.resize(120, 40).expect("resize");
        pty.write_input(b"echo NIRMAN_CONPTY_OK\r\n")
            .expect("write");

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            while let Ok(n) = output.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
            }
        });

        let mut collected = String::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if let Ok(chunk) = rx.recv_timeout(std::time::Duration::from_millis(100)) {
                collected.push_str(&chunk);
                if collected.contains("NIRMAN_CONPTY_OK") {
                    break;
                }
            }
        }
        pty.close_and_wait();
        assert!(collected.contains("NIRMAN_CONPTY_OK"), "got: {collected:?}");
    }

    #[test]
    fn worker_container_sids_are_stable_per_lease_and_valid_for_the_worker_dacl() {
        let first = derive_worker_container_sid("lease-1");
        assert_eq!(first, derive_worker_container_sid("lease-1"));
        assert_ne!(first, derive_worker_container_sid("lease-2"));
        assert!(first.starts_with("S-1-15-2-"), "{first}");
        assert!(validate_container_sid(&first).is_ok(), "{first}");
        assert!(
            worker_sddl("S-1-5-21-1-2-3-1001", &first).is_ok(),
            "the derived SID is admitted as the second ACE of the worker DACL"
        );
    }

    #[test]
    fn a_restricted_worker_token_is_created_for_a_lease_container_sid() {
        let container_sid = derive_worker_container_sid("lease-restricted-token");
        let token = create_restricted_worker_token(Some(&container_sid))
            .expect("a restricted token can be derived from the supervisor token");
        assert!(!token.raw().is_null());
    }

    #[test]
    fn a_restricted_worker_token_is_refused_for_a_malformed_container_sid() {
        assert!(create_restricted_worker_token(Some("S-1-5-21-1-2-3-1001")).is_err());
    }

    #[test]
    fn a_process_spawned_suspended_under_the_restricted_token_runs_and_exits() {
        let container_sid = derive_worker_container_sid("lease-restricted-spawn");
        let child = spawn_restricted_worker(
            Path::new(r"C:\Windows\System32\cmd.exe"),
            &["/c", "exit 7"],
            Some(&container_sid),
        )
        .expect("the restricted token can start a system process");
        let job = SandboxJob::create(SandboxProfile::RestrictedProcess)
            .expect("the sandbox job is created");
        job.assign_pid(child.process_id())
            .and_then(|()| child.resume())
            .expect("the suspended child is assigned to the job and resumed");
        assert_eq!(
            child.wait(),
            Some(7),
            "the child runs under the restricted token and reports its exit code"
        );
    }
}

// --- Windows Job Object & ConPTY (TA §57.7, BS §26.5) ---------------------

const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
const JOB_OBJECT_LIMIT_PROCESS_TIME: u32 = 0x0000_0002;
const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
const JOB_OBJECT_LIMIT_JOB_MEMORY: u32 = 0x0000_0200;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;

#[repr(C)]
#[derive(Clone, Copy)]
struct Coord {
    x: i16,
    y: i16,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    std_input: Handle,
    std_output: Handle,
    std_error: Handle,
}

#[repr(C)]
struct StartupInfoExW {
    startup_info: StartupInfoW,
    attribute_list: *mut c_void,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

/// Kernel-enforced limits read back from a [`SandboxJob`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobLimits {
    /// Whether closing the last handle terminates all processes in the job.
    pub kill_on_job_close: bool,
    /// Maximum concurrent processes in the job, if capped.
    pub active_process_limit: Option<u32>,
    /// Per-process memory cap in bytes, if capped.
    pub process_memory_limit: Option<usize>,
    /// Job-wide memory cap in bytes, if capped.
    pub job_memory_limit: Option<usize>,
}

/// An OS-enforced Windows Job Object for sandboxed tool and terminal processes.
pub struct SandboxJob {
    handle: Handle,
}

unsafe impl Send for SandboxJob {}
unsafe impl Sync for SandboxJob {}

impl SandboxJob {
    /// Create a Windows Job Object configured for `profile`.
    pub fn create(profile: SandboxProfile) -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self { handle };
        let mut info = JobObjectExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        match profile {
            SandboxProfile::TrustedLocal => {}
            SandboxProfile::RestrictedProcess => {
                info.basic_limit_information.limit_flags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                    | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                    | JOB_OBJECT_LIMIT_JOB_MEMORY
                    | JOB_OBJECT_LIMIT_PROCESS_TIME;
                info.basic_limit_information.active_process_limit = 16;
                info.basic_limit_information.per_process_user_time_limit = 300 * 10_000_000;
                info.process_memory_limit = 2 * 1024 * 1024 * 1024;
                info.job_memory_limit = 4 * 1024 * 1024 * 1024;
            }
            SandboxProfile::HighRiskRestrictedProcess
            | SandboxProfile::DisposableIsolated
            | SandboxProfile::ReviewOnly => {
                info.basic_limit_information.limit_flags |= JOB_OBJECT_LIMIT_ACTIVE_PROCESS
                    | JOB_OBJECT_LIMIT_PROCESS_MEMORY
                    | JOB_OBJECT_LIMIT_JOB_MEMORY
                    | JOB_OBJECT_LIMIT_PROCESS_TIME;
                info.basic_limit_information.active_process_limit = 4;
                info.basic_limit_information.per_process_user_time_limit = 60 * 10_000_000;
                info.process_memory_limit = 512 * 1024 * 1024;
                info.job_memory_limit = 1024 * 1024 * 1024;
            }
        }

        let ok = unsafe {
            SetInformationJobObject(
                job.handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&raw const info).cast::<c_void>(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Assign an existing process id to this Job Object.
    pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
        let proc_handle = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if proc_handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let assigned = unsafe { AssignProcessToJobObject(self.handle, proc_handle) };
        let err = if assigned == 0 {
            Some(io::Error::last_os_error())
        } else {
            None
        };
        unsafe {
            CloseHandle(proc_handle);
        }
        if let Some(error) = err {
            return Err(error);
        }
        Ok(())
    }

    /// Query the active limits back from the Windows kernel.
    pub fn query_limits(&self) -> io::Result<JobLimits> {
        let mut info = JobObjectExtendedLimitInformation::default();
        let mut returned = 0u32;
        let ok = unsafe {
            QueryInformationJobObject(
                self.handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&raw mut info).cast::<c_void>(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
                &raw mut returned,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let flags = info.basic_limit_information.limit_flags;
        Ok(JobLimits {
            kill_on_job_close: (flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) != 0,
            active_process_limit: ((flags & JOB_OBJECT_LIMIT_ACTIVE_PROCESS) != 0)
                .then_some(info.basic_limit_information.active_process_limit),
            process_memory_limit: ((flags & JOB_OBJECT_LIMIT_PROCESS_MEMORY) != 0)
                .then_some(info.process_memory_limit),
            job_memory_limit: ((flags & JOB_OBJECT_LIMIT_JOB_MEMORY) != 0)
                .then_some(info.job_memory_limit),
        })
    }

    /// Terminate every process in the job.
    pub fn terminate(&self, exit_code: u32) -> io::Result<()> {
        let ok = unsafe { TerminateJobObject(self.handle, exit_code) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for SandboxJob {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// A Windows ConPTY pseudo-console session bound to a [`SandboxJob`].
pub struct ConPtySession {
    hpc: std::sync::atomic::AtomicPtr<c_void>,
    input_write: std::sync::atomic::AtomicPtr<c_void>,
    process_handle: std::sync::atomic::AtomicPtr<c_void>,
    process_id: u32,
    job: SandboxJob,
}

unsafe impl Send for ConPtySession {}
unsafe impl Sync for ConPtySession {}

impl ConPtySession {
    /// Spawn `program` with `args` inside a Windows ConPTY and attach it to a
    /// [`SandboxJob`] for `profile`. Returns the session and the readable
    /// output pipe `File`.
    pub fn spawn(
        program: &str,
        args: &[&str],
        columns: u32,
        rows: u32,
        cwd: Option<&Path>,
        profile: SandboxProfile,
    ) -> io::Result<(Self, std::fs::File)> {
        let mut in_read: Handle = std::ptr::null_mut();
        let mut in_write: Handle = std::ptr::null_mut();
        let mut out_read: Handle = std::ptr::null_mut();
        let mut out_write: Handle = std::ptr::null_mut();

        if unsafe { CreatePipe(&raw mut in_read, &raw mut in_write, std::ptr::null_mut(), 0) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if unsafe {
            CreatePipe(
                &raw mut out_read,
                &raw mut out_write,
                std::ptr::null_mut(),
                0,
            )
        } == 0
        {
            let err = io::Error::last_os_error();
            unsafe {
                CloseHandle(in_read);
                CloseHandle(in_write);
            }
            return Err(err);
        }

        let size = Coord {
            x: columns.clamp(20, 400) as i16,
            y: rows.clamp(5, 200) as i16,
        };
        let mut hpc: Handle = std::ptr::null_mut();
        let hr = unsafe { CreatePseudoConsole(size, in_read, out_write, 0, &raw mut hpc) };
        unsafe {
            CloseHandle(in_read);
            CloseHandle(out_write);
        }
        if hr != 0 {
            unsafe {
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(io::Error::from_raw_os_error(hr));
        }

        let mut attr_size: usize = 0;
        unsafe {
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &raw mut attr_size);
        }
        let mut attr_buf = vec![0u8; attr_size.max(64)];
        let attr_ptr = attr_buf.as_mut_ptr().cast::<c_void>();
        if unsafe { InitializeProcThreadAttributeList(attr_ptr, 1, 0, &raw mut attr_size) } == 0 {
            let err = io::Error::last_os_error();
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(err);
        }
        if unsafe {
            UpdateProcThreadAttribute(
                attr_ptr,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                hpc,
                std::mem::size_of::<Handle>(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } == 0
        {
            let err = io::Error::last_os_error();
            unsafe {
                DeleteProcThreadAttributeList(attr_ptr);
                ClosePseudoConsole(hpc);
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(err);
        }

        let mut cmd_line = build_command_line(program, args);
        let cwd_wide: Option<Vec<u16>> = cwd.map(|p| {
            p.as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect()
        });
        let si = StartupInfoExW {
            startup_info: StartupInfoW {
                cb: std::mem::size_of::<StartupInfoExW>() as u32,
                reserved: std::ptr::null_mut(),
                desktop: std::ptr::null_mut(),
                title: std::ptr::null_mut(),
                x: 0,
                y: 0,
                x_size: 0,
                y_size: 0,
                x_count_chars: 0,
                y_count_chars: 0,
                fill_attribute: 0,
                flags: 0x0000_0100,
                show_window: 0,
                cb_reserved2: 0,
                lp_reserved2: std::ptr::null_mut(),
                std_input: std::ptr::null_mut(),
                std_output: std::ptr::null_mut(),
                std_error: std::ptr::null_mut(),
            },
            attribute_list: attr_ptr,
        };
        let mut pi = ProcessInformation {
            process: std::ptr::null_mut(),
            thread: std::ptr::null_mut(),
            process_id: 0,
            thread_id: 0,
        };
        let created = unsafe {
            CreateProcessW(
                std::ptr::null(),
                cmd_line.as_mut_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED,
                std::ptr::null(),
                cwd_wide.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
                &raw const si,
                &raw mut pi,
            )
        };
        unsafe {
            DeleteProcThreadAttributeList(attr_ptr);
        }
        if created == 0 {
            let err = io::Error::last_os_error();
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(in_write);
                CloseHandle(out_read);
            }
            return Err(err);
        }

        // The child starts suspended, so it cannot run a single instruction
        // before it is assigned to its SandboxJob; only then is its initial
        // thread resumed.
        let job = SandboxJob::create(profile)?;
        let assigned = job.assign_pid(pi.process_id);
        let resumed = assigned
            .as_ref()
            .map_err(|error| io::Error::new(error.kind(), error.to_string()))
            .and_then(|()| {
                if unsafe { ResumeThread(pi.thread) } == u32::MAX {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        unsafe {
            CloseHandle(pi.thread);
        }
        if let Err(err) = resumed {
            unsafe {
                ClosePseudoConsole(hpc);
                CloseHandle(in_write);
                CloseHandle(out_read);
                CloseHandle(pi.process);
            }
            return Err(err);
        }

        let output_file = unsafe { std::fs::File::from_raw_handle(out_read as RawHandle) };
        Ok((
            Self {
                hpc: std::sync::atomic::AtomicPtr::new(hpc),
                input_write: std::sync::atomic::AtomicPtr::new(in_write),
                process_handle: std::sync::atomic::AtomicPtr::new(pi.process),
                process_id: pi.process_id,
                job,
            },
            output_file,
        ))
    }

    /// The OS process id of the child inside the ConPTY.
    #[must_use]
    pub fn process_id(&self) -> u32 {
        self.process_id
    }

    /// Write raw bytes into the ConPTY input pipe.
    pub fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
        let handle = self.input_write.load(std::sync::atomic::Ordering::Acquire);
        if handle.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ConPTY input pipe is closed",
            ));
        }
        let mut written = 0u32;
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &raw mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Resize the ConPTY console surface.
    pub fn resize(&self, columns: u32, rows: u32) -> io::Result<()> {
        let hpc = self.hpc.load(std::sync::atomic::Ordering::Acquire);
        if hpc.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "ConPTY is closed",
            ));
        }
        let size = Coord {
            x: columns.clamp(20, 400) as i16,
            y: rows.clamp(5, 200) as i16,
        };
        let hr = unsafe { ResizePseudoConsole(hpc, size) };
        if hr != 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        Ok(())
    }

    /// Terminate the sandboxed job, close the ConPTY, and wait for the child.
    pub fn close_and_wait(&self) {
        let _ = self.job.terminate(1);
        let hpc = self
            .hpc
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !hpc.is_null() {
            unsafe {
                ClosePseudoConsole(hpc);
            }
        }
        let proc_handle = self
            .process_handle
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !proc_handle.is_null() {
            unsafe {
                WaitForSingleObject(proc_handle, 5_000);
                CloseHandle(proc_handle);
            }
        }
        let input_handle = self
            .input_write
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !input_handle.is_null() {
            unsafe {
                CloseHandle(input_handle);
            }
        }
    }
}

impl Drop for ConPtySession {
    fn drop(&mut self) {
        let hpc = self
            .hpc
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !hpc.is_null() {
            unsafe {
                ClosePseudoConsole(hpc);
            }
        }
        let input_handle = self
            .input_write
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !input_handle.is_null() {
            unsafe {
                CloseHandle(input_handle);
            }
        }
        let proc_handle = self
            .process_handle
            .swap(std::ptr::null_mut(), std::sync::atomic::Ordering::AcqRel);
        if !proc_handle.is_null() {
            unsafe {
                CloseHandle(proc_handle);
            }
        }
    }
}

// --- Restricted worker token & suspended spawn (TA §3.5, §57.11, ADR-267) --

/// A restricted primary token derived from the supervisor's own token.
///
/// Every privilege is dropped (`DISABLE_MAX_PRIVILEGE`), and the second access
/// check is limited to the user's own SID, `BUILTIN\Users`, and
/// `NT AUTHORITY\RESTRICTED`: the worker can still load its image, system
/// libraries, use the desktop, and open its pipe through the user ACE of the
/// worker DACL, but nothing granted only via broad groups (Authenticated
/// Users, Everyone, Administrators) is reachable.
///
/// The per-lease container SID cannot enter the restricting list: the system
/// refuses AppContainer SIDs (`S-1-15-2-…`) there with `ERROR_INVALID_PARAMETER`,
/// so the container ACE of the two-ACE pipe DACL stays a defense-in-depth
/// grant for a future AppContainer launch and the user ACE carries the worker.
pub struct RestrictedWorkerToken {
    handle: Handle,
}

impl RestrictedWorkerToken {
    fn raw(&self) -> Handle {
        self.handle
    }
}

impl Drop for RestrictedWorkerToken {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

fn convert_string_sid(text: &str) -> io::Result<Psid> {
    let wide = to_wide(text);
    let mut sid: Psid = std::ptr::null_mut();
    let ok = unsafe { ConvertStringSidToSidW(wide.as_ptr(), &mut sid) };
    if ok == 0 || sid.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("cannot convert the SID text {text:?}"),
        ));
    }
    Ok(sid)
}

/// Build the restricted token a worker is started under.
///
/// The restricting SID list is the current user's own SID, `BUILTIN\Users`, and
/// `NT AUTHORITY\RESTRICTED`: the user SID lets the worker open its pipe
/// through the user ACE of the worker DACL (TA §57.11), `BUILTIN\Users` lets
/// the child load its image and system libraries, and `NT AUTHORITY\RESTRICTED`
/// lets it use the inherited desktop. When a per-lease container SID is named
/// it is validated for format only — the system rejects AppContainer SIDs in a
/// restricted token's restricting list.
pub fn create_restricted_worker_token(
    container_sid: Option<&str>,
) -> io::Result<RestrictedWorkerToken> {
    if let Some(sid) = container_sid {
        validate_container_sid(sid)?;
    }
    let mut base: Handle = std::ptr::null_mut();
    let access = TOKEN_DUPLICATE
        | TOKEN_QUERY
        | TOKEN_ASSIGN_PRIMARY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_GROUPS;
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut base) };
    if opened == 0 || base.is_null() {
        return Err(io::Error::last_os_error());
    }
    let result = restricted_token_from(base);
    unsafe {
        CloseHandle(base);
    }
    result
}

fn restricted_token_from(base: Handle) -> io::Result<RestrictedWorkerToken> {
    let user_sid = user_sid_of_token(base)?;
    let mut converted: Vec<Psid> = Vec::new();
    let mut entries: Vec<SidAndAttributes> = Vec::new();
    let sid_texts: [&str; 3] = [user_sid.as_str(), BUILTIN_USERS_SID, RESTRICTED_CODE_SID];
    for text in &sid_texts {
        match convert_string_sid(text) {
            Ok(sid) => {
                converted.push(sid);
                entries.push(SidAndAttributes { sid, attributes: 0 });
            }
            Err(error) => {
                free_sids(&converted);
                return Err(error);
            }
        }
    }
    let mut new_token: Handle = std::ptr::null_mut();
    let ok = unsafe {
        CreateRestrictedToken(
            base,
            DISABLE_MAX_PRIVILEGE,
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            entries.len() as u32,
            if entries.is_empty() {
                std::ptr::null_mut()
            } else {
                entries.as_mut_ptr()
            },
            &mut new_token,
        )
    };
    let error = (ok == 0).then(io::Error::last_os_error);
    free_sids(&converted);
    if let Some(error) = error {
        return Err(error);
    }
    if new_token.is_null() {
        return Err(io::Error::other("the system returned no restricted token"));
    }
    Ok(RestrictedWorkerToken { handle: new_token })
}

fn free_sids(sids: &[Psid]) {
    for &sid in sids {
        unsafe {
            LocalFree(sid);
        }
    }
}

/// A worker process started suspended under a restricted token, with standard
/// input wired to a pipe the caller writes the launch token into.
///
/// The caller assigns [`Self::process_id`] to its [`SandboxJob`] and only then
/// calls [`Self::resume`], so the process never executes an instruction outside
/// the job (TA §57.11).
pub struct WorkerChild {
    process_id: u32,
    process: Handle,
    thread: Handle,
    stdin_write: Handle,
}

impl WorkerChild {
    /// The OS process id of the suspended child.
    pub fn process_id(&self) -> u32 {
        self.process_id
    }

    /// Resume the child's initial thread once the child is inside its job.
    pub fn resume(&self) -> io::Result<()> {
        let previous = unsafe { ResumeThread(self.thread) };
        if previous == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Write bytes to the child's standard input.
    pub fn write_stdin(&self, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let mut file = std::mem::ManuallyDrop::new(unsafe {
            std::fs::File::from_raw_handle(self.stdin_write as RawHandle)
        });
        file.write_all(bytes)?;
        file.flush()
    }

    /// Wait for the child to exit and return its exit code.
    pub fn wait(&self) -> Option<i32> {
        let waited = unsafe { WaitForSingleObject(self.process, WAIT_INFINITE) };
        if waited != 0 {
            return None;
        }
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(self.process, &mut code) } == 0 {
            return None;
        }
        Some(code as i32)
    }

    /// Terminate the child, wait for it, and return its exit code.
    pub fn kill_and_wait(&self) -> Option<i32> {
        unsafe {
            TerminateProcess(self.process, 1);
        }
        self.wait()
    }
}

impl Drop for WorkerChild {
    fn drop(&mut self) {
        unsafe {
            if !self.stdin_write.is_null() {
                CloseHandle(self.stdin_write);
            }
            if !self.thread.is_null() {
                CloseHandle(self.thread);
            }
            if !self.process.is_null() {
                CloseHandle(self.process);
            }
        }
    }
}

/// Spawn `executable` suspended under a restricted token with a cleared
/// environment (ADR-222: the worker holds no credential or unrelated variable)
/// and a piped standard input for the launch token.
///
/// Only `SYSTEMROOT`, `TEMP`, and `TMP` of the supervisor's environment are
/// copied into the child; no argument or variable of the supervisor leaks.
pub fn spawn_restricted_worker(
    executable: &Path,
    args: &[&str],
    container_sid: Option<&str>,
) -> io::Result<WorkerChild> {
    let token = create_restricted_worker_token(container_sid)?;
    let mut in_read: Handle = std::ptr::null_mut();
    let mut in_write: Handle = std::ptr::null_mut();
    let mut attributes = SecurityAttributes {
        n_length: std::mem::size_of::<SecurityAttributes>() as u32,
        security_descriptor: std::ptr::null_mut(),
        inherit_handle: 1,
    };
    let piped = unsafe { CreatePipe(&mut in_read, &mut in_write, &mut attributes, 0) };
    if piped == 0 || in_read.is_null() || in_write.is_null() {
        return Err(io::Error::last_os_error());
    }
    let application = executable.to_string_lossy().into_owned();
    let application_wide = to_wide(&application);
    let mut command_line = build_command_line(&application, args);
    let system_root = std::env::var_os("SYSTEMROOT")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| r"C:\Windows".to_owned());
    // The working directory must be one the restricted token can open: the
    // supervisor's own directory is under the user profile, where the second
    // access check (user SID, Users, Restricted) has no grant, and the child
    // would die at startup with STATUS_ACCESS_DENIED.
    let working_directory = to_wide(&format!("{system_root}\\System32"));
    let mut environment: Vec<u16> = Vec::new();
    for (name, value) in [
        ("SYSTEMROOT", system_root.clone()),
        (
            "TEMP",
            std::env::var_os("TEMP")
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        (
            "TMP",
            std::env::var_os("TMP")
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    ] {
        let entry = format!("{name}={value}");
        environment.extend(entry.encode_utf16());
        environment.push(0);
    }
    environment.push(0);
    let startup = StartupInfoW {
        cb: std::mem::size_of::<StartupInfoW>() as u32,
        reserved: std::ptr::null_mut(),
        desktop: std::ptr::null_mut(),
        title: std::ptr::null_mut(),
        x: 0,
        y: 0,
        x_size: 0,
        y_size: 0,
        x_count_chars: 0,
        y_count_chars: 0,
        fill_attribute: 0,
        flags: STARTF_USESTDHANDLES,
        show_window: 0,
        cb_reserved2: 0,
        lp_reserved2: std::ptr::null_mut(),
        std_input: in_read,
        std_output: std::ptr::null_mut(),
        std_error: std::ptr::null_mut(),
    };
    let mut process_info = ProcessInformation {
        process: std::ptr::null_mut(),
        thread: std::ptr::null_mut(),
        process_id: 0,
        thread_id: 0,
    };
    let created = unsafe {
        CreateProcessAsUserW(
            token.raw(),
            application_wide.as_ptr(),
            command_line.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast::<c_void>(),
            working_directory.as_ptr(),
            &startup,
            &mut process_info,
        )
    };
    let error = io::Error::last_os_error();
    unsafe {
        CloseHandle(in_read);
    }
    if created == 0 || process_info.process.is_null() || process_info.thread.is_null() {
        unsafe {
            CloseHandle(in_write);
        }
        return Err(error);
    }
    Ok(WorkerChild {
        process_id: process_info.process_id,
        process: process_info.process,
        thread: process_info.thread,
        stdin_write: in_write,
    })
}

fn build_command_line(program: &str, args: &[&str]) -> Vec<u16> {
    let mut parts = Vec::with_capacity(1 + args.len());
    parts.push(quote_win_arg(program));
    for arg in args {
        parts.push(quote_win_arg(arg));
    }
    parts
        .join(" ")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from('"');
    for ch in arg.chars() {
        if ch == '"' {
            out.push_str("\\\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}
