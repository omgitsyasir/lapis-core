//! The zip, written so that the same inputs give the same bytes: manifest first, files
//! sorted, no folder entries, one compression level, fixed timestamps and modes.

use std::fs::File;
use std::io::{self, Seek, Write};

use lapis_extensions::MANIFEST_NAME;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::tree::StagedFile;
use crate::{PackError, Result};

const LEVEL: i64 = 6;

fn options(mode: u32) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(LEVEL))
        .last_modified_time(DateTime::default())
        .unix_permissions(mode)
}

/// Writes `manifest` and then `files` (already sorted) to `out`, and returns `out`.
pub fn write_zip<W: Write + Seek>(
    out: W,
    manifest: &[u8],
    files: &[StagedFile],
    entry_points: &[String],
) -> Result<W> {
    let mut zip = ZipWriter::new(out);
    zip.start_file(MANIFEST_NAME, options(0o644))?;
    zip.write_all(manifest)
        .map_err(|e| PackError::Manifest(e.to_string()))?;

    for file in files {
        let executable = file.executable || entry_points.contains(&file.path);
        zip.start_file(
            file.path.as_str(),
            options(if executable { 0o755 } else { 0o644 }),
        )?;
        let mut source = File::open(&file.absolute).map_err(PackError::io(&file.absolute))?;
        let copied = io::copy(&mut source, &mut zip).map_err(PackError::io(&file.absolute))?;
        if copied != file.size {
            return Err(PackError::Tree(format!(
                "'{}' changed while it was being packed",
                file.path
            )));
        }
    }
    Ok(zip.finish()?)
}
