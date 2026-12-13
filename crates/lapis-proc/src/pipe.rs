//! A named pipe that only the current user and SYSTEM can open. Windows' default access
//! list lets other users of the computer read it.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, GetAce, GetTokenInformation,
    PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// `ACCESS_ALLOWED_ACE_TYPE`.
const ALLOW: u8 = 0;

/// Memory the system allocated for the caller to free.
struct Local(*mut c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: allocated by the system with `LocalAlloc`, owned here and freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// Makes an instance of the pipe `path`, with `options`, that only the current user and
/// SYSTEM can open and that no child process inherits. Call inside a tokio runtime. Windows
/// takes the access list from the first instance of a name.
pub fn create_user_pipe(options: &ServerOptions, path: &str) -> io::Result<NamedPipeServer> {
    let sddl = format!("D:P(A;;GA;;;{})(A;;GA;;;SY)", current_user()?);
    let sddl: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: `sddl` ends in a NUL, `descriptor` is a local that receives the pointer, and
    // the size may be left out.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let descriptor = Local(descriptor);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: a valid `SECURITY_ATTRIBUTES` whose descriptor both outlive the call.
    unsafe {
        options.create_with_security_attributes_raw(path, (&raw mut attributes).cast::<c_void>())
    }
}

/// Who the access list of the pipe behind `handle` lets in, as `S-1-...` SIDs. A list that
/// is missing, or does more than allow, is an error.
pub fn pipe_trustees(handle: BorrowedHandle<'_>) -> io::Result<Vec<String>> {
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut descriptor = ptr::null_mut();
    // SAFETY: the handle is open while borrowed; only the DACL and the descriptor that
    // holds it are asked for, into two locals.
    let status = unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut dacl,
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _descriptor = Local(descriptor);
    if dacl.is_null() {
        return Err(io::Error::other("the pipe lets everyone in"));
    }
    // SAFETY: not null, and it lies in the descriptor, which is still held.
    let count = unsafe { (*dacl).AceCount };
    (0..u32::from(count))
        .map(|index| {
            let mut ace = ptr::null_mut();
            // SAFETY: a valid ACL, and `ace` receives a pointer into it.
            if unsafe { GetAce(dacl, index, &mut ace) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: every ACE starts with its header.
            if unsafe { (*ace.cast::<ACE_HEADER>()).AceType } != ALLOW {
                return Err(io::Error::other("the pipe's list does more than allow"));
            }
            let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
            // SAFETY: an allowing ACE holds its SID from `SidStart` on, and the descriptor
            // that holds it outlives the call.
            unsafe { sid_string((&raw mut (*ace).SidStart).cast()) }
        })
        .collect()
}

/// The SID of the user this process runs as.
fn current_user() -> io::Result<String> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: the process pseudo-handle needs no closing, and `token` receives a new handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new, valid handle that nothing else owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // Aligned for `TOKEN_USER`, and well over its size with the longest SID (68 bytes).
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the handle may query, and the buffer is as long as it is said to be.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call filled the aligned buffer with a `TOKEN_USER`, whose SID points into
    // the buffer, which outlives its use.
    unsafe { sid_string((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
}

/// # Safety
/// `sid` must point to a valid SID.
unsafe fn sid_string(sid: PSID) -> io::Result<String> {
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: the caller vouches for `sid`, and `text` receives the string.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _text = Local(text.cast());
    let mut length = 0;
    // SAFETY: the string ends in a NUL, and nothing past it is read.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` units before the NUL, held until `_text` is dropped.
    let units = unsafe { std::slice::from_raw_parts(text, length) };
    Ok(String::from_utf16_lossy(units))
}

#[cfg(test)]
#[path = "pipe_tests.rs"]
mod tests;
