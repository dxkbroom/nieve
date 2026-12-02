use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use crate::is_source_directory;

pub fn is_source_file(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("nv"))
        && path.file_name() != Some(OsStr::new("workspace.nv"))
        && path.file_name() != Some(OsStr::new("package.nv"))
}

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
