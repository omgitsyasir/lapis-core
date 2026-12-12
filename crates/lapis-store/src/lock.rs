//! One engine per data folder, held by a lock file.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

use crate::{Result, StoreError};

const LOCK_FILE: &str = "engine.lock";

/// Proof that this process is the only engine on a data folder. Dropping it releases it.
#[derive(Debug)]
pub struct EngineLock {
    _file: File,
    data_dir: PathBuf,
}

impl EngineLock {
    pub fn acquire(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        fs::create_dir_all(&data_dir)?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data_dir.join(LOCK_FILE))?;
        match file.try_lock() {
            Ok(()) => Ok(Self {
                _file: file,
                data_dir,
            }),
            Err(TryLockError::WouldBlock) => Err(StoreError::AlreadyLocked(data_dir)),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_engine_holds_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let held = EngineLock::acquire(dir.path()).unwrap();

        assert!(matches!(
            EngineLock::acquire(dir.path()),
            Err(StoreError::AlreadyLocked(_))
        ));

        drop(held);
        assert!(EngineLock::acquire(dir.path()).is_ok());
    }
}
