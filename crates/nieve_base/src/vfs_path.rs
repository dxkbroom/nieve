use std::{
    fmt, io,
    path::{Component, Path, PathBuf},
};

/// A normalized absolute path used as the identity of a file or package root.
///
/// Two `VfsPath`s are equal exactly when they name the same location after symlink resolution
/// (for paths that exist) or lexical normalization (for paths that do not exist yet, such as an
/// unsaved buffer). Construction is the only place tooling touches the filesystem for identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VfsPath(PathBuf);

impl VfsPath {
    /// Resolve `path` to its canonical form, requiring it to exist.
    pub fn canonical(path: &Path) -> io::Result<Self> {
        path.canonicalize().map(Self)
    }

    /// Resolve `path` canonically when it exists, otherwise normalize it lexically.
    ///
    /// Lexical normalization makes `path` absolute against the current directory, removes `.`
    /// components, and applies `..` to the preceding component. When an ancestor exists, it is
    /// canonicalized so that a new file inside a symlinked directory matches its siblings.
    pub fn new(path: &Path) -> io::Result<Self> {
        if let Ok(canonical) = path.canonicalize() {
            return Ok(Self(canonical));
        }
        let absolute = if path.is_absolute() {
            path.to_owned()
        } else {
            std::env::current_dir()?.join(path)
        };
        let normalized = normalize(&absolute);
        for ancestor in normalized.ancestors().skip(1) {
            if let Ok(canonical) = ancestor.canonicalize() {
                let rest = normalized
                    .strip_prefix(ancestor)
                    .expect("ancestor is a prefix of its descendant");
                return Ok(Self(canonical.join(rest)));
            }
        }
        Ok(Self(normalized))
    }

    /// A path for a file that lives in memory only, such as a bundled module, taken as given.
    ///
    /// The path is used for identity and display; nothing resolves it on disk.
    pub fn in_memory(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl AsRef<Path> for VfsPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for VfsPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::VfsPath;

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("nieve-base-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root.canonicalize().unwrap()
    }

    #[test]
    fn normalizes_dot_components_of_missing_paths() {
        let root = scratch("dots");
        let path = root.join("pkg/./src/../src/missing.nv");
        assert_eq!(
            VfsPath::new(&path).unwrap().as_path(),
            root.join("pkg/src/missing.nv")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn existing_and_dotted_spellings_are_equal() {
        let root = scratch("equal");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/main.nv"), "").unwrap();
        let direct = VfsPath::new(&root.join("src/main.nv")).unwrap();
        let dotted = VfsPath::new(&root.join("src/../src/./main.nv")).unwrap();
        assert_eq!(direct, dotted);
        assert_eq!(
            direct,
            VfsPath::canonical(&root.join("src/main.nv")).unwrap()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn resolves_symlinked_directories_for_new_files() {
        let root = scratch("symlink");
        fs::create_dir_all(root.join("real")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        fs::write(root.join("real/existing.nv"), "").unwrap();
        assert_eq!(
            VfsPath::new(&root.join("link/existing.nv")).unwrap(),
            VfsPath::new(&root.join("real/existing.nv")).unwrap()
        );
        assert_eq!(
            VfsPath::new(&root.join("link/unsaved.nv"))
                .unwrap()
                .as_path(),
            root.join("real/unsaved.nv")
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn relative_paths_become_absolute() {
        assert!(
            VfsPath::new(Path::new("does/not/exist.nv"))
                .unwrap()
                .as_path()
                .is_absolute()
        );
    }
}
