use std::os::windows::io::{AsHandle, AsRawHandle};

use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};

use super::*;

const SYSTEM: &str = "S-1-5-18";

#[tokio::test]
async fn only_this_user_and_system_are_let_in_and_no_child_inherits() {
    let path = format!(r"\\.\pipe\lapis-proc-test-{}", std::process::id());
    let mut options = ServerOptions::new();
    options.first_pipe_instance(true);
    let server = create_user_pipe(&options, &path).unwrap();

    let trustees = pipe_trustees(server.as_handle()).unwrap();

    assert_eq!(trustees, [current_user().unwrap(), SYSTEM.to_owned()]);
    let mut flags = 0;
    // SAFETY: the handle is open, and `flags` is a local that receives them.
    let ok = unsafe { GetHandleInformation(server.as_raw_handle(), &mut flags) };
    assert_ne!(ok, 0);
    assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
}
