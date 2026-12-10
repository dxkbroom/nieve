//! Package graph tests: discovery on the examples, and in-memory packages and workspaces that
//! never touch the disk.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use indoc::indoc;
use nieve_analysis::{Code, Package};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{FilePosition, PackageData, PackageKind, Session, Snapshot, SourceFile, WorkspaceData};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap()
}

fn name(snapshot: &Snapshot, package: PackageData) -> String {
    nieve_analysis::db::package_manifest(&snapshot.db, package)
        .name
        .clone()
}

/// Diagnostic codes by file name, for the files of `package` that have any.
fn codes_of(snapshot: &Snapshot, package: PackageData) -> Vec<(String, Code)> {
    let mut codes = Vec::new();
    for &file in snapshot.package_files(package) {
        for diagnostic in snapshot.diagnostics(package, file).unwrap().unwrap() {
            let path = snapshot.path(file).as_path();
            codes.push((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                Code::of(&diagnostic).expect("a declared code"),
            ));
        }
    }
    codes
}

fn project_codes(snapshot: &Snapshot) -> Vec<Code> {
    snapshot
        .graph()
        .unwrap()
        .diagnostics()
        .iter()
        .map(|diagnostic| Code::of(&diagnostic.diagnostic).expect("a declared code"))
        .collect()
}

/// An in-memory project: every path is under `/memory`, which does not exist.
struct Project {
    session: Session,
}

impl Project {
    fn new() -> Self {
        Self {
            session: Session::new(),
        }
    }

    fn file(&mut self, path: &str, text: &str) -> SourceFile {
        self.session
            .set_file_text(VfsPath::in_memory(format!("/memory/{path}")), text.into())
    }

    fn package(&mut self, root: &str, manifest: &str, files: &[(&str, &str)]) -> PackageData {
        let manifest = self.file(&format!("{root}/package.nv"), manifest);
        let files = files
            .iter()
            .map(|(path, text)| self.file(&format!("{root}/src/{path}"), text))
            .collect();
        self.session.set_package(
            VfsPath::in_memory(format!("/memory/{root}")),
            PackageKind::User,
            Some(manifest),
            files,
        )
    }

    fn workspace(&mut self, root: &str, members: Vec<PackageData>) -> WorkspaceData {
        let manifest = self.file(&format!("{root}/workspace.nv"), "// workspace\n");
        self.session.set_workspace(
            VfsPath::in_memory(format!("/memory/{root}")),
            Some(manifest),
            members,
        )
    }

