//! The Unix socket, in a folder only this user can enter.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream as StdUnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::net::{UnixListener, UnixStream};

use crate::{Error, Result};

/// The longest path a socket address holds, with room for its terminator.
pub(crate) const MAX_SOCKET_PATH: usize = 103;

pub(crate) type Stream = UnixStream;

/// Nothing to wait for: a closed socket still delivers what was written.
pub(crate) struct Flusher;

pub(crate) fn flusher(_stream: &Stream) -> Flusher {
    Flusher
}

impl Flusher {
    pub(crate) async fn flush(self) {}
}

#[derive(Debug)]
pub(crate) struct Listener {
    listener: UnixListener,
    path: PathBuf,
}

/// `$XDG_RUNTIME_DIR/lapis` if the socket's path fits there, else `/tmp/lapis-<euid>`.
/// `/tmp` itself and not `TMPDIR`, which a game may see differently.
pub(crate) fn socket_dir(runtime: Option<&OsStr>, name: &str, euid: u32) -> PathBuf {
    let runtime = runtime.map(Path::new).filter(|dir| dir.is_absolute());
    let dir = runtime.map(|dir| dir.join("lapis"));
    let fits = |dir: &PathBuf| socket_path(dir, name).as_os_str().len() <= MAX_SOCKET_PATH;
    dir.filter(fits)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/lapis-{euid}")))
}

fn socket_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.sock"))
}

/// Makes `dir`, or takes it as it is if it is a real folder of `euid`, closed to others.
pub(crate) fn private_dir(dir: &Path, euid: u32) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    // Not followed: a link could lead into someone else's folder.
    let found = fs::symlink_metadata(dir)?;
    if !found.is_dir() || found.uid() != euid {
        return Err(Error::UnsafeDirectory(dir.to_path_buf()));
    }
    fs::set_permissions(dir, Permissions::from_mode(0o700))?;
    Ok(())
}

/// Binds in `dir`, over a socket nothing answers on any more.
pub(crate) fn bind_in(dir: &Path, name: &str, euid: u32) -> Result<(Listener, String)> {
    private_dir(dir, euid)?;
    let path = socket_path(dir, name);
    if fs::symlink_metadata(&path).is_ok() {
        if StdUnixStream::connect(&path).is_ok() {
            return Err(Error::InUse);
        }
        fs::remove_file(&path)?;
    }
    let endpoint = path
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| Error::UnsafeDirectory(dir.to_path_buf()))?;
    let listener = Listener {
        listener: UnixListener::bind(&path)?,
        path,
    };
    fs::set_permissions(&listener.path, Permissions::from_mode(0o600))?;
    Ok((listener, endpoint))
}

impl Listener {
    pub(crate) async fn bind(name: &str) -> Result<(Self, String)> {
        let euid = rustix::process::geteuid().as_raw();
        let runtime = std::env::var_os("XDG_RUNTIME_DIR");
        bind_in(&socket_dir(runtime.as_deref(), name, euid), name, euid)
    }

    /// May be cancelled without losing a client.
    pub(crate) async fn accept(&mut self) -> io::Result<Stream> {
        match self.listener.accept().await {
            Ok((stream, _)) => Ok(stream),
            Err(error) => {
                // Out of descriptors, say: not worth spinning on.
                tokio::time::sleep(Duration::from_millis(50)).await;
                Err(error)
            }
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
