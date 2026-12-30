//! On-disk copies of the bundled `nv` package: the checkout that built the binary and the
//! language server's cache copy. They are analyzed as the bundled package itself.

use std::{
    fs,
    path::{Path, PathBuf},
};

use indoc::indoc;
use nieve_analysis::{ModuleOrigin, bundled_package, db::package_inputs};
use nieve_base::VfsPath;

use super::{PackageData, PackageKind, Session, Snapshot};

const RESERVED: &str = "nv::project::reserved_package_name";
const ANNOTATION: &str = "nv::semantic::annotation";

/// The `nv` directory of the checkout that built this test binary.
fn checkout() -> PathBuf {
    let bundle = bundled_package();
    let source = &bundle.sources[0];
    let depth = Path::new(source.relative_path).components().count();
    source
        .development_path
        .ancestors()
        .nth(depth)
        .expect("a source lies below the package root")
        .to_owned()
}

fn scratch(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("nieve-bundled-copy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

/// Write the bundled package below `root`, letting `change` rewrite each file's text.
fn write_bundle(root: &Path, change: impl Fn(&str, &str) -> String) {
    let bundle = bundled_package();
    let files = std::iter::once(("copo.nv", bundle.manifest)).chain(
        bundle
            .sources
            .iter()
            .map(|source| (source.relative_path, source.text)),
    );
    for (relative, text) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, change(relative, text)).unwrap();
    }
}

fn kind(session: &Session, package: PackageData) -> PackageKind {
    package.kind(&session.db)
}

/// Every diagnostic of every own file of `package` as (file name, code).
fn codes(snapshot: &Snapshot, package: PackageData) -> Vec<(String, &'static str)> {
    let mut found = Vec::new();
    for &file in snapshot.package_files(package) {
        for diagnostic in snapshot.diagnostics(package, file).unwrap().unwrap() {
            let name = snapshot.path(file).as_path().file_name().unwrap();
            found.push((name.to_string_lossy().into_owned(), diagnostic.code));
        }
    }
    found
}

fn project_codes(snapshot: &Snapshot, package: PackageData) -> Vec<&'static str> {
    snapshot
        .project_diagnostics(package)
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic.diagnostic.code)
        .collect()
}

#[test]
fn the_checkout_is_analyzed_as_the_bundled_package() {
    let mut session = Session::new();
    let package = session.load_package(&checkout()).unwrap();
    assert_eq!(kind(&session, package), PackageKind::BundledCopy);
    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.package_files(package).len(),
        bundled_package().sources.len()
    );
    assert_eq!(codes(&snapshot, package), []);
    assert_eq!(project_codes(&snapshot, package), Vec::<&str>::new());
    assert_eq!(snapshot.graph().unwrap().diagnostics(), []);
}

#[test]
fn copy_files_stand_in_for_the_compiled_in_modules() {
    let mut session = Session::new();
    let package = session.load_package(&checkout()).unwrap();
    let snapshot = session.snapshot();
    let inputs = package_inputs(&snapshot.db, package);
    let compiled = snapshot.package_files(session.core());
    assert_eq!(inputs.files.len(), compiled.len());
    for (module, (&file, origin)) in inputs.files.iter().zip(&inputs.origins).enumerate() {
        assert_eq!(origin, &ModuleOrigin::Bundled(module));
        assert_ne!(file, compiled[module], "module {module} comes from disk");
        assert_eq!(
            snapshot.path(file).as_path(),
            checkout().join(bundled_package().sources[module].relative_path)
        );
    }
}

#[test]
fn a_loose_checkout_file_is_checked_with_the_bundled_permissions() {
    let mut session = Session::new();
    let path = checkout().join("src/lang/scope.nv");
    let package = session.load_package(&checkout()).unwrap();
    session
        .include_files(package, std::slice::from_ref(&path))
        .unwrap();
    let snapshot = session.snapshot();
    assert_eq!(codes(&snapshot, package), []);
}

#[test]
fn edits_to_a_copy_are_analyzed_as_the_bundled_module_and_stay_local() {
    let mut session = Session::new();
    let package = session.load_package(&checkout()).unwrap();
    let path = VfsPath::new(&checkout().join("src/lang/scope.nv")).unwrap();
    let file = session.file(&path).expect("loaded with the package");
    let original = session.snapshot().text(file);
    let edited = format!(
        "{original}\n#[compiler::lang(\"scope_import\")]\npub attribute extra(_ module: ModuleRef);\n\nfn broken() -> Int {{ missing_name }}\n"
    );
    session.set_file_text(path.clone(), edited.into());
    {
        let snapshot = session.snapshot();
        let found = codes(&snapshot, package);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            found[0],
            ("scope.nv".to_owned(), "nv::semantic::unknown_name")
        );
        // The compiled-in package does not see the edit.
        assert_eq!(codes(&snapshot, session.core()), []);
    }
    let mut other = Session::new();
    let text = "fn main() -> Int { add(1, 2) }";
    let file = other.set_file_text(VfsPath::in_memory("/memory/main.nv"), text.into());
    let detached = other.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    assert_eq!(codes(&other.snapshot(), detached), []);
    // Restoring the text restores the clean result.
    session.set_file_text(path, original);
    assert_eq!(codes(&session.snapshot(), package), []);
}

