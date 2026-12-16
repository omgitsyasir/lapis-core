//! Where an extension keeps its data, for what needs the folder before a process has made it.

use std::path::{PathBuf, absolute};

use crate::SidecarHost;
use crate::host::DATA_FOLDER;

impl SidecarHost {
    /// The data folder of extension `id` (any case): the folder its sidecars run in. It is not
    /// created here; a start makes it.
    pub fn extension_data_dir(&self, id: &str) -> PathBuf {
        let folder = self.data_root().join(DATA_FOLDER).join(id.to_lowercase());
        absolute(&folder).unwrap_or(folder)
    }
}
