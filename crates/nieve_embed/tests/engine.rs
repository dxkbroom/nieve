//! The embedding API end to end.

use indoc::indoc;
use nieve_embed::{Engine, Error, HostCall, HostPackage, Position, Severity};

#[path = "../examples/embed.rs"]
mod embed;

const WORLD: &str = indoc! {r#"
    pub function spawn(_ name: String) -> Int;

    pub function despawn(_ id: Int) -> Int;
"#};

const JOINED: &str = indoc! {r#"
    #![scope::import(engine::world, members: [spawn])]

    function joined() -> Int { spawn("ada") }
"#};

fn engine() -> Engine {
    let mut engine = Engine::new();
    engine
        .register_host(HostPackage::new("engine").module("world", WORLD))
        .unwrap();
    engine
}

fn codes(engine: &Engine, script: &str) -> Vec<&'static str> {
    engine
        .check(script)
        .unwrap()
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}

#[test]
fn the_example_runs() {
    embed::main().unwrap();
}

#[test]
fn scripts_check_against_registered_hosts() {
    let mut engine = engine();
    engine.load("joined.nv", JOINED);
    assert_eq!(codes(&engine, "joined.nv"), Vec::<&str>::new());
    assert_eq!(
        engine.host_calls("joined.nv").unwrap(),
        [HostCall {
            package: "engine".to_owned(),
            module: "world".to_owned(),
            function: "spawn".to_owned(),
        }]
    );

    // Replacing the package changes what the script checks against.
    engine
        .register_host(
            HostPackage::new("engine")
                .module("world", WORLD.replace("_ name: String", "_ id: Int")),
        )
        .unwrap();
    assert_eq!(codes(&engine, "joined.nv"), ["nv::semantic::no_match"]);

    assert!(engine.unregister_host("engine"));
    assert!(!engine.unregister_host("engine"));
    assert!(codes(&engine, "joined.nv").contains(&"nv::semantic::import_outside_package"));
}

#[test]
fn scripts_do_not_see_each_other() {
    let mut engine = engine();
    engine.load("a.nv", "function helper() -> Int { 1 }");
    engine.load(
        "b.nv",
        indoc! {r#"
            function helper() -> Int { 2 }

            function main() -> Int { helper() }
        "#},
    );
    engine.load("c.nv", "function main() -> Int { helper() }");
    assert_eq!(codes(&engine, "a.nv"), Vec::<&str>::new());
    assert_eq!(codes(&engine, "b.nv"), Vec::<&str>::new());
    assert_eq!(codes(&engine, "c.nv"), ["nv::semantic::unknown_function"]);
    assert_eq!(
        engine.scripts().collect::<Vec<_>>(),
        ["a.nv", "b.nv", "c.nv"]
    );
}

#[test]
fn loading_again_replaces_a_script_and_unloading_removes_it() {
    let mut engine = engine();
    engine.load("main.nv", "function main() -> Int { missing() }");
    assert_eq!(
        codes(&engine, "main.nv"),
        ["nv::semantic::unknown_function"]
    );
    engine.load("main.nv", "function main() -> Int { 1 }");
    assert_eq!(codes(&engine, "main.nv"), Vec::<&str>::new());
    assert!(engine.unload("main.nv"));
    assert!(!engine.unload("main.nv"));
    assert_eq!(
        engine.check("main.nv"),
        Err(Error::UnknownScript("main.nv".to_owned()))
    );
    assert_eq!(
        engine.host_calls("main.nv").unwrap_err().to_string(),
        "no script named `main.nv` is loaded"
    );
}

#[test]
fn diagnostics_carry_spans_and_positions() {
    let mut engine = engine();
    let source = indoc! {r#"
        // héllo
        function main() -> Int {
            missing()
        }
    "#};
    engine.load("main.nv", source);
    let diagnostics = engine.check("main.nv").unwrap();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    let diagnostic = &diagnostics[0];
    assert_eq!(&source[diagnostic.span.clone()], "missing");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.is_error());
    assert_eq!(diagnostic.start, Position { line: 3, column: 5 });
    assert_eq!(
        diagnostic.end,
        Position {
            line: 3,
            column: 12
        }
    );
    assert_eq!(
        diagnostic.to_string(),
        "main.nv:3:5: error[nv::semantic::unknown_function]: unknown function `missing`"
    );

    engine.load(
        "late.nv",
        indoc! {r#"
            // é
            function main() -> Int { missing() }
        "#},
    );
    let late = engine.check("late.nv").unwrap();
    // Columns count characters, not bytes.
    assert_eq!(
        late[0].start,
        Position {
            line: 2,
            column: 26
        }
    );
}

#[test]
fn invalid_hosts_are_refused_and_keep_the_previous_api() {
    let mut engine = engine();
    engine.load("joined.nv", JOINED);
    let refused = engine.register_host(HostPackage::new("nv").module("world", WORLD));
    assert_eq!(
        refused,
        Err(Error::InvalidHost(
            "host package name `nv` is reserved for the bundled package".to_owned()
        ))
    );
    let refused = engine.register_host(HostPackage::new("engine").module("world::", WORLD));
    assert!(matches!(refused, Err(Error::InvalidHost(_))));
    assert_eq!(codes(&engine, "joined.nv"), Vec::<&str>::new());
}

#[test]
fn several_host_packages_and_nested_modules() {
    let mut engine = engine();
    engine
        .register_host(
            HostPackage::new("audio")
                .module("mixer", "pub function play(_ sound: String) -> Int;")
                .module("mixer::filters", "pub function echo(_ times: Int) -> Int;"),
        )
        .unwrap();
    engine.load(
        "show.nv",
        indoc! {r#"
            #![scope::import(engine::world, members: [spawn])]
            #![scope::import(audio::mixer, members: [play])]
            #![scope::import(audio::mixer::filters, members: [echo])]

            function show() -> Int { spawn("ada") }

            function music() -> Int { play("song") }

            function louder() -> Int { echo(music()) }
        "#},
    );
    assert_eq!(codes(&engine, "show.nv"), Vec::<&str>::new());
    let calls: Vec<_> = engine
        .host_calls("show.nv")
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        calls,
        [
            "audio::mixer::play",
            "audio::mixer::filters::echo",
            "engine::world::spawn"
        ]
    );
}

/// The host functions each script reaches, as `package::module::function` strings.
fn reached(engine: &Engine, script: &str) -> Vec<String> {
    engine
        .host_calls(script)
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn host_functions_used_as_values_count_as_reached() {
    let mut engine = engine();
    let header = "#![scope::import(engine::world, members: [spawn, despawn])]\n\n";
    let cases = [
        (
            "bound_to_a_local",
            indoc! {r#"
                function main() -> Int {
                    let action = despawn;
                    1
                }
            "#},
        ),
        (
            "passed_as_an_argument",
            indoc! {r#"
                function apply(_ action: Int) -> Int { 1 }

                function main() -> Int { apply(despawn) }
            "#},
        ),
        (
            "returned",
            indoc! {r#"
                function main() -> Int { despawn }
            "#},
        ),
        (
            "stored_in_a_field",
            indoc! {r#"
                struct Holder { action: Int }

                function main() -> Holder { Holder(action: despawn) }
            "#},
        ),
        (
            "through_the_script's_own_function",
            indoc! {r#"
                function pick() -> Int { despawn }

                function main() -> Int { pick() }
            "#},
        ),
        (
            "in_a_parameter_default",
            indoc! {r#"
                function main(action: Int = despawn) -> Int { 1 }
            "#},
        ),
    ];
    for (name, body) in cases {
        let script = format!("{name}.nv");
        engine.load(&script, format!("{header}{body}"));
        assert_eq!(
            reached(&engine, &script),
            ["engine::world::despawn"],
            "{name}: {:?}",
            engine.check(&script).unwrap()
        );
    }
}

#[test]
fn unreachable_calls_still_count_as_reached() {
    let mut engine = engine();
    engine.load(
        "early.nv",
        indoc! {r#"
            #![scope::import(engine::world, members: [despawn])]

            struct Stop {}

            function main() -> Int throws Stop {
                throw(Stop());
                despawn(1)
            }
        "#},
    );
    assert_eq!(reached(&engine, "early.nv"), ["engine::world::despawn"]);
}

#[test]
fn an_overloaded_host_function_used_as_a_value_reaches_every_overload() {
    let mut engine = Engine::new();
    engine
        .register_host(HostPackage::new("audio").module(
            "mixer",
            indoc! {r#"
                pub function play(_ sound: String) -> Int;

                pub function play(_ volume: Int) -> Int;

                pub function stop() -> Int;
            "#},
        ))
        .unwrap();
    engine.load(
        "show.nv",
        indoc! {r#"
            #![scope::import(audio::mixer, members: [play, stop])]

            function apply(_ action: Int) -> Int { 1 }

            function main() -> Int { apply(play) }
        "#},
    );
    // Both overloads are reached; the engine lists the name once.
    assert_eq!(reached(&engine, "show.nv"), ["audio::mixer::play"]);
}

#[test]
fn checks_the_complete_route_script_and_reports_the_host_iterator_method() {
    let host = include_str!("../../../examples/host/net/lines.nv");
    let script = include_str!("../../../examples/host/scripts/routes.nv");
    let mut engine = Engine::new();
    engine
        .register_host(HostPackage::new("net").module("lines", host))
        .unwrap();
    engine.load("routes.nv", script);
    assert_eq!(engine.check("routes.nv").unwrap(), []);
    let calls: Vec<_> = engine
        .host_calls("routes.nv")
        .unwrap()
        .into_iter()
        .map(|call| call.to_string())
        .collect();
    assert_eq!(
        calls,
        [
            "net::lines::next",
            "net::lines::open_lines",
            "net::lines::parse_line",
            "net::lines::record",
        ]
    );
}

/// Answers `spawn` with the next id and records every host call.
struct Recorder {
    calls: Vec<String>,
    next: i64,
    ops: &'static [&'static str],
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            next: 0,
            ops: &["world.spawn"],
        }
    }
}

impl nieve_embed::Host for Recorder {
    fn implemented_ops(&self) -> &[&str] {
        self.ops
    }

    fn call(
        &mut self,
        function: &nieve_embed::CallableKey,
        arguments: Vec<nieve_embed::RunValue>,
    ) -> Result<nieve_embed::RunValue, String> {
        let shown: Vec<String> = arguments.iter().map(ToString::to_string).collect();
        self.calls.push(format!(
            "{}::{}({})",
            function.module,
            function.name,
            shown.join(", ")
        ));
        match function.name.as_str() {
            "spawn" => {
                self.next += 1;
                Ok(nieve_embed::RunValue::Int(self.next))
            }
            other => Err(format!("{other} is not granted")),
        }
    }
}

#[test]
fn a_loaded_script_is_called_repeatedly_and_its_host_calls_reach_the_host() {
    use nieve_embed::{RunError, RunLimits, RunValue};

    let mut engine = engine();
    engine.load("joined.nv", JOINED);
    let mut host = Recorder::default();
    for expected in 1..=3 {
        let value = engine
            .call(
                "joined.nv",
                "joined",
                Vec::new(),
                &mut host,
                RunLimits::default(),
            )
            .unwrap();
        assert_eq!(value, RunValue::Int(expected));
    }
    assert_eq!(host.calls, ["engine::world::spawn(ada)"; 3]);

    // Reloading the script changes what the same engine runs.
    engine.load("joined.nv", JOINED.replace("\"ada\"", "\"grace\""));
    engine
        .call(
            "joined.nv",
            "joined",
            Vec::new(),
            &mut host,
            RunLimits::default(),
        )
        .unwrap();
    assert_eq!(host.calls[3], "engine::world::spawn(grace)");

    // A refused host call ends the run with the host's message.
    engine.load(
        "leave.nv",
        indoc! {r#"
            #![scope::import(engine::world, members: [despawn])]

            function leave() -> Int { despawn(1) }
        "#},
    );
    assert_eq!(
        engine.call(
            "leave.nv",
            "leave",
            Vec::new(),
            &mut host,
            RunLimits::default()
        ),
        Err(Error::Run(RunError::MissingOps(vec![
            "world.despawn".into()
        ])))
    );

    // A script with errors does not run.
    engine.load("broken.nv", "function main() -> Int { missing() }\n");
    assert_eq!(
        engine.call(
            "broken.nv",
            "main",
            Vec::new(),
            &mut host,
            RunLimits::default()
        ),
        Err(Error::Invalid {
            script: "broken.nv".into(),
            errors: 1
        })
    );
}

#[test]
fn the_syntax_tree_of_a_loaded_script_is_printable() {
    let mut engine = engine();
    engine.load("joined.nv", JOINED);
    let tree = engine.syntax_tree("joined.nv").unwrap();
    assert!(tree.contains("function_declaration"), "{tree}");
}

#[test]
fn compiled_scripts_match_embedding_and_argv_behavior() {
    use nieve_embed::{RunLimits, RunValue};

    let mut engine = engine();
    engine.load("joined.nv", JOINED);
    engine.load(
        "argument_count.nv",
        indoc! {r#"
            function main(args: List<String>) -> Int {
                var count = 0;
                for _ in args { count = add(count, 1); }
                count
            }
        "#},
    );
    let mut vm_host = Recorder::default();
    let arguments = vec!["a".into(), "b".into()];
    assert_eq!(
        engine.call(
            "argument_count.nv",
            "main",
            arguments,
            &mut vm_host,
            RunLimits::default()
        ),
        Ok(RunValue::Int(2))
    );
}

#[test]
fn the_count_lines_example_pulls_host_items_until_the_stream_ends() {
    use nieve_embed::{CallableKey, Host, RunLimits, RunValue};

    #[derive(Default)]
    struct Lines {
        yielded: usize,
        calls: Vec<String>,
    }

    impl Host for Lines {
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
                    let (name, arguments) = if self.yielded < 2 {
                        self.yielded += 1;
                        ("Some", vec![(None, RunValue::String("line".into()))])
                    } else {
                        ("None", Vec::new())
                    };
                    Ok(RunValue::Variant {
                        name: name.into(),
                        arguments,
                    })
                }
                _ => Err(format!(
                    "unexpected host operation: {function:?} {arguments:?}"
                )),
            }
        }
    }

    let mut engine = Engine::new();
    engine
        .register_host(
            HostPackage::new("net")
                .module("lines", include_str!("../../../examples/host/net/lines.nv")),
        )
        .unwrap();
    engine.load(
        "count_lines.nv",
        concat!(
            include_str!("../../../examples/host/scripts/count_lines.nv"),
            "\nfunction main() -> Int throws IoError { count_lines(\"test\") }\n",
        ),
    );

    let mut host = Lines::default();
    assert_eq!(
        engine
            .call(
                "count_lines.nv",
                "main",
                Vec::new(),
                &mut host,
                RunLimits::default(),
            )
            .unwrap(),
        RunValue::Int(2),
    );
    assert_eq!(host.calls, ["open_lines", "next", "next", "next"]);
}

#[test]
fn named_function_values_can_be_called_by_generic_helpers() {
    use nieve_embed::{RunLimits, RunValue};

    let mut engine = Engine::new();
    engine.load(
        "callback.nv",
        indoc! {r#"
            function add_one(_ value: Int) -> Int { add(value, 1) }

            function apply<T>(_ action: function(_ value: T) -> T, _ value: T) -> T {
                action(value)
            }

            function main() -> Int { apply(add_one, 41) }
        "#},
    );
    let value = engine
        .call(
            "callback.nv",
            "main",
            Vec::new(),
            &mut Recorder::default(),
            RunLimits::default(),
        )
        .unwrap();
    assert_eq!(value, RunValue::Int(42));
}

#[test]
fn the_load_config_example_reads_and_parses_through_the_host() {
    use nieve_embed::{CallableKey, Host, RunLimits, RunValue};

    #[derive(Default)]
    struct Files {
        calls: Vec<String>,
    }

    impl Host for Files {
        fn implemented_ops(&self) -> &[&str] {
            &["io.read_file", "io.parse_config"]
        }

        fn call(
            &mut self,
            function: &CallableKey,
            arguments: Vec<RunValue>,
        ) -> Result<RunValue, String> {
            self.calls.push(function.name.clone());
            match (function.name.as_str(), arguments.as_slice()) {
                ("read_file", [RunValue::String(path)]) if path == "config.nv" => {
                    Ok(RunValue::String("config contents".into()))
                }
                ("parse_config", [RunValue::String(text)]) if text == "config contents" => {
                    Ok(RunValue::Record {
                        name: "Config".into(),
                        fields: vec![("path".into(), RunValue::String("config.nv".into()))],
                    })
                }
                _ => Err(format!("unexpected host call: {function:?} {arguments:?}")),
            }
        }
    }

    let mut engine = Engine::new();
    engine
        .register_host(
            HostPackage::new("files")
                .module("io", include_str!("../../../examples/host/files/io.nv")),
        )
        .unwrap();
    engine.load(
        "load_config.nv",
        concat!(
            include_str!("../../../examples/host/scripts/load_config.nv"),
            "\nfunction main() -> Result<Config, Report<StartupFailed>> { load(\"config.nv\") }\n",
        ),
    );

    let mut host = Files::default();
    let value = engine
        .call(
            "load_config.nv",
            "main",
            Vec::new(),
            &mut host,
            RunLimits::default(),
        )
        .unwrap();
    assert_eq!(
        value,
        RunValue::Variant {
            name: "Ok".into(),
            arguments: vec![(
                None,
                RunValue::Record {
                    name: "Config".into(),
                    fields: vec![("path".into(), RunValue::String("config.nv".into()))],
                }
            )],
        }
    );
    assert_eq!(host.calls, ["read_file", "parse_config"]);
}

#[test]
fn report_mapping_changes_the_typed_error_and_rethrows_it() {
    use nieve_embed::{RunLimits, RunValue};

    let mut engine = Engine::new();
    engine.load(
        "report.nv",
        indoc! {r#"
            struct Missing {}
            struct BootFailed { message: String }

            function read() -> Int throws Missing { throw(Missing()) }

            function boot_failed(_ report: Report<Missing>) -> Report<BootFailed> {
                report.change_context(BootFailed(message: "boot failed")).attach("startup")
            }

            function main() -> String {
                let attempted = try(try_report(read()).map_err(boot_failed).or_throw());
                match attempted {
                    .Ok(_) -> "unexpected success",
                    .Err(error) -> error.message,
                }
            }
        "#},
    );
    let diagnostics = engine.check("report.nv").unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        engine
            .call(
                "report.nv",
                "main",
                Vec::new(),
                &mut Recorder::default(),
                RunLimits::default()
            )
            .unwrap(),
        RunValue::String("boot failed".into()),
    );
}

#[test]
fn a_module_constant_preserves_nested_typed_literal_values() {
    use nieve_embed::{RunLimits, RunValue};

    let mut engine = Engine::new();
    engine.load(
        "constant.nv",
        indoc! {r#"
            struct Bundle {
                labels: List<String>,
            }

            literal bundle(_ source: nv::lang::literals::TextLiteral) -> Bundle {
                Bundle(labels: [nv::lang::literals::decode_text(source), "stable"])
            }

            const BUNDLE = #:bundle("decoded");

            function main() -> Bundle { BUNDLE }
        "#},
    );
    let diagnostics = engine.check("constant.nv").unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let value = engine
        .call(
            "constant.nv",
            "main",
            Vec::new(),
            &mut Recorder::default(),
            RunLimits::default(),
        )
        .unwrap();
    assert_eq!(
        value,
        RunValue::Record {
            name: "Bundle".into(),
            fields: vec![(
                "labels".into(),
                RunValue::List(vec![
                    RunValue::String("decoded".into()),
                    RunValue::String("stable".into()),
                ])
            )],
        },
    );
}

#[test]
fn the_checker_names_a_non_materializable_constant_member() {
    let mut engine = Engine::new();
    engine.load(
        "constant.nv",
        indoc! {r#"
            struct Bundle {
                metadata: nv::lang::resources::CodeObject,
            }

            literal bundle(_ source: nv::lang::literals::TextLiteral) -> Bundle {
                Bundle(metadata: nv::lang::resources::module(nv::lang::literals::decode_text(source)))
            }

            const BUNDLE = #:bundle("source");

            function main() -> Bundle { BUNDLE }
        "#},
    );
    let diagnostics = engine.check("constant.nv").unwrap();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].message.contains("BUNDLE.metadata"),
        "{diagnostics:?}"
    );
}
