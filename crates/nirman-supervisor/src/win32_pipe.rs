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
use std::path::PathBuf;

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
}
