use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use crate::is_module_directory;

pub fn is_module_source(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("nv"))
        && path.file_name() != Some(OsStr::new("workspace.nv"))
        && path.file_name() != Some(OsStr::new("package.nv"))
}

/// List the source files that directly contribute declarations to a directory's module.
pub fn module_files(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    if !is_module_directory(directory)? {
        return Ok(files);
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if is_module_source(&path) && entry.file_type()?.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}
