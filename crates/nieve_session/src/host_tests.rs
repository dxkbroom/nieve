//! Host packages: scripts type-check against declarations the host provides.

use std::sync::{Arc, Mutex};

use indoc::{formatdoc, indoc};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{
    CallableKind, HostApiError, HostModuleSource, HostPackageSource, PackageData, PackageKind,
    Session, StdVfs,
};

const WORLD: &str = indoc! {r#"
    pub struct Player { name: String }

    pub fn spawn(_ player: Player) -> Int;

    pub fn despawn(_ id: Int) -> Int;
"#};

const SCRIPT: &str = indoc! {r#"
    #![scope::import(engine::world, members: [spawn])]
    #![scope::import(engine::world, types: [Player])]

    fn joined(name: String) -> Int { spawn(Player(name: name)) }

    fn main() -> Int { joined(name: "ada") }
"#};

fn engine(world: &str) -> Vec<HostPackageSource> {
    vec![HostPackageSource {
        name: "engine".to_owned(),
        modules: vec![HostModuleSource {
            path: "world".to_owned(),
            text: world.into(),
        }],
    }]
}

fn script(session: &mut Session, text: &str) -> PackageData {
    let file = session.set_file_text(VfsPath::in_memory("/scripts/main.nv"), text.into());
    session.set_package(
        VfsPath::in_memory("/scripts"),
        PackageKind::Detached,
        None,
        vec![file],
    )
}

fn codes(session: &Session, package: PackageData) -> Vec<&'static str> {
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    snapshot
        .diagnostics(package, file)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn scripts_type_check_against_the_host_api() {
    let mut session = Session::new();
    let package = script(&mut session, SCRIPT);
    assert!(
        codes(&session, package).contains(&"nv::semantic::import_outside_package"),
        "{:?}",
        codes(&session, package)
    );

    session.set_host_api(engine(WORLD)).unwrap();
    assert_eq!(codes(&session, package), Vec::<&str>::new());

    // The host changes `spawn` to take an id: the script no longer type-checks.
    session
        .set_host_api(engine(
            &WORLD.replace("spawn(_ player: Player)", "spawn(_ id: Int)"),
        ))
        .unwrap();
    assert_eq!(codes(&session, package), ["nv::semantic::no_match"]);

    session.set_host_api(Vec::new()).unwrap();
    assert!(codes(&session, package).contains(&"nv::semantic::import_outside_package"));
}

fn messages(session: &Session, package: PackageData) -> Vec<(&'static str, String)> {
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    snapshot
        .diagnostics(package, file)
        .unwrap()
        .unwrap()
        .into_iter()
        .filter(|diagnostic| {
            diagnostic.code.ends_with("_module") || diagnostic.code.ends_with("_package")
        })
        .map(|diagnostic| (diagnostic.code, diagnostic.message))
        .collect()
}

#[test]
fn unresolved_imports_in_a_script_say_what_is_missing_and_how_to_fix_it() {
    let mut session = Session::new();
    let package = script(
        &mut session,
        indoc! {r#"
            #![scope::import(helpers, members: [tidy])]
            #![scope::import(engine::world, members: [spawn])]
            #![scope::import(engine::lobby, members: [wait])]
            #![scope::import(nv::missing, members: [thing])]
        "#},
    );
    let outside = |path: &str| {
        (
            "nv::semantic::import_outside_package",
            format!(
                "cannot import `{path}`: this file is not in a package and no host package named \
                 `engine` is loaded; add a `package.nv` to an enclosing directory, or load the host \
                 package that provides `engine`"
            ),
        )
    };
    let not_in_a_package = (
        "nv::semantic::import_outside_package",
        "cannot import `helpers`: this file is not in a package; add a `package.nv` to an \
         enclosing directory to import the package's modules"
            .to_owned(),
    );
    let unknown = |path: &str| {
        (
            "nv::semantic::unknown_module",
            format!("unknown module `{path}`"),
        )
    };
    assert_eq!(
        messages(&session, package),
        [
            not_in_a_package.clone(),
            outside("engine::world"),
            outside("engine::lobby"),
            unknown("nv::missing"),
        ]
    );

    // With the host package loaded, `engine::world` resolves and a missing module of it is
    // simply unknown.
    session.set_host_api(engine(WORLD)).unwrap();
    assert_eq!(
        messages(&session, package),
        [
            not_in_a_package,
            unknown("engine::lobby"),
            unknown("nv::missing")
        ]
    );
}

#[test]
fn host_modules_are_importable_from_packages_without_a_dependency() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let manifest = session.set_file_text(
        VfsPath::in_memory("/game/package.nv"),
        "#![project::package(game)]\n".into(),
    );
    let main = session.set_file_text(VfsPath::in_memory("/game/src/main.nv"), SCRIPT.into());
    let package = session.set_package(
        VfsPath::in_memory("/game"),
        PackageKind::User,
        Some(manifest),
        vec![main],
    );
    let snapshot = session.snapshot();
    assert!(snapshot.project_diagnostics(package).unwrap().is_empty());
    assert_eq!(
        snapshot.diagnostics(package, main).unwrap().unwrap(),
        Vec::new()
    );
}

#[test]
fn a_package_cannot_take_a_host_package_name() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let manifest = session.set_file_text(
        VfsPath::in_memory("/engine/package.nv"),
        "#![project::package(engine)]\n".into(),
    );
    let package = session.set_package(
        VfsPath::in_memory("/engine"),
        PackageKind::User,
        Some(manifest),
        Vec::new(),
    );
    let diagnostics = session.snapshot().project_diagnostics(package).unwrap();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(
        diagnostics[0].diagnostic.code,
        "nv::project::reserved_package_name"
    );
    assert_eq!(
        diagnostics[0].diagnostic.message,
        "the package name `engine` is taken by a package the host provides"
    );
}

#[test]
fn bodyless_functions_stay_errors_outside_host_packages() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let package = script(&mut session, "pub fn spawn(_ name: String) -> Int;\n");
    assert_eq!(
        codes(&session, package),
        ["nv::semantic::invalid_intrinsic"]
    );
    // The host module itself has no diagnostics.
    let snapshot = session.snapshot();
    let host = session
        .file(&super::host_module_path("engine", "world"))
        .unwrap();
    assert_eq!(
        snapshot.diagnostics(package, host).unwrap().unwrap(),
        Vec::new()
    );
}

