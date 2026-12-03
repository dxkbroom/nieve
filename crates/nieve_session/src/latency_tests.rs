//! Latency probes over a generated package: how long common edits take to re-check, and which
//! queries they re-run. Ignored by default because timings need a release build:
//!
//! ```text
//! cargo test --release -p nieve_session latency -- --ignored --nocapture
//! ```

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, SourceFile, StdVfs};

const MODULES: usize = 40;
const FUNCTIONS: usize = 50;
const RUNS: usize = 20;

/// Module `module`: `FUNCTIONS` functions that call the shared function twice. Only the first
/// function uses `parameter` and `literal`, so changing them edits one signature or one body.
fn module_text(module: usize, parameter: &str, literal: usize) -> String {
    let mut text = String::from("#![scope::import(shared, members: [shared_rule])]\n\n");
    for function in 0..FUNCTIONS {
        let (parameter, literal) = if function == 0 {
            (parameter, literal)
        } else {
            ("input", 0)
        };
        let _ = writeln!(
            text,
            "pub function m{module}_f{function}({parameter}: Int) -> Int {{\n    \
             let local = shared_rule(value: {parameter});\n    \
             add(shared_rule(value: local), {literal})\n}}\n"
        );
    }
    text
}

fn shared_text(extra: bool) -> String {
    let mut text = String::from("pub function shared_rule(value: Int) -> Int {\n    value\n}\n");
    if extra {
        text.push_str("\npub function shared_extra(value: Int) -> Int {\n    value\n}\n");
    }
    text
}

struct Bench {
    session: Session,
    log: Arc<Mutex<Vec<salsa::Event>>>,
    package: PackageData,
    first: SourceFile,
}

impl Bench {
    fn new() -> Self {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
        let manifest = session.set_file_text(
            VfsPath::in_memory("/bench/package.nv"),
            "#![project::package(bench)]\n".into(),
        );
        let mut files = vec![session.set_file_text(
            VfsPath::in_memory("/bench/src/shared.nv"),
            shared_text(false).into(),
        )];
        for module in 0..MODULES {
            files.push(session.set_file_text(
                VfsPath::in_memory(format!("/bench/src/mods/m{module}.nv")),
                module_text(module, "input", 0).into(),
            ));
        }
        let first = files[1];
        let package = session.set_package(
            VfsPath::in_memory("/bench"),
            PackageKind::User,
            Some(manifest),
            files,
        );
        Self {
            session,
            log,
            package,
            first,
        }
    }

    /// Read the whole-package analysis, as hover, references and completion do, and return how
    /// long it took and which queries ran.
    fn analyze(&mut self) -> (Duration, BTreeMap<String, usize>) {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let snapshot = self.session.snapshot();
        let analysis = snapshot.analysis(self.package).unwrap();
        let elapsed = start.elapsed();
        assert!(
            analysis
                .diagnostics(nieve_analysis::FileId::new(1))
                .is_empty()
        );
        (elapsed, self.executed())
    }

    fn executed(&self) -> BTreeMap<String, usize> {
        let mut executed = BTreeMap::<String, usize>::new();
        for event in std::mem::take(&mut *self.log.lock().unwrap()) {
            if let EventKind::WillExecute { database_key } = event.kind {
                let name = salsa::Database::ingredient_debug_name(
                    &self.session.db,
                    database_key.ingredient_index(),
                );
                *executed.entry(name.into_owned()).or_default() += 1;
            }
        }
        executed
    }

    /// Check the first module and return how long it took and which queries ran.
    fn check(&mut self) -> (Duration, BTreeMap<String, usize>) {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let diagnostics = self
            .session
            .snapshot()
            .diagnostics(self.package, self.first)
            .unwrap()
            .unwrap();
        let elapsed = start.elapsed();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut executed = BTreeMap::<String, usize>::new();
        for event in std::mem::take(&mut *self.log.lock().unwrap()) {
            if let EventKind::WillExecute { database_key } = event.kind {
                let name = salsa::Database::ingredient_debug_name(
                    &self.session.db,
                    database_key.ingredient_index(),
                );
                *executed.entry(name.into_owned()).or_default() += 1;
            }
        }
        (elapsed, executed)
    }

    fn set(&mut self, path: &str, text: String) {
        self.session
            .set_file_text(VfsPath::in_memory(path), text.into());
    }
}

fn report(name: &str, samples: &[(Duration, BTreeMap<String, usize>)]) {
    let mut times: Vec<_> = samples
        .iter()
        .map(|(time, _)| time.as_secs_f64() * 1e3)
        .collect();
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    let executed = &samples.last().unwrap().1;
    let interesting: Vec<_> = executed
        .iter()
        .filter(|(name, _)| {
            matches!(
                name.as_str(),
                "package_scope"
                    | "infer_body"
                    | "function_effects"
                    | "package_analysis"
                    | "file_diagnostics"
                    | "file_model"
                    | "initializer_delegations"
                    | "item_tree"
            )
        })
        .map(|(name, count)| format!("{name}={count}"))
        .collect();
    println!(
        "{name:<28} mean {mean:8.2} ms  median {:8.2} ms  runs {}  executed: {}",
        times[times.len() / 2],
        times.len(),
        interesting.join(" ")
    );
}