    /// `ws/imaging` with a public `scale`, and `ws/app` importing it.
    fn imaging_and_app(&mut self) -> (PackageData, PackageData) {
        let imaging = self.package(
            "ws/imaging",
            "#![project::package(imaging)]\n",
            &[("lib.nv", "pub function scale() -> Int { 1 }\n")],
        );
        let app = self.package(
            "ws/app",
            indoc! {r#"
                #![project::package(app)]
                #![project::dependency(imaging, source: workspace())]
            "#},
            &[(
                "main.nv",
                indoc! {r#"
                    #![scope::import(imaging::lib, members: [scale])]

                    function main() -> Int { scale() }
                "#},
            )],
        );
        self.workspace("ws", vec![imaging, app]);
        (imaging, app)
    }
}

#[test]
fn example_packages_load_every_source_file() {
    let mut roots: Vec<_> = std::fs::read_dir(examples().join("packages"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    roots.sort();
    roots.push(examples().join("workspaces/resize/packages/app"));
    roots.push(examples().join("workspaces/resize/packages/printing"));
    for root in roots {
        let mut session = Session::new();
        let package = session.load_package(&root).unwrap();
        let snapshot = session.snapshot();
        assert!(snapshot.project_diagnostics(package).unwrap().is_empty());

        // Every source file under the package is an input. What each file reports is in the
        // corpus snapshot.
        let inputs = snapshot.package_inputs(package).unwrap();
        for path in Package::at(&root).unwrap().unwrap().source_files().unwrap() {
            let file = session.file(&VfsPath::new(&path).unwrap()).unwrap();
            assert!(inputs.contains(&file), "{}", path.display());
        }
    }
}

#[test]
fn the_resize_workspace_resolves_its_dependency_edges() {
    let mut session = Session::new();
    let app = session
        .load_package(&examples().join("workspaces/resize/packages/app"))
        .unwrap();
    let snapshot = session.snapshot();
    let graph = snapshot.graph().unwrap();
    let names = |package| -> Vec<_> {
        graph
            .dependencies(package)
            .into_iter()
            .map(|dependency| name(&snapshot, dependency))
            .collect()
    };
    assert_eq!(names(app), ["imaging", "printing", "nv"]);
    let printing = graph.dependencies(app)[1];
    assert_eq!(names(printing), ["imaging", "nv"]);
    let mut closure: Vec<_> = graph
        .closure(app)
        .into_iter()
        .map(|package| name(&snapshot, package))
        .collect();
    closure.sort();
    assert_eq!(closure, ["app", "imaging", "printing"]);
    assert!(graph.diagnostics().is_empty());
    assert!(codes_of(&snapshot, app).is_empty());
}

#[test]
fn a_package_listed_twice_is_one_node() {
    let mut project = Project::new();
    let (imaging, app) = project.imaging_and_app();
    // List imaging again in the same workspace and in a second workspace elsewhere.
    project.workspace("ws", vec![imaging, app, imaging]);
    project.workspace("other", vec![imaging]);
    let snapshot = project.session.snapshot();
    assert!(codes_of(&snapshot, app).is_empty());
    let inputs = nieve_analysis::db::package_inputs(&snapshot.db, app);
    let lib = imaging_lib(&snapshot, imaging);
    assert_eq!(inputs.files.iter().filter(|&&file| file == lib).count(), 1);
    assert_eq!(snapshot.graph().unwrap().dependencies(app).len(), 2);
    // The second listing is outside that workspace's folder.
    assert_eq!(
        project_codes(&snapshot),
        [Code::ProjectPackageOutsideWorkspace]
    );
}

fn imaging_lib(snapshot: &Snapshot, imaging: PackageData) -> SourceFile {
    snapshot.package_files(imaging)[0]
}

#[test]
fn an_unsaved_manifest_edit_changes_the_graph() {
    let mut project = Project::new();
    let (_, app) = project.imaging_and_app();
    let snapshot = project.session.snapshot();
    assert_eq!(snapshot.graph().unwrap().dependencies(app).len(), 2);
    assert!(codes_of(&snapshot, app).is_empty());
    drop(snapshot);

    project.file("ws/app/package.nv", "#![project::package(app)]\n");
    let snapshot = project.session.snapshot();
    assert_eq!(snapshot.graph().unwrap().dependencies(app).len(), 1);
    assert!(!codes_of(&snapshot, app).is_empty());
    drop(snapshot);

    project.file(
        "ws/app/package.nv",
        indoc! {r#"
            #![project::package(app)]
            #![project::dependency(imaging, source: workspace())]
        "#},
    );
    assert!(codes_of(&project.session.snapshot(), app).is_empty());
}

#[test]
fn a_session_resource_can_select_the_module_a_loader_imports() {
    let mut project = Project::new();
    let app = project.package(
        "app",
        "#![project::package(app)]",
        &[
            ("main.nv", indoc! {r#"
                #![scope::import(load(find("catalog")), members: [value])]
                #![scope::import(load(find("catalog")), as: Selected)]

                searcher find(_ name: String) -> nv::lang::resources::Resource {
                    nv::lang::resources::find(name)
                }

                loader load(_ source: nv::lang::resources::Resource) -> nv::lang::resources::CodeObject {
                    nv::lang::resources::module(nv::lang::resources::read(source))
                }

                function main() -> Int { value() }
                function imported() -> Int { Selected::value() }
            "#}),
            ("first.nv", "pub function value() -> Int { 1 }"),
            ("second.nv", r#"pub function value() -> String { "second" }"#),
        ],
    );
    let diagnostics = codes_of(&project.session.snapshot(), app);
    assert!(
        diagnostics
            .iter()
            .any(|(_, code)| *code == "nv::semantic::missing_resource"),
        "{diagnostics:?}"
    );
    let main = project
        .session
        .file(&VfsPath::in_memory("/memory/app/src/main.nv"))
        .unwrap();
    {
        let snapshot = project.session.snapshot();
        let text = snapshot.text(main);
        for (call, declaration) in [
            ("load(find", "loader load"),
            ("find(\"catalog\"", "searcher find"),
        ] {
            let definition = snapshot
                .definition(FilePosition {
                    package: app,
                    file: main,
                    offset: text.find(call).unwrap(),
                })
                .unwrap()
                .unwrap();
            assert_eq!(definition.file, main);
            assert_eq!(
                definition.span.start,
                text.find(declaration).unwrap() + declaration.find(' ').unwrap() + 1,
            );
        }
    }

    project
        .session
        .set_resource("catalog".into(), "app::first".into());
    let diagnostics = codes_of(&project.session.snapshot(), app);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    project
        .session
        .set_resource("catalog".into(), "app::second".into());
    let diagnostics = codes_of(&project.session.snapshot(), app);
    assert_eq!(diagnostics, vec![("main.nv".into(), Code::ReturnType); 2],);

    project.session.remove_resource("catalog");
    let diagnostics = codes_of(&project.session.snapshot(), app);
    assert!(
        diagnostics
            .iter()
            .any(|(_, code)| *code == "nv::semantic::missing_resource"),
        "{diagnostics:?}"
    );
}

#[test]
fn editing_a_source_file_keeps_the_graph() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut project = Project {
        session: Session::with_event_log(Box::new(super::StdVfs), log.clone()),
    };
    let (_, app) = project.imaging_and_app();
    let _ = codes_of(&project.session.snapshot(), app);
    log.lock().unwrap().clear();

    project.file(
        "ws/app/src/main.nv",
        indoc! {r#"
            #![scope::import(imaging::lib, members: [scale])]

            function main() -> Int { scale() + 1 }
        "#},
    );
    let _ = codes_of(&project.session.snapshot(), app);
    let executed: Vec<_> = std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&project.session.db, key.ingredient_index())
                .into_owned()
        })
        .collect();
    assert!(
        executed.contains(&"file_diagnostics".to_owned()),
        "{executed:?}"
    );
    for query in ["package_graph", "package_manifest", "package_inputs"] {
        assert!(!executed.contains(&query.to_owned()), "{executed:?}");
    }
}

#[test]
fn package_names_and_permissions_come_from_the_parsed_manifest() {
    use nieve_analysis::db::ProjectPermission::{Intrinsics, LangItems};

    let mut project = Project::new();
    let configured = project.package(
        "workspace/on-disk",
        indoc! {r#"
            #![project::package(
                declared,
                // A comment within the argument list does not change the package name.
                permissions: [.LangItems, .Intrinsics],
                version: "1.0",
            )]
        "#},
        &[(
            "main.nv",
            indoc! {r#"
                #[compiler::intrinsic("string.equals")]
                function equal(_ lhs: String, _ rhs: String) -> Bool;
            "#},
        )],
    );
    let malformed = project.package(
        "workspace/fallback",
        "#![project::package(ignored, permissions: [.LangItems]",
        &[],
    );
    project.workspace("workspace", vec![configured, malformed]);
    let snapshot = project.session.snapshot();
    let read = |package| nieve_analysis::db::package_manifest(&snapshot.db, package);
    assert_eq!(read(configured).name, "declared");
    assert_eq!(
        read(configured).requested_permissions,
        [LangItems, Intrinsics]
    );
    assert_eq!(read(malformed).name, "fallback");
    assert!(read(malformed).requested_permissions.is_empty());
    assert_eq!(
        read(project.session.core()).requested_permissions,
        [LangItems, Intrinsics]
    );
    assert!(
        codes_of(&snapshot, configured)
            .iter()
            .any(|(_, code)| *code == "nv::semantic::invalid_intrinsic")
    );
}

#[test]
fn manifest_completion_reads_the_declared_project_attributes() {
    let session = Session::new();
    let snapshot = session.snapshot();
    let qualified = "#![nv::lang::project::package(suite)]";
    let parsed = nieve_analysis::parse(qualified).unwrap();
    assert_eq!(
        parsed.project_directives(qualified).collect::<Vec<_>>(),
        [("package", "suite".to_owned())]
    );
    let dependency = "#![project::dependency(lib, source: .Workspace)]";
    let parsed = nieve_analysis::parse(dependency).unwrap();
    assert_eq!(
        parsed.project_directives(dependency).collect::<Vec<_>>(),
        [("dependency", "lib".to_owned())]
    );
    for (prefix, suffix, expected) in [
        ("#![project::pac", "]", vec!["project::package"]),
        (
            "#![project::dependency(lib, source: .",
            ")]",
            vec!["Workspace"],
        ),
        (
            "#![project::package(app, permissions: [.",
            "])]",
            vec!["Intrinsics", "LangItems"],
        ),
    ] {
        let text = format!("{prefix}{suffix}");
        let parsed = nieve_analysis::parse(&text).unwrap();
        let items = snapshot
            .manifest_completions(&parsed, &text, prefix.len())
            .unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item.name.as_ref())
                .collect::<Vec<_>>(),
            expected,
            "{text}"
        );
    }
}

#[test]
fn bundled_compiler_hooks_require_the_manifest_permission() {
    let mut session = Session::new();
    let core = session.core();
    assert!(codes_of(&session.snapshot(), core).is_empty());

    let manifest = core.manifest(&session.db).unwrap();
    manifest.set_parsed_text(
        &mut session.db,
        "#![project::package(nv, permissions: [.LangItems])]".into(),
    );
    let diagnostics = codes_of(&session.snapshot(), core);
    assert!(
        diagnostics
            .iter()
            .any(|(_, code)| *code == "nv::semantic::invalid_intrinsic")
    );
}

#[test]
fn manifest_errors_are_reported() {
    let mut project = Project::new();
    let reserved = project.package("ws/nv", "#![project::package(nv)]\n", &[]);
    let a = project.package(
        "ws/a",
        indoc! {r#"
            #![project::package(a)]
            #![project::dependency(b, source: workspace())]
        "#},
        &[],
    );
    let b = project.package(
        "ws/b",
        indoc! {r#"
            #![project::package(b)]
            #![project::dependency(a, source: workspace())]
            #![project::dependency(missing, source: workspace())]
            #![project::dependency(invalid, source: workspace("unexpected"))]
        "#},
        &[],
    );
    project.workspace("ws", vec![reserved, a, b]);
    project.workspace("ws/inner", Vec::new());
    let snapshot = project.session.snapshot();
    let graph = snapshot.graph().unwrap();
    let mut found: Vec<_> = graph
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                snapshot
                    .path(diagnostic.file)
                    .as_path()
                    .strip_prefix("/memory")
                    .unwrap()
                    .display()
                    .to_string(),
                Code::of(&diagnostic.diagnostic).expect("a declared code"),
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("ws/a/package.nv".to_owned(), Code::ProjectDependencyCycle),
            ("ws/b/package.nv".to_owned(), Code::ProjectAnnotation),
            ("ws/b/package.nv".to_owned(), Code::ProjectDependencyCycle),
            ("ws/b/package.nv".to_owned(), Code::ProjectUnknownDependency),
            (
                "ws/inner/workspace.nv".to_owned(),
                Code::ProjectNestedWorkspace
            ),
            (
                "ws/nv/package.nv".to_owned(),
                Code::ProjectReservedPackageName
            ),
        ]
    );
    let cycle = graph
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.diagnostic.code == Code::ProjectDependencyCycle)
        .unwrap();
    assert_eq!(cycle.diagnostic.message, "dependency cycle: a -> b -> a");
    let text = snapshot.text(cycle.file);
    assert_eq!(&text[cycle.diagnostic.span.clone()], "b");
    // The cycle does not hang analysis, and each package sees the other once.
    assert!(snapshot.analysis(a).is_ok());
    assert_eq!(project_diagnostic_files(&snapshot, b), 3);
}

fn project_diagnostic_files(snapshot: &Snapshot, package: PackageData) -> usize {
    snapshot.project_diagnostics(package).unwrap().len()
}

/// Manifest diagnostics as (path below `/memory`, code, text at the span).
fn located(snapshot: &Snapshot) -> Vec<(String, Code, String)> {
    snapshot
        .graph()
        .unwrap()
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            let text = snapshot.text(diagnostic.file);
            (
                snapshot
                    .path(diagnostic.file)
                    .as_path()
                    .strip_prefix("/memory")
                    .unwrap()
                    .display()
                    .to_string(),
                Code::of(&diagnostic.diagnostic).expect("a declared code"),
                text[diagnostic.diagnostic.span.clone()].to_owned(),
            )
        })
        .collect()
}

