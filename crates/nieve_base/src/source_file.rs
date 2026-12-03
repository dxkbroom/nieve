use std::{ffi::OsStr, path::Path};

/// Whether `path` names a Nieve source module rather than a manifest.
pub fn is_source_file(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("nv"))
        && path.file_name() != Some(OsStr::new("workspace.nv"))
        && path.file_name() != Some(OsStr::new("package.nv"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::is_source_file;

    #[test]
    fn excludes_manifests() {
        assert!(is_source_file(Path::new("src/main.nv")));
        assert!(!is_source_file(Path::new("package.nv")));
        assert!(!is_source_file(Path::new("ws/workspace.nv")));
        assert!(!is_source_file(Path::new("src/main.rs")));
    }
}
