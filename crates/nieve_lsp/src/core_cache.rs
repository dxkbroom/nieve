//! Present bundled `nv` sources as files so editors can open definitions inside them.
//!
//! Sources are written once per build to `$XDG_CACHE_HOME/nieve/core/<version>-<fingerprint>/`
//! (or `~/.cache/...`) and marked read-only. The fingerprint covers the bundled text, so a
//! rebuilt binary with changed core sources never reuses stale files. Analysis never writes to
//! disk; only the language server does, and only when a location points into the bundle.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use nieve_frontend::{BundledPackage, BundledSource, bundled_package};

/// A file path for `source`, preferring the checkout that built this binary when it still holds
/// the same text.
pub(crate) fn bundled_path(source: &BundledSource) -> Option<PathBuf> {
    if fs::read_to_string(source.development_path).is_ok_and(|text| text == source.text) {
        return Some(source.development_path.to_owned());
    }
    let root = materialize(&cache_root()?, &bundled_package()).ok()?;
    Some(root.join(source.relative_path))
}

fn cache_root() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("nieve").join("core"))
}

/// Ensure the bundled package exists under `cache` and return its package root.
pub(crate) fn materialize(cache: &Path, package: &BundledPackage) -> io::Result<PathBuf> {
    let target = cache.join(format!(
        "{}-{:016x}",
        env!("CARGO_PKG_VERSION"),
        fingerprint(package)
    ));
    if matches(&target, package) {
        return Ok(target);
    }
    fs::create_dir_all(cache)?;
    let staging = cache.join(format!(
        ".staging-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let written = write_package(&staging, package).and_then(|()| {
        if target.exists() {
            // A damaged copy: replace it rather than serve wrong text.
            fs::remove_dir_all(&target)?;
        }
        fs::rename(&staging, &target)
    });
    if written.is_err() {
        let _ = fs::remove_dir_all(&staging);
        // Another server may have finished the same copy first.
        if matches(&target, package) {
            return Ok(target);
        }
    }
    written.map(|()| target)
}

fn write_package(root: &Path, package: &BundledPackage) -> io::Result<()> {
    let files = std::iter::once(("package.nv", package.manifest)).chain(
        package
            .sources
            .iter()
            .map(|source| (source.relative_path, source.text)),
    );
    for (relative, text) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap_or(root))?;
        fs::write(&path, text)?;
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions)?;
    }
    Ok(())
}

fn matches(root: &Path, package: &BundledPackage) -> bool {
    fs::read_to_string(root.join("package.nv")).is_ok_and(|text| text == package.manifest)
        && package.sources.iter().all(|source| {
            fs::read_to_string(root.join(source.relative_path))
                .is_ok_and(|text| text == source.text)
        })
}

/// FNV-1a over every bundled path and text, stable across builds and toolchains.
fn fingerprint(package: &BundledPackage) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes.iter().chain(&[0xff]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed(package.manifest.as_bytes());
    for source in &package.sources {
        feed(source.relative_path.as_bytes());
        feed(source.text.as_bytes());
    }
    hash
}

#[cfg(test)]
mod tests {
    use std::fs;

    use nieve_frontend::bundled_package;

    use super::{fingerprint, materialize};

    fn scratch(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("nieve-core-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn remove(root: &std::path::Path) {
        // Read-only files only block removal on some platforms; clear the flag first.
        for entry in walk(root) {
            let mut permissions = fs::metadata(&entry).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            fs::set_permissions(&entry, permissions).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn walk(root: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(walk(&path));
            } else {
                files.push(path);
            }
        }
        files
    }

    #[test]
    fn writes_a_read_only_package_once_and_reuses_it() {
        let cache = scratch("once");
        let package = bundled_package();
        let root = materialize(&cache, &package).unwrap();
        assert!(root.starts_with(&cache));
        assert_eq!(
            fs::read_to_string(root.join("package.nv")).unwrap(),
            package.manifest
        );
        for source in &package.sources {
            let path = root.join(source.relative_path);
            assert_eq!(fs::read_to_string(&path).unwrap(), source.text);
            assert!(fs::metadata(&path).unwrap().permissions().readonly());
        }
        let modified = fs::metadata(root.join("src/collections.nv"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(materialize(&cache, &package).unwrap(), root);
        assert_eq!(
            fs::metadata(root.join("src/collections.nv"))
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
        let entries: Vec<_> = fs::read_dir(&cache).unwrap().collect();
        assert_eq!(entries.len(), 1, "no staging directories remain");
        remove(&cache);
    }

    #[test]
    fn replaces_a_damaged_copy() {
        let cache = scratch("damaged");
        let package = bundled_package();
        let root = materialize(&cache, &package).unwrap();
        let path = root.join("src/collections.nv");
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions).unwrap();
        fs::write(&path, "tampered").unwrap();
        assert_eq!(materialize(&cache, &package).unwrap(), root);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            package
                .sources
                .iter()
                .find(|s| s.module == "collections")
                .unwrap()
                .text
        );
        remove(&cache);
    }

    #[test]
    fn fingerprint_tracks_bundled_text() {
        let package = bundled_package();
        let mut changed = bundled_package();
        changed.manifest = "#![project::package(other)]\n";
        assert_ne!(fingerprint(&package), fingerprint(&changed));
        assert_eq!(fingerprint(&package), fingerprint(&bundled_package()));
    }
}