#[test]
fn an_unresolved_workspace_dependency_is_a_manifest_error() {
    let mut project = Project::new();
    let (_, app) = project.imaging_and_app();
    project.file(
        "ws/app/package.nv",
        indoc! {r#"
            #![project::package(app)]
            #![project::dependency(imaging, source: workspace())]
            #![project::dependency(audio, source: workspace())]
        "#},
    );
    let loose = project.package(
        "loose",
        indoc! {r#"
            #![project::package(loose)]
            #![project::dependency(imaging, source: workspace())]
        "#},
        &[],
    );
    let snapshot = project.session.snapshot();
    assert_eq!(
        located(&snapshot),
        [
            (
                "loose/package.nv".to_owned(),
                Code::ProjectUnknownDependency,
                "imaging".to_owned()
            ),
            (
                "ws/app/package.nv".to_owned(),
                Code::ProjectUnknownDependency,
                "audio".to_owned()
            ),
        ]
    );
    let messages: Vec<_> = snapshot
        .graph()
        .unwrap()
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.diagnostic.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`imaging` cannot be resolved: `source: workspace()` needs this package to be in a workspace",
            "no package named `audio` in this package's workspace",
        ]
    );
    // The resolvable dependency still resolves, and each error belongs to its own package.
    assert!(codes_of(&snapshot, app).is_empty());
    assert_eq!(snapshot.project_diagnostics(app).unwrap().len(), 1);
    assert_eq!(snapshot.project_diagnostics(loose).unwrap().len(), 1);
}

