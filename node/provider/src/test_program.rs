//! Fake programs for the unit tests of this crate and, by path, for those of
//! the node.

use std::path::Path;
use std::process::Command;

/// Writes the script `text` as the program `path`. Another process writes it:
/// a file this one had open for writing may still be open in a child another
/// test just forked, and nobody can run it until that one is its own program.
pub(crate) fn program(path: &Path, text: &str) {
    let source = path.with_extension("source");
    std::fs::write(&source, text).expect("write a fake program");
    let installed = Command::new("install")
        .args(["-m", "700"])
        .args([source.as_path(), path])
        .status()
        .expect("install runs");
    assert!(installed.success());
    std::fs::remove_file(&source).expect("remove the source");
}
