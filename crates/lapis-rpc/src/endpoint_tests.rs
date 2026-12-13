use super::*;

fn name() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

#[tokio::test]
async fn a_name_is_hex() {
    let long = "a".repeat(65);
    for bad in ["", "a b", "..", "a/b", "g", long.as_str()] {
        assert!(matches!(bind(bad).await, Err(Error::InvalidName)), "{bad}");
    }
}

#[tokio::test]
async fn a_held_endpoint_is_not_taken_again() {
    let name = name();
    let first = bind(&name).await.unwrap();
    assert!(first.endpoint().contains(&name));
    assert!(matches!(bind(&name).await, Err(Error::InUse)));

    drop(first);
    bind(&name).await.unwrap();
}

#[cfg(unix)]
mod unix {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

    use super::super::*;
    use super::name;
    use crate::unix::{MAX_SOCKET_PATH, bind_in, private_dir, socket_dir};

    fn euid() -> u32 {
        rustix::process::geteuid().as_raw()
    }

    fn mode(path: impl AsRef<Path>) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[tokio::test]
    async fn only_this_user_gets_at_the_socket() {
        let bound = bind(&name()).await.unwrap();
        let path = PathBuf::from(bound.endpoint());
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        drop(bound);
        assert!(!path.exists());
    }

    #[test]
    fn a_long_runtime_dir_falls_back_to_tmp() {
        let name = name();
        let short = socket_dir(Some(OsStr::new("/run/user/7")), &name, 7);
        assert_eq!(short, PathBuf::from("/run/user/7/lapis"));
        let long = format!("/run/{}", "x".repeat(100));
        for runtime in [Some(OsStr::new(&long)), Some(OsStr::new("relative")), None] {
            let dir = socket_dir(runtime, &name, 7);
            assert_eq!(dir, PathBuf::from("/tmp/lapis-7"));
            let socket = dir.join(format!("{name}.sock"));
            assert!(socket.as_os_str().len() <= MAX_SOCKET_PATH);
        }
    }

    #[test]
    fn the_folder_is_closed_to_others_and_never_a_link() {
        let temp = tempfile::tempdir().unwrap();
        let open = temp.path().join("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&open, euid()).unwrap();
        assert_eq!(mode(&open), 0o700);

        let link = temp.path().join("link");
        symlink(&open, &link).unwrap();
        let file = temp.path().join("file");
        fs::write(&file, "").unwrap();
        for bad in [link, file] {
            let refused = private_dir(&bad, euid());
            assert!(matches!(refused, Err(Error::UnsafeDirectory(_))), "{bad:?}");
        }
        let foreign = private_dir(&open, euid().wrapping_add(1));
        assert!(matches!(foreign, Err(Error::UnsafeDirectory(_))));
    }

    #[tokio::test]
    async fn a_stale_socket_is_replaced_and_a_live_one_is_not() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("s");
        private_dir(&dir, euid()).unwrap();
        let stale = dir.join("ab.sock");
        drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
        assert!(stale.exists());

        let (held, _) = bind_in(&dir, "ab", euid()).unwrap();
        assert!(matches!(bind_in(&dir, "ab", euid()), Err(Error::InUse)));
        drop(held);
        assert!(!stale.exists());
    }
}

#[cfg(windows)]
#[tokio::test]
async fn only_this_user_and_system_get_at_the_pipe() {
    use std::os::windows::io::AsHandle;

    use tokio::net::windows::named_pipe::ClientOptions;

    let mut bound = bind(&name()).await.unwrap();
    let endpoint = bound.endpoint().to_owned();
    // The second client gets a later instance, made after the first was accepted.
    for instance in 0..2 {
        let client = ClientOptions::new().open(&endpoint).unwrap();
        let _accepted = bound.listener.accept().await.unwrap();

        let trustees = lapis_proc::pipe_trustees(client.as_handle()).unwrap();

        assert_eq!(trustees.len(), 2, "{instance}: {trustees:?}");
        assert!(trustees.iter().any(|t| t == "S-1-5-18"), "{trustees:?}");
        for open in ["S-1-1-0", "S-1-5-7"] {
            assert!(!trustees.iter().any(|t| t == open), "{trustees:?}");
        }
    }
}