#[test]
fn a_registered_host_manifest_authorizes_only_its_requested_compiler_permissions() {
    let world = indoc! {r#"
        #[compiler::intrinsic("int64.add")]
        pub fn sum(_ left: Int, _ right: Int) -> Int;

        pub fn external() -> Int;
    "#};
    let mut session = Session::new();
    let package = script(
        &mut session,
        indoc! {r#"
        fn main() -> Int { engine::world::sum(1, engine::world::external()) }
    "#},
    );
    for manifest in [
        "#![project::package(engine, permissions: [.LangItems])]",
        "#![project::package(other, permissions: [.Intrinsics])]",
        "#![project::package(engine, permissions: [.Intrinsics, .Invalid])]",
        "#![project::package(engine, permissions: [.Intrinsics])]",
    ] {
        let mut packages = engine(world);
        packages[0].modules.push(HostModuleSource {
            path: "package".into(),
            text: manifest.into(),
        });
        session.set_host_api(packages).unwrap();
        let host = session
            .file(&super::host_module_path("engine", "world"))
            .unwrap();
        let snapshot = session.snapshot();
        let diagnostics = snapshot.diagnostics(package, host).unwrap().unwrap();
        if manifest == "#![project::package(engine, permissions: [.Intrinsics])]" {
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            let file = snapshot.package_files(package)[0];
            let calls = snapshot.host_calls(package, file).unwrap();
            assert_eq!(calls.len(), 1, "{calls:?}");
            assert_eq!(calls[0].name, "external");
            assert!(!snapshot.package_files(package).iter().any(|&file| {
                snapshot.path(file) == &super::host_module_path("engine", "package")
            }));
        } else {
            let file = snapshot.package_files(package)[0];
            let calls = snapshot.host_calls(package, file).unwrap();
            assert_eq!(
                calls
                    .iter()
                    .map(|call| call.name.as_str())
                    .collect::<Vec<_>>(),
                ["external", "sum"]
            );
            assert!(
                diagnostics
                    .iter()
                    .any(|error| error.code == "nv::semantic::invalid_intrinsic"),
                "{diagnostics:?}"
            );
        }
    }
}

#[test]
fn a_host_cannot_override_an_existing_bundled_lang_item() {
    let mut session = Session::new();
    let mut packages = engine(indoc! {r#"
        #[compiler::lang("option")]
        pub enum Maybe<T> { Some(T), None }
    "#});
    packages[0].modules.push(HostModuleSource {
        path: "package".into(),
        text: "#![project::package(engine, permissions: [.LangItems])]".into(),
    });
    session.set_host_api(packages).unwrap();
    let package = script(&mut session, "fn sample() -> Option<Int> { .Some(1) }");
    assert!(codes(&session, package).is_empty());
    let host = session
        .file(&super::host_module_path("engine", "world"))
        .unwrap();
    let snapshot = session.snapshot();
    let diagnostics = snapshot.diagnostics(package, host).unwrap().unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|error| error.code == "nv::semantic::lang_item"
                && error.message.contains("already")),
        "{diagnostics:?}"
    );
}

#[test]
fn host_calls_follow_calls_through_script_functions() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let package = script(
        &mut session,
        &formatdoc! {r#"
            {SCRIPT}
            fn ping(n: Int) -> Int {{ pong(n: n) }}

            fn pong(n: Int) -> Int {{ ping(n: subtract(n, 1)) }}
        "#},
    );
    assert_eq!(codes(&session, package), Vec::<&str>::new());
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let calls = snapshot.host_calls(package, file).unwrap();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].module, "engine::world");
    assert_eq!(calls[0].name, "spawn");
    assert_eq!(calls[0].kind, CallableKind::Function);

    // `despawn` is declared but never called, so only calling it adds it.
    drop(snapshot);
    let package = script(
        &mut session,
        &formatdoc! {r#"
            {SCRIPT}
            fn leave() -> Int {{ despawn(1) }}
        "#}
        .replace("members: [spawn]", "members: [spawn, despawn]"),
    );
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let names: Vec<_> = snapshot
        .host_calls(package, file)
        .unwrap()
        .into_iter()
        .map(|call| call.name)
        .collect();
    assert_eq!(names, ["despawn", "spawn"]);
}

#[test]
fn invalid_host_apis_are_refused_and_change_nothing() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let package = script(&mut session, SCRIPT);
    let mut reserved = engine(WORLD);
    reserved[0].name = "nv".to_owned();
    assert_eq!(
        session.set_host_api(reserved),
        Err(HostApiError::ReservedPackageName("nv".to_owned()))
    );
    let mut invalid = engine(WORLD);
    invalid[0].modules[0].path = "world::".to_owned();
    assert!(matches!(
        session.set_host_api(invalid),
        Err(HostApiError::InvalidModulePath { .. })
    ));
    let duplicate = [engine(WORLD), engine(WORLD)].concat();
    assert_eq!(
        session.set_host_api(duplicate),
        Err(HostApiError::DuplicatePackage("engine".to_owned()))
    );
    assert_eq!(codes(&session, package), Vec::<&str>::new());
}

