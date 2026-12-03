//! The embedding API end to end.

use nieve_embed::{Engine, Error, HostCall, HostPackage, Position, Severity};

#[path = "../examples/embed.rs"]
mod embed;

const WORLD: &str =
    "pub function spawn(_ name: String) -> Int;\n\npub function despawn(_ id: Int) -> Int;\n";

const JOINED: &str = "#![scope::import(engine::world, members: [spawn])]\n\nfunction joined() -> Int { spawn(\"ada\") }\n";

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
    engine.load("a.nv", "function helper() -> Int { 1 }\n");
    engine.load(
        "b.nv",
        "function helper() -> Int { 2 }\n\nfunction main() -> Int { helper() }\n",
    );
    engine.load("c.nv", "function main() -> Int { helper() }\n");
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
    engine.load("main.nv", "function main() -> Int { missing() }\n");
    assert_eq!(
        codes(&engine, "main.nv"),
        ["nv::semantic::unknown_function"]
    );
    engine.load("main.nv", "function main() -> Int { 1 }\n");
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
    let source = "// héllo\nfunction main() -> Int {\n    missing()\n}\n";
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

    engine.load("late.nv", "// é\nfunction main() -> Int { missing() }\n");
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
                .module("mixer", "pub function play(_ sound: String) -> Int;\n")
                .module(
                    "mixer::effects",
                    "pub function echo(_ times: Int) -> Int;\n",
                ),
        )
        .unwrap();
    engine.load(
        "show.nv",
        "#![scope::import(engine::world, members: [spawn])]\n#![scope::import(audio::mixer, members: [play])]\n#![scope::import(audio::mixer::effects, members: [echo])]\n\nfunction show() -> Int { spawn(\"ada\") }\n\nfunction music() -> Int { play(\"song\") }\n\nfunction louder() -> Int { echo(music()) }\n",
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
            "audio::mixer::effects::echo",
            "engine::world::spawn"
        ]
    );
}