#[test]
fn a_cache_layout_copy_with_the_compiled_text_is_a_copy() {
    let root = scratch("cache").join("nieve/core/0.0.0-0123456789abcdef");
    write_bundle(&root, |_, text| text.to_owned());
    let mut session = Session::new();
    let package = session.load_package(&root).unwrap();
    assert_eq!(kind(&session, package), PackageKind::BundledCopy);
    let snapshot = session.snapshot();
    assert_eq!(codes(&snapshot, package), []);
    assert_eq!(project_codes(&snapshot, package), Vec::<&str>::new());
    fs::remove_dir_all(root.ancestors().nth(3).unwrap()).unwrap();
}

#[test]
fn a_package_that_only_looks_like_the_bundle_stays_a_user_package() {
    // The bundled manifest and sources, but not at a place the bundle lives.
    let elsewhere = scratch("elsewhere").join("nv");
    write_bundle(&elsewhere, |_, text| text.to_owned());
    // A cache-shaped location with a source that is not the compiled-in text.
    let altered = scratch("altered").join("nieve/core/0.0.0-0123456789abcdef");
    write_bundle(&altered, |relative, text| {
        if relative == "src/lang/scope.nv" {
            format!("{text}\n// changed\n")
        } else {
            text.to_owned()
        }
    });
    for root in [&elsewhere, &altered] {
        let mut session = Session::new();
        let package = session.load_package(root).unwrap();
        assert_eq!(kind(&session, package), PackageKind::User, "{root:?}");
        let snapshot = session.snapshot();
        assert_eq!(project_codes(&snapshot, package), [RESERVED]);
        assert!(
            codes(&snapshot, package)
                .iter()
                .any(|(_, code)| *code == ANNOTATION),
            "{root:?}"
        );
    }
    for root in [elsewhere, altered] {
        fs::remove_dir_all(
            root.ancestors()
                .find(|path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy().starts_with("nieve-bundled-copy")
                    })
                })
                .unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn a_user_package_called_nv_keeps_its_errors_even_at_the_checkout_layout() {
    let root = scratch("user").join("nv");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("copo.nv"),
        "#![project::copo(nv, permissions: [.LangItems, .Intrinsics])]\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.nv"),
        indoc! {r#"
            #[compiler::lang("scope_import")]
            #[meta::targets([.Module])]
            pub attribute import(_ module: ModuleRef);
        "#},
    )
    .unwrap();
    let mut session = Session::new();
    let package = session.load_package(&root).unwrap();
    assert_eq!(kind(&session, package), PackageKind::User);
    let snapshot = session.snapshot();
    assert_eq!(project_codes(&snapshot, package), [RESERVED]);
    assert!(
        codes(&snapshot, package)
            .iter()
            .any(|(_, code)| *code == ANNOTATION)
    );
    fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn shipped_host_copos_are_editable_workspace_members() {
    let root = checkout().parent().unwrap().to_owned();
    let mut session = Session::new();
    session.load_workspace(&root).unwrap();
    for (name, module) in [("sys", "env"), ("cli", "api")] {
        let directory = root.join(name);
        let copo = session
            .package(&VfsPath::canonical(&directory).unwrap())
            .unwrap();
        let snapshot = session.snapshot();
        assert_eq!(codes(&snapshot, copo), []);
        assert!(project_codes(&snapshot, copo).is_empty());
        let host = super::HostPackageSource::read_directory(&directory).unwrap();
        assert_eq!(host.name, name);
        assert!(host.modules.iter().any(|m| m.path == module));
        assert!(host.modules.iter().all(|m| !m.path.starts_with("src::")));
    }
}

#[test]
fn a_copo_named_sys_cannot_declare_host_functions_by_name() {
    let root = scratch("user-sys").join("sys");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("copo.nv"), "#![project::copo(sys)]").unwrap();
    fs::write(root.join("src/env.nv"), "pub fn args() -> List<String>;").unwrap();
    let mut session = Session::new();
    let copo = session.load_package(&root).unwrap();
    assert!(
        codes(&session.snapshot(), copo)
            .iter()
            .any(|(_, code)| *code == "nv::semantic::invalid_intrinsic")
    );
    fs::remove_dir_all(root.parent().unwrap()).unwrap();
}
