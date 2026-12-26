//! Replacing the shell's own files as a whole.

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use tempfile::NamedTempFile;

/// Makes `contents` the file `name` in `dir`, which is created if missing.
/// On failure the previous file stays as it was. Only the user of this
/// computer may read the file where the system has such permissions.
pub(crate) fn replace(dir: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(contents)?;
    file.as_file().sync_all()?;
    file.persist(dir.join(name))?;
    Ok(())
}
