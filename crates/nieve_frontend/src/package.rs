use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// A package identified by a `package.nv` file and conventional source roots.
pub struct Package {
    root: PathBuf,
}

impl Package {
    pub fn at(root: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(root.join("package.nv")) {
            Ok(metadata) if metadata.is_file() => Ok(Some(Self {
                root: root.to_owned(),
            })),
            Ok(_) => Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn discover(directory: &Path) -> io::Result<Option<Self>> {
        for ancestor in directory.ancestors() {
            if let Some(package) = Self::at(ancestor)? {
                return Ok(Some(package));
            }
        }
        Ok(None)
    }

    fn source_root(&self) -> PathBuf {
        self.root.join("src")
    }

    fn test_root(&self) -> PathBuf {
        self.root.join("test")
    }

    /// Find separate modules under `src/` and, when present, `test/`.
    pub fn module_directories(&self) -> io::Result<Vec<PathBuf>> {
        let source = self.source_root();
        check_root(&source, false)?;
        let mut pending = vec![source];
        let test = self.test_root();
        if check_root(&test, true)? {
            pending.push(test);
        }
        let mut directories = Vec::new();
        while let Some(directory) = pending.pop() {
            if Self::at(&directory)?.is_some() {
                continue;
            }
            for entry in fs::read_dir(&directory)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    pending.push(entry.path());
                }
            }
            directories.push(directory);
        }
        directories.sort();
        Ok(directories)
    }
}

fn check_root(path: &Path, optional: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected a directory at {}", path.display()),
        )),
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
    }
}

/// Loose sources form modules anywhere. A package limits modules to its source and test roots.
pub fn is_module_directory(directory: &Path) -> io::Result<bool> {
    let directory = match directory.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => std::path::absolute(directory)?,
        Err(error) => return Err(error),
    };
    let Some(package) = Package::discover(&directory)? else {
        return Ok(true);
    };
    Ok(directory.starts_with(package.source_root()) || directory.starts_with(package.test_root()))
}