#[test]
fn duplicate_package_names_in_a_workspace_are_manifest_errors() {
    let mut project = Project::new();
    let (imaging, app) = project.imaging_and_app();
    let copy = project.package(
        "ws/imaging_copy",
        "#![project::package(imaging)]\n",
        &[("lib.nv", "pub function scale() -> Int { 2 }\n")],
    );
    project.workspace("ws", vec![imaging, app, copy]);
    // The same name in another workspace is not a conflict.
    let elsewhere = project.package("other/imaging", "#![project::package(imaging)]\n", &[]);
    project.workspace("other", vec![elsewhere]);
    let snapshot = project.session.snapshot();
    assert_eq!(
        located(&snapshot),
        [
            (
                "ws/imaging/package.nv".to_owned(),
                Code::ProjectDuplicatePackageName,
                "imaging".to_owned()
            ),
            (
                "ws/imaging_copy/package.nv".to_owned(),
                Code::ProjectDuplicatePackageName,
                "imaging".to_owned()
            ),
        ]
    );
    assert!(
        snapshot.graph().unwrap().diagnostics()[0]
            .diagnostic
            .message
            .ends_with("/memory/ws/imaging_copy")
    );
    // A dependent still resolves deterministically, to the first package by path.
    assert_eq!(snapshot.graph().unwrap().dependencies(app)[0], imaging);
    assert!(snapshot.project_diagnostics(app).unwrap().is_empty());
    assert_eq!(snapshot.project_diagnostics(copy).unwrap().len(), 1);
}
