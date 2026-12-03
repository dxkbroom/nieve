use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub use nieve_base::is_source_file;

use crate::is_source_directory;

/// List source files directly inside a directory.
pub fn source_files_in_directory(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    if !is_source_directory(directory)? {
        return Ok(files);
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if is_source_file(&path) && entry.file_type()?.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}
