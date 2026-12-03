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

    pub fn source_root(&self) -> PathBuf {
        self.root.join("src")
    }

    fn test_root(&self) -> PathBuf {
        self.root.join("test")
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn for_source_directory(directory: &Path) -> io::Result<Option<Self>> {
        let directory = absolute_directory(directory)?;
        Ok(Self::discover(&directory)?
            .filter(|package| package.contains_source_directory(&directory)))
    }

    fn contains_source_directory(&self, directory: &Path) -> bool {
        directory.starts_with(self.source_root()) || directory.starts_with(self.test_root())
    }

    pub fn source_files(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for directory in self.source_directories()? {
            paths.extend(crate::source_files_in_directory(&directory)?);
        }
        paths.sort();
        Ok(paths)
    }

    /// Find source directories under `src/` and, when present, `test/`.
    fn source_directories(&self) -> io::Result<Vec<PathBuf>> {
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

/// The package name a manifest declares, falling back to the root directory name.
pub(crate) fn name_from_manifest(root: &Path, manifest: &str) -> String {
    if let Ok(parsed) = crate::parse(manifest)
        && let Some((_, name)) = parsed
            .project_directives(manifest)
            .find(|(directive, _)| *directive == "package")
    {
        return name;
    }
    // Preserve name discovery for manifests using the proposed extra fields.
    if let Some(name) = manifest
        .lines()
        .filter_map(|line| line.trim().strip_prefix("#![project::package("))
        .map(|line| line.split([',', ')']).next().unwrap_or_default().trim())
        .find(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    root.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("package")
        .to_owned()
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

/// A package limits its source files to the source and test roots.
pub fn is_source_directory(directory: &Path) -> io::Result<bool> {
    let directory = absolute_directory(directory)?;
    Ok(Package::discover(&directory)?
        .is_none_or(|package| package.contains_source_directory(&directory)))
}

fn absolute_directory(directory: &Path) -> io::Result<PathBuf> {
    match directory.canonicalize() {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => std::path::absolute(directory),
        Err(error) => Err(error),
    }
}