fn executed(session: &Session, log: &Mutex<Vec<salsa::Event>>) -> Vec<String> {
    std::mem::take(&mut *log.lock().unwrap())
        .into_iter()
        .filter_map(|event| match event.kind {
            EventKind::WillExecute { database_key } => Some(database_key),
            _ => None,
        })
        .map(|key| {
            salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index()).into_owned()
        })
        .collect()
}

#[test]
fn replacing_the_host_api_reruns_only_the_queries_that_read_it() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    session.set_host_api(engine(WORLD)).unwrap();
    let package = script(&mut session, SCRIPT);
    let core = session.core();
    let analyze = |session: &Session| {
        let snapshot = session.snapshot();
        let _ = snapshot.analysis(core).unwrap();
        let _ = snapshot.analysis(package).unwrap();
    };
    analyze(&session);
    let first = executed(&session, &log);
    let scopes = |names: &[String]| names.iter().filter(|name| *name == "package_scope").count();
    assert_eq!(scopes(&first), 2, "{first:?}");

    // Setting the same API again is not a change.
    session.set_host_api(engine(WORLD)).unwrap();
    analyze(&session);
    assert_eq!(executed(&session, &log), Vec::<String>::new());

    // A new declaration re-runs the script's analysis, not the bundled package's.
    session
        .set_host_api(engine(&formatdoc! {r#"
            {WORLD}
            pub fn tick() -> Int;
        "#}))
        .unwrap();
    analyze(&session);
    let changed = executed(&session, &log);
    assert_eq!(scopes(&changed), 1, "{changed:?}");
    // Only the module's text changed, so the package list and graph are not recomputed.
    assert!(
        !changed.contains(&"package_inputs".to_owned()),
        "{changed:?}"
    );
    assert!(
        !changed.contains(&"package_graph".to_owned()),
        "{changed:?}"
    );

    // A new host package changes the inputs of the script only.
    let mut more = engine(WORLD);
    more.push(HostPackageSource {
        name: "audio".to_owned(),
        modules: vec![HostModuleSource {
            path: "mixer".to_owned(),
            text: "pub fn play(_ sound: String) -> Int;\n".into(),
        }],
    });
    session.set_host_api(more).unwrap();
    analyze(&session);
    let added = executed(&session, &log);
    assert_eq!(scopes(&added), 1, "{added:?}");
    let inputs = added
        .iter()
        .filter(|name| *name == "package_inputs")
        .count();
    assert_eq!(inputs, 1, "{added:?}");

    // Editing the script does not re-read the host module.
    let file = session.snapshot().package_files(package)[0];
    let path = session.snapshot().path(file).clone();
    session.set_file_text(path, SCRIPT.replace("\"ada\"", "\"grace\"").into());
    analyze(&session);
    let edited = executed(&session, &log);
    assert_eq!(scopes(&edited), 0, "{edited:?}");
}

/// Records host calls and answers `spawn` with an id.
struct Recorder {
    calls: Vec<String>,
    ops: &'static [&'static str],
}

impl crate::Host for Recorder {
    fn implemented_ops(&self) -> &[&str] {
        self.ops
    }

    fn call(
        &mut self,
        function: &crate::CallableKey,
        arguments: Vec<crate::RunValue>,
    ) -> Result<crate::RunValue, String> {
        let [argument] = arguments.as_slice() else {
            return Err("expected one argument".into());
        };
        self.calls.push(format!(
            "{}::{}({argument})",
            function.module, function.name
        ));
        match function.name.as_str() {
            "spawn" => Ok(crate::RunValue::Int(7)),
            _ => Err(format!("{} is not granted", function.name)),
        }
    }
}

#[test]
fn a_run_sends_bodyless_host_functions_to_the_host() {
    let mut session = Session::new();
    session.set_host_api(engine(WORLD)).unwrap();
    let package = script(&mut session, SCRIPT);
    assert_eq!(codes(&session, package), Vec::<&str>::new());
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let mut host = Recorder {
        calls: Vec::new(),
        ops: &["world.spawn"],
    };
    let result = snapshot
        .run(
            package,
            file,
            "main",
            Vec::new(),
            &mut host,
            crate::RunLimits::default(),
        )
        .unwrap();
    assert_eq!(result, Ok(crate::RunValue::Int(7)));
    assert_eq!(host.calls, ["engine::world::spawn(Player(name: \"ada\"))"]);
    let declared = snapshot.declared_ops(package).unwrap();
    assert!(
        declared.iter().any(|op| op.name == "world.spawn"),
        "{declared:?}"
    );
    drop(snapshot);

    let refused = script(
        &mut session,
        indoc! {r#"
            #![scope::import(engine::world, members: [despawn])]

            fn main() -> Int { despawn(1) }
        "#},
    );
    let snapshot = session.snapshot();
    let file = snapshot.package_files(refused)[0];
    let result = snapshot
        .run(
            refused,
            file,
            "main",
            Vec::new(),
            &mut Recorder {
                calls: Vec::new(),
                ops: &["world.spawn"],
            },
            crate::RunLimits::default(),
        )
        .unwrap();
    assert_eq!(
        result,
        Err(crate::RunError::MissingOps(vec!["world.despawn".into()]))
    );
}

#[test]
fn vm_calls_resolved_overloads_across_modules() {
    let mut session = Session::new();
    let root = VfsPath::in_memory("/demo");
    let manifest = session.set_file_text(
        VfsPath::in_memory("/demo/package.nv"),
        "#![project::package(demo)]\n".into(),
    );
    let main = session.set_file_text(
        VfsPath::in_memory("/demo/src/main.nv"),
        indoc! {r#"
            #![scope::import(demo::left, as: left)]
            #![scope::import(demo::right, as: right)]

            fn main() -> Int {
                add(add(left::pick(1), left::pick("x")), right::pick(1))
            }
        "#}
        .into(),
    );
    let left = session.set_file_text(
        VfsPath::in_memory("/demo/src/left.nv"),
        indoc! {r#"
            pub fn pick(_ value: Int) -> Int { add(value, 10) }
            pub fn pick(_ value: String) -> Int { 20 }
        "#}
        .into(),
    );
    let right = session.set_file_text(
        VfsPath::in_memory("/demo/src/right.nv"),
        indoc! {r#"
            pub fn pick(_ value: Int) -> Int { add(value, 30) }
        "#}
        .into(),
    );
    let package = session.set_package(
        root,
        PackageKind::User,
        Some(manifest),
        vec![left, main, right],
    );
    let snapshot = session.snapshot();
    let diagnostics = snapshot.diagnostics(package, main).unwrap().unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let mut host = Recorder {
        calls: Vec::new(),
        ops: &[],
    };
    let limits = crate::RunLimits::default();
    let vm = snapshot
        .run(package, main, "main", Vec::new(), &mut host, limits)
        .unwrap();
    assert_eq!(vm, Ok(crate::RunValue::Int(62)));
}

#[test]
fn vm_dispatches_same_named_host_functions_by_module() {
    let mut session = Session::new();
    session
        .set_host_api(vec![HostPackageSource {
            name: "engine".into(),
            modules: ["left", "right"]
                .into_iter()
                .map(|path| HostModuleSource {
                    path: path.into(),
                    text: "pub fn spawn(_ id: Int) -> Int;\n".into(),
                })
                .collect(),
        }])
        .unwrap();
    let package = script(
        &mut session,
        indoc! {r#"
            #![scope::import(engine::left, as: left)]
            #![scope::import(engine::right, as: right)]

            fn main() -> Int { add(left::spawn(1), right::spawn(2)) }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::<&str>::new());
    let snapshot = session.snapshot();
    let mut host = Recorder {
        calls: Vec::new(),
        ops: &["left.spawn", "right.spawn"],
    };
    let result = snapshot
        .run(
            package,
            snapshot.package_files(package)[0],
            "main",
            Vec::new(),
            &mut host,
            crate::RunLimits::default(),
        )
        .unwrap();
    assert_eq!(result, Ok(crate::RunValue::Int(14)));
    assert_eq!(
        host.calls,
        ["engine::left::spawn(1)", "engine::right::spawn(2)"]
    );
}

#[test]
fn vm_runs_the_host_iterator_protocol() {
    use crate::{CallableKey, Host, RunLimits, RunValue};

    struct LineHost {
        remaining: usize,
        calls: Vec<String>,
    }

    impl Host for LineHost {
        fn implemented_ops(&self) -> &[&str] {
            &["lines.open_lines", "lines.next"]
        }

        fn call(
            &mut self,
            function: &CallableKey,
            arguments: Vec<RunValue>,
        ) -> Result<RunValue, String> {
            self.calls.push(function.name.clone());
            match (function.name.as_str(), arguments.as_slice()) {
                ("open_lines", [RunValue::String(address)]) if address == "test" => {
                    Ok(RunValue::Record {
                        name: "LineReader".into(),
                        fields: Vec::new(),
                    })
                }
                ("next", [RunValue::Record { name, .. }]) if name == "LineReader" => {
                    if self.remaining == 0 {
                        Ok(RunValue::Variant {
                            owner: None,
                            name: "None".into(),
                            arguments: Vec::new(),
                        })
                    } else {
                        self.remaining -= 1;
                        Ok(RunValue::Variant {
                            owner: None,
                            name: "Some".into(),
                            arguments: vec![(None, RunValue::String("line".into()))],
                        })
                    }
                }
                _ => Err(format!("unexpected host call: {function:?} {arguments:?}")),
            }
        }
    }

    let mut session = Session::new();
    session
        .set_host_api(vec![HostPackageSource {
            name: "net".into(),
            modules: vec![HostModuleSource {
                path: "lines".into(),
                text: include_str!("../../../examples/host/net/lines.nv").into(),
            }],
        }])
        .unwrap();
    let package = script(
        &mut session,
        include_str!("../../../examples/host/scripts/count_lines.nv"),
    );
    assert_eq!(codes(&session, package), Vec::<&str>::new());
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let mut host = LineHost {
        remaining: 2,
        calls: Vec::new(),
    };
    let value = snapshot
        .run(
            package,
            file,
            "count_lines",
            vec![RunValue::String("test".into())],
            &mut host,
            RunLimits::default(),
        )
        .unwrap();
    assert_eq!(value, Ok(RunValue::Int(2)));
    assert_eq!(host.calls, ["open_lines", "next", "next", "next"]);
}

#[test]
fn vm_passes_map_values_to_and_from_hosts() {
    use crate::{CallableKey, Host, RunLimits, RunValue};

    struct Echo;
    impl Host for Echo {
        fn implemented_ops(&self) -> &[&str] {
            &["world.echo"]
        }

        fn call(
            &mut self,
            function: &CallableKey,
            arguments: Vec<RunValue>,
        ) -> Result<RunValue, String> {
            assert_eq!(function.name, "echo");
            let [argument]: [RunValue; 1] =
                arguments.try_into().map_err(|_| "expected one argument")?;
            assert!(matches!(argument, RunValue::Map(_)));
            Ok(argument)
        }
    }

    let mut session = Session::new();
    session
        .set_host_api(engine(
            "pub fn echo(_ value: HashMap<String, Int>) -> HashMap<String, Int>;",
        ))
        .unwrap();
    let package = script(
        &mut session,
        indoc! {r#"
        #![scope::import(engine::world, members: [echo])]

        fn main(_ value: HashMap<String, Int>) -> HashMap<String, Int> {
            echo(value)
        }
    "#},
    );
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let map = RunValue::Map(vec![(RunValue::String("key".into()), RunValue::Int(42))]);
    let limits = RunLimits::default();
    let vm = snapshot
        .run(package, file, "main", vec![map.clone()], &mut Echo, limits)
        .unwrap();
    assert_eq!(vm, Ok(map));
}

#[test]
fn vm_reports_fuel_depth_and_value_limits() {
    use crate::{RunError, RunLimits};

    for (source, limits, reason) in [
        (
            "fn main() -> Unit { while true {} }",
            RunLimits {
                fuel: 100,
                ..RunLimits::default()
            },
            "fuel",
        ),
        (
            indoc! {"
                fn recurse(_ n: Int) -> Int { add(1, recurse(add(n, 1))) }
                fn main() -> Int { recurse(0) }
            "},
            RunLimits {
                depth: 100,
                ..RunLimits::default()
            },
            "depth",
        ),
        (
            indoc! {r#"
                #![scope::import(nv::op, members: [concat])]

                fn main() -> String {
                    grow("x", 21)
                }

                fn grow(_ text: String, _ count: Int) -> String {
                    if less_than(0, count) {
                        grow(concat(text, text), subtract(count, 1))
                    } else {
                        text
                    }
                }
            "#},
            RunLimits::default(),
            "value size",
        ),
    ] {
        let mut session = Session::new();
        let package = script(&mut session, source);
        assert_eq!(codes(&session, package), Vec::<&str>::new());
        let snapshot = session.snapshot();
        let file = snapshot.package_files(package)[0];
        let mut host = Recorder {
            calls: Vec::new(),
            ops: &[],
        };
        let vm = snapshot
            .run(package, file, "main", Vec::new(), &mut host, limits)
            .unwrap();
        assert_eq!(vm, Err(RunError::Limit(reason)));
    }
}

#[test]
fn comptime_call_only_checks_a_default_when_it_is_omitted() {
    check_caller_phase_default(true);
    check_caller_phase_default(false);
}

fn check_caller_phase_default(marked: bool) {
    use crate::{CallableKey, Host, RunLimits, RunValue};

    struct Clock {
        calls: usize,
    }

    impl Host for Clock {
        fn implemented_ops(&self) -> &[&str] {
            &["clock.read"]
        }

        fn call(
            &mut self,
            function: &CallableKey,
            arguments: Vec<RunValue>,
        ) -> Result<RunValue, String> {
            assert_eq!(function.name, "read");
            assert!(arguments.is_empty());
            self.calls += 1;
            Ok(RunValue::Int(17))
        }
    }

    let mut session = Session::new();
    session
        .set_host_api(vec![HostPackageSource {
            name: "engine".into(),
            modules: vec![HostModuleSource {
                path: "clock".into(),
                text: "pub fn read() -> Int;".into(),
            }],
        }])
        .unwrap();
    let source = indoc! {r#"
        #![scope::import(engine::clock, members: [read])]

        #[meta::comptime]
        fn choice(value: Int = read()) -> Int { value }

        attribute verified(_ value: Int) -> Int { value }

        #[verified(choice(value: 7))]
        fn main() -> Int { choice() }
    "#};
    let source = if marked {
        source.to_owned()
    } else {
        source.replace("#[meta::comptime]\n", "")
    };
    let package = script(&mut session, &source);
    assert!(codes(&session, package).is_empty());
    let file = {
        let snapshot = session.snapshot();
        let file = snapshot.package_files(package)[0];
        let mut host = Clock { calls: 0 };
        assert_eq!(
            snapshot
                .run(
                    package,
                    file,
                    "main",
                    Vec::new(),
                    &mut host,
                    RunLimits::default()
                )
                .unwrap(),
            Ok(RunValue::Int(17))
        );
        assert_eq!(host.calls, 1);
        file
    };
    let edited = source.replace("choice(value: 7)", "choice()");
    assert_eq!(
        session.set_file_text(VfsPath::in_memory("/scripts/main.nv"), edited.into()),
        file
    );
    let diagnostics = session
        .snapshot()
        .diagnostics(package, file)
        .unwrap()
        .unwrap();
    let [error] = diagnostics.as_slice() else {
        panic!("expected the omitted default diagnostic: {diagnostics:?}");
    };
    assert!(error.message.contains("runtime-only default"), "{error:?}");
}

#[test]
fn a_comptime_promise_is_checked_without_a_compile_time_caller() {
    let mut session = Session::new();
    session
        .set_host_api(vec![HostPackageSource {
            name: "engine".into(),
            modules: vec![HostModuleSource {
                path: "clock".into(),
                text: "pub fn read() -> Int;".into(),
            }],
        }])
        .unwrap();
    let source = indoc! {r#"
        #![scope::import(engine::clock, members: [read])]

        #[meta::comptime]
        fn promised() -> Int { read() }
    "#};
    let package = script(&mut session, source);
    let file = session.snapshot().package_files(package)[0];
    let check = |session: &Session, source: &str, operation: &str| {
        let diagnostics = session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap();
        let [error] = diagnostics.as_slice() else {
            panic!("expected a host operation diagnostic: {diagnostics:?}");
        };
        assert!(error.message.contains("required by `promised`"));
        assert_eq!(&source[error.span.clone()], operation);
    };
    check(&session, source, "read()");

    let edited = source
        .replace(
            "#[meta::comptime]",
            "fn indirect() -> Int { read() }\n#[meta::comptime]",
        )
        .replace(
            "promised() -> Int { read() }",
            "promised() -> Int { indirect() }",
        );
    session.set_file_text(
        VfsPath::in_memory("/scripts/main.nv"),
        edited.clone().into(),
    );
    check(&session, &edited, "indirect()");
}

#[test]
fn string_replacement_uses_the_same_intrinsic_in_both_phases() {
    let mut session = Session::new();
    let package = script(
        &mut session,
        indoc! {r#"
            literal replaced(_ source: nv::lang::literals::TextLiteral) -> String {
                nv::lang::literals::decode_text(source).replace("ña", with: "NY")
            }

            literal inserted(_ source: nv::lang::literals::TextLiteral) -> String {
                nv::lang::literals::decode_text(source).replace("", with: ".")
            }

            const REPLACED = #:replaced("mañana mañana");
            const INSERTED = #:inserted("é");

            fn main() -> Bool {
                if nv::op::equals(REPLACED, "maNYna maNYna") {
                    if nv::op::equals(INSERTED, ".é.") {
                        nv::op::equals("mañana mañana".replace("ña", with: "NY"), REPLACED)
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
        "#},
    );
    assert_eq!(codes(&session, package), Vec::<&str>::new());
    let snapshot = session.snapshot();
    let file = snapshot.package_files(package)[0];
    let result = snapshot
        .run(
            package,
            file,
            "main",
            Vec::new(),
            &mut Recorder {
                calls: Vec::new(),
                ops: &[],
            },
            crate::RunLimits::default(),
        )
        .unwrap();
    assert_eq!(result, Ok(crate::RunValue::Bool(true)));
}

#[test]
fn expected_errors_cannot_be_executed_by_a_host() {
    let mut session = Session::new();
    let package = script(
        &mut session,
        indoc! {r#"
        #[diagnostic::expect(nv::semantic::unknown_name)]
        fn main() -> Int { missing }
    "#},
    );
    assert!(codes(&session, package).is_empty());
    let snapshot = session.snapshot();
    let mut host = Recorder {
        calls: Vec::new(),
        ops: &[],
    };
    let result = snapshot
        .run(
            package,
            snapshot.package_files(package)[0],
            "main",
            vec![],
            &mut host,
            crate::RunLimits::default(),
        )
        .unwrap();
    assert!(matches!(result, Err(crate::RunError::InvalidEntry(message))
        if message.contains("nv::semantic::unknown_name")));
    assert!(host.calls.is_empty());
}