#[test]
#[ignore = "timing probe; run in release with --ignored --nocapture"]
fn latency_report() {
    let mut bench = Bench::new();
    let cold = bench.check();
    report("cold check", &[cold]);

    let mut samples = Vec::new();
    for run in 1..=RUNS {
        bench.set("/bench/src/mods/m0.nv", module_text(0, "input", run));
        samples.push(bench.check());
    }
    report("edit a body", &samples);

    let mut samples = Vec::new();
    for run in 1..=RUNS {
        bench.set("/bench/src/mods/m0.nv", module_text(0, "input", run + 100));
        samples.push(bench.analyze());
    }
    report("edit a body, read analysis", &samples);

    let mut samples = Vec::new();
    for run in 1..=RUNS {
        let parameter = if run % 2 == 0 { "input" } else { "value" };
        bench.set("/bench/src/mods/m0.nv", module_text(0, parameter, 0));
        samples.push(bench.check());
    }
    report("edit a signature", &samples);

    let mut samples = Vec::new();
    for run in 1..=RUNS {
        bench.set("/bench/src/shared.nv", shared_text(run % 2 == 1));
        samples.push(bench.check());
    }
    report("add a shared function", &samples);
}

/// One file of `functions` functions, each 4 lines, plus the byte offset of the first body's
/// literal.
fn large_text(functions: usize) -> (String, usize) {
    let mut text = String::new();
    for function in 0..functions {
        let _ = writeln!(
            text,
            "pub function f{function}(input: Int) -> Int {{\n    let local = add(input, 1);\n    add(local, 0)\n}}\n"
        );
    }
    let offset = text.find("add(local, 0)").unwrap() + "add(local, ".len();
    (text, offset)
}

fn time<T>(runs: usize, mut run: impl FnMut(usize) -> T) -> (f64, f64) {
    let mut times: Vec<f64> = (0..runs)
        .map(|index| {
            let start = Instant::now();
            let _ = run(index);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    (
        times[times.len() / 2],
        times.iter().sum::<f64>() / runs as f64,
    )
}

/// What one keystroke costs in a very large file: the reparse alone, then the reparse followed by
/// a diagnostics request, for an incremental edit and for replacing the whole text (what a
/// client that sends full-document changes causes, and the fallback when an edit cannot be
/// applied incrementally).
#[test]
#[ignore = "timing probe; run in release with --ignored --nocapture"]
fn large_file_report() {
    for functions in [500, 2000, 8000] {
        let (text, offset) = large_text(functions);
        let path = VfsPath::in_memory("/large/main.nv");
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
        let file = session.set_file_text(path.clone(), text.clone().into());
        let package = session.set_package(
            VfsPath::in_memory("/large"),
            PackageKind::Detached,
            None,
            vec![file],
        );
        let check = |session: &Session| {
            let diagnostics = session
                .snapshot()
                .diagnostics(package, file)
                .unwrap()
                .unwrap();
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
        };
        let (cold, _) = time(1, |_| check(&session));
        let digit = |run: usize| char::from(b'0' + (run % 8 + 1) as u8).to_string();

        log.lock().unwrap().clear();
        session.edit_file(&path, offset..offset + 1, "7");
        check(&session);
        let mut counts = BTreeMap::<String, usize>::new();
        for event in std::mem::take(&mut *log.lock().unwrap()) {
            if let EventKind::WillExecute { database_key } = event.kind {
                let name = salsa::Database::ingredient_debug_name(
                    &session.db,
                    database_key.ingredient_index(),
                );
                *counts.entry(name.into_owned()).or_default() += 1;
            }
        }
        println!("{functions:>5} functions: one edit re-runs {counts:?}");
        let (incremental_parse, _) = time(RUNS, |run| {
            session.edit_file(&path, offset..offset + 1, &digit(run + 1));
        });
        let (incremental, _) = time(RUNS, |run| {
            session.edit_file(&path, offset..offset + 1, &digit(run));
            check(&session);
        });
        // An edit that leaves a syntax error makes `reparse` parse again from scratch, to match
        // what a fresh parse would report.
        let (broken_parse, _) = time(RUNS, |run| {
            session.edit_file(&path, offset..offset + 1, "(");
            session.edit_file(&path, offset..offset + 1, &digit(run));
        });
        let (full_parse, _) = time(RUNS, |run| {
            let mut edited = text.clone();
            edited.replace_range(offset..=offset, &digit(run + 1));
            session.set_file_text(path.clone(), edited.into());
        });
        let (full, _) = time(RUNS, |run| {
            let mut edited = text.clone();
            edited.replace_range(offset..=offset, &digit(run));
            session.set_file_text(path.clone(), edited.into());
            check(&session);
        });
        println!(
            "{functions:>5} functions {:>6} KiB  cold check {cold:7.1} ms | reparse only: incremental {incremental_parse:6.2} ms, full {full_parse:6.2} ms, broken edit and its repair {broken_parse:6.2} ms | edit + diagnostics: incremental {incremental:6.2} ms, full {full:6.2} ms",
            text.len() / 1024
        );
    }
}
