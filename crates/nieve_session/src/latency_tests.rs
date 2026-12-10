//! Latency probes over a generated package: how long common edits take to re-check, and which
//! queries they re-run. Ignored by default because timings need a release build:
//!
//! ```text
//! mise run bench:incremental
//! ```
//!
//! Stack `#59` landed stable item-relative `infer_body` caches (merge `492115b`). Stack `#60`
//! assembly trims clone work: at 8,000 functions (release, with diagnostics) measured targets are
//! cold check ≈ 253 ms (still 8,000 `infer_body` reads, no full-model clones on check), body edit
//! ≈ 66 ms (`infer_body` = 1), append ≈ 236 ms (`infer_body` = 1). Assembly probes
//! (`assembly_probe` feature, on for `bench:incremental`). `file_model` uses cached
//! `body_projected_model` so IDE reads project one body per edit, not every declaration.
//! record `file_diagnostics` / `file_model` clone and `project_body_spans` counts. Re-run
//! `large_file_report` after changes and update the summary at the end of its output.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    ops::Range,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use indoc::{formatdoc, indoc};
use nieve_base::VfsPath;
use salsa::{EventKind, plumbing::AsId};

use super::{
    FilePosition, PackageData, PackageKind, Session, SourceFile, StdVfs, scope_tests::executed,
};

type Sample = (Duration, BTreeMap<String, usize>);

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
    fn analyze(&mut self) -> Sample {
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

    fn hover(&self, whole_package: bool) -> Sample {
        let snapshot = self.session.snapshot();
        let offset = snapshot
            .text(self.first)
            .find("shared_rule(value:")
            .unwrap();
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let symbol = if whole_package {
            snapshot
                .analysis(self.package)
                .unwrap()
                .symbol_at(nieve_analysis::FileId::new(1), offset)
                .map(|(_, symbol)| symbol)
        } else {
            snapshot
                .symbol_at(FilePosition {
                    package: self.package,
                    file: self.first,
                    offset,
                })
                .unwrap()
                .map(|(_, symbol)| symbol)
        };
        let elapsed = start.elapsed();
        assert!(symbol.is_some());
        (elapsed, self.executed())
    }

    fn executed(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::<String, usize>::new();
        for query in executed(&self.session, &self.log) {
            *counts.entry(query).or_default() += 1;
        }
        counts
    }

    /// Check the first module and return how long it took and which queries ran.
    fn check(&mut self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let diagnostics = self.diagnostics();
        let elapsed = start.elapsed();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        (elapsed, self.executed())
    }

    fn set(&mut self, path: &str, text: String) {
        self.session
            .set_file_text(VfsPath::in_memory(path), text.into());
    }
}

fn mean_ms(samples: &[Sample]) -> f64 {
    samples
        .iter()
        .map(|(time, _)| time.as_secs_f64() * 1e3)
        .sum::<f64>()
        / samples.len() as f64
}

fn infer_body_count(samples: &[Sample]) -> usize {
    samples
        .last()
        .and_then(|(_, counts)| counts.get("infer_body").copied())
        .unwrap_or(0)
}

#[cfg(feature = "assembly_probe")]
fn report_assembly_counts(
    name: &str,
    clones: usize,
    projections: usize,
    diagnostic_projections: usize,
) {
    println!(
        "{name:<28} body_model_clone={clones:<6}  project_body_spans={projections}  \
         project_body_diagnostic_spans={diagnostic_projections}"
    );
}

#[cfg(feature = "assembly_probe")]
impl Bench {
    fn package_scope_pass(&self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let snapshot = self.session.snapshot();
        nieve_analysis::db::probe_package_scope(&snapshot.db, self.package);
        (start.elapsed(), self.executed())
    }

    fn file_diagnostics_pass(&self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let snapshot = self.session.snapshot();
        let _ = nieve_analysis::db::file_diagnostics(&snapshot.db, self.package, self.first);
        (start.elapsed(), self.executed())
    }

    fn file_model_pass(&self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let snapshot = self.session.snapshot();
        nieve_analysis::db::probe_file_model(&snapshot.db, self.package, self.first);
        (start.elapsed(), self.executed())
    }

    fn check_with_assembly_counts(&mut self) -> (Sample, usize, usize, usize) {
        nieve_analysis::assembly_probe::reset();
        let sample = self.check();
        (
            sample,
            nieve_analysis::assembly_probe::body_model_clones(),
            nieve_analysis::assembly_probe::project_body_spans_calls(),
            nieve_analysis::assembly_probe::project_body_diagnostic_spans_calls(),
        )
    }

    fn timed_check(&mut self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let diagnostics = self.diagnostics();
        let elapsed = start.elapsed();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        (elapsed, self.executed())
    }

    /// After a warm session, apply one append item and compare `package_scope` to full check.
    fn append_scope_vs_check(&mut self, path: &VfsPath, offset: usize) -> (Sample, Sample) {
        let item = "pub function probe_scope_attrib() -> Int { 1 }\n\n";
        let edit = Edit {
            offset,
            before: "",
            after: item,
        };
        self.check();
        edit.apply(self, path);
        let scope = self.package_scope_pass();
        let check = self.timed_check();
        edit.reset(self, path);
        self.check();
        (scope, check)
    }
}

fn report(name: &str, samples: &[Sample]) {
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
                "ast_file"
                    | "item_ast"
                    | "package_scope"
                    | "module_scope"
                    | "function_signature"
                    | "function_body"
                    | "infer_body"
                    | "function_effects"
                    | "package_analysis"
                    | "body_file_diagnostics"
                    | "body_projected_model"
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

#[test]
#[ignore = "timing probe; run with mise run bench:incremental"]
fn first_hover_report() {
    for (name, whole_package) in [
        ("first hover, package model", true),
        ("first hover, file models", false),
    ] {
        let mut bench = Bench::new();
        bench.hover(whole_package);
        let samples: Vec<_> = (1..=RUNS)
            .map(|run| {
                bench.set("/bench/src/mods/m0.nv", module_text(0, "input", run));
                bench.hover(whole_package)
            })
            .collect();
        report(name, &samples);
    }
}

/// The first function has three callers and the last one can be renamed without breaking a
/// reference. The remaining bodies exercise ordinary parameter and operator resolution.
fn large_text(functions: usize) -> String {
    let mut text = String::from(indoc! {r#"
        pub function seed() -> Int {
            0
        }

    "#});
    for function in 1..functions {
        let result = if function <= 3 { "seed()" } else { "0" };
        text.push_str(&formatdoc! {r#"
            pub function f{function}(input: Int) -> Int {{
                let local = add(input, 1);
                add(local, {result})
            }}

        "#});
    }
    text
}

/// The 8,000-function input with one interpolated literal of three holes in each body.
fn large_interpolation_text(functions: usize) -> String {
    let mut text = String::new();
    for function in 0..functions {
        text.push_str(&formatdoc! {r#"
            pub function f{function}(input: Int) -> String {{
                let local = add(input, 1);
                "a \(input) b \(local, width: 4) c \({function})"
            }}

        "#});
    }
    text
}

struct Edit<'a> {
    offset: usize,
    before: &'a str,
    after: &'a str,
}

impl Edit<'_> {
    fn range(&self, current: &str) -> Range<usize> {
        self.offset..self.offset + current.len()
    }

    fn apply(&self, bench: &mut Bench, path: &VfsPath) {
        assert_eq!(
            bench
                .session
                .edit_file(path, self.range(self.before), self.after),
            Some(bench.first)
        );
    }

    fn reset(&self, bench: &mut Bench, path: &VfsPath) {
        assert_eq!(
            bench
                .session
                .edit_file(path, self.range(self.after), self.before),
            Some(bench.first)
        );
    }
}

impl Bench {
    fn large(path: &VfsPath, text: &str) -> Self {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
        let first = session.set_file_text(path.clone(), text.into());
        let package = session.set_package(
            VfsPath::in_memory("/large"),
            PackageKind::Detached,
            None,
            vec![first],
        );
        Self {
            session,
            log,
            package,
            first,
        }
    }

    fn diagnostics(&self) -> Vec<nieve_base::Diagnostic> {
        self.session
            .snapshot()
            .diagnostics(self.package, self.first)
            .unwrap()
            .unwrap()
    }

    /// Re-run only the package declaration pass on a warm session.
    fn declaration_pass(&self) -> Sample {
        self.log.lock().unwrap().clear();
        let start = Instant::now();
        let snapshot = self.session.snapshot();
        let _ = nieve_analysis::db::package_functions(&snapshot.db, self.package);
        (start.elapsed(), self.executed())
    }

    fn edit_samples(&mut self, path: &VfsPath, edit: &Edit<'_>) -> Vec<Sample> {
        (0..RUNS)
            .map(|_| {
                let start = Instant::now();
                edit.apply(self, path);
                let diagnostics = self.diagnostics();
                let elapsed = start.elapsed();
                assert!(diagnostics.is_empty(), "{diagnostics:?}");
                let counts = self.executed();
                edit.reset(self, path);
                self.check();
                (elapsed, counts)
            })
            .collect()
    }

    fn declaration_samples(
        &mut self,
        path: &VfsPath,
        offset: usize,
        label: &str,
        remove: bool,
    ) -> Vec<Sample> {
        let mut final_bodies = BTreeSet::new();
        let samples = (0..RUNS)
            .map(|run| {
                let item = format!("pub function probe_{label}_{run}() -> Int {{ 1 }}\n\n");
                let edit = Edit {
                    offset,
                    before: "",
                    after: &item,
                };
                if remove {
                    edit.apply(self, path);
                    self.check();
                }
                let start = Instant::now();
                if remove {
                    edit.reset(self, path);
                } else {
                    edit.apply(self, path);
                }
                let diagnostics = self.diagnostics();
                let elapsed = start.elapsed();
                assert!(diagnostics.is_empty(), "{diagnostics:?}");
                let events = std::mem::take(&mut *self.log.lock().unwrap());
                let mut counts = BTreeMap::new();
                let mut bodies = Vec::new();
                for event in events {
                    if let EventKind::WillExecute { database_key } = event.kind {
                        let name = salsa::Database::ingredient_debug_name(
                            &self.session.db,
                            database_key.ingredient_index(),
                        );
                        if name == "infer_body" {
                            bodies.push(database_key.key_index());
                        }
                        *counts.entry(name.into_owned()).or_default() += 1;
                    }
                }
                if run + 1 == RUNS {
                    let snapshot = self.session.snapshot();
                    let db = &snapshot.db;
                    let keys = nieve_analysis::db::package_functions(db, self.package)
                        .iter()
                        .map(|&function| (function.as_id(), function.key(db)))
                        .collect::<std::collections::HashMap<_, _>>();
                    for id in bodies {
                        if let Some(key) = keys.get(&id) {
                            final_bodies.insert((*key).clone());
                        }
                    }
                }
                if !remove {
                    edit.reset(self, path);
                    self.check();
                }
                (elapsed, counts)
            })
            .collect();
        let preview: Vec<_> = final_bodies
            .iter()
            .take(4)
            .map(|key| format!("{}::{}[{}]", key.module, key.name, key.overload))
            .collect();
        println!(
            "  {} body identities: {}",
            final_bodies.len(),
            preview.join(", ")
        );
        samples
    }

    fn broken_samples(&mut self, path: &VfsPath, edit: &Edit<'_>, check: bool) -> Vec<Sample> {
        (0..RUNS)
            .map(|_| {
                self.log.lock().unwrap().clear();
                let start = Instant::now();
                edit.apply(self, path);
                let broken = check.then(|| self.diagnostics());
                edit.reset(self, path);
                let repaired = check.then(|| self.diagnostics());
                let elapsed = start.elapsed();
                if let Some(diagnostics) = broken {
                    assert!(
                        diagnostics
                            .iter()
                            .any(|item| item.code.starts_with("nv::syntax::")),
                        "{diagnostics:?}"
                    );
                }
                if let Some(diagnostics) = repaired {
                    assert!(diagnostics.is_empty(), "{diagnostics:?}");
                }
                (elapsed, self.executed())
            })
            .collect()
    }
}

#[test]
#[ignore = "timing probe; compares interpolated bodies with the plain input"]
fn large_interpolation_report() {
    let functions = 8_000;
    let mut cold = |source: &str| {
        let path = VfsPath::in_memory("/large/main.nv");
        let mut times: Vec<f64> = (0..5)
            .map(|_| {
                let mut bench = Bench::large(&path, source);
                let (elapsed, _) = bench.check();
                elapsed.as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let plain = cold(&large_text(functions));
    let interpolated = cold(&large_interpolation_text(functions));
    println!(
        "cold check median: plain {plain:.2} ms, interpolated {interpolated:.2} ms ({:+.1}%)",
        (interpolated / plain - 1.0) * 100.0
    );
}

#[test]
#[ignore = "timing probe; run with mise run bench:incremental"]
fn large_file_report() {
    #[cfg(feature = "assembly_probe")]
    let mut targets_8k = None::<(
        f64,
        f64,
        usize,
        f64,
        usize,
        f64,
        usize,
        usize,
        usize,
        usize,
        usize,
        usize,
    )>;
    #[cfg(not(feature = "assembly_probe"))]
    let mut targets_8k = None::<(f64, f64, usize, f64, usize, f64, usize, usize, usize)>;
    for functions in [500, 2_000, 8_000] {
        let path = VfsPath::in_memory("/large/main.nv");
        let source = large_text(functions);
        let setup_started = Instant::now();
        let mut bench = Bench::large(&path, &source);
        let setup = setup_started.elapsed();
        let body_offset = source.find("    0").unwrap() + 4;
        let last_name = format!("f{}", functions - 1);
        println!("\n{functions} functions ({} KiB)", source.len() / 1024);
        #[cfg(feature = "assembly_probe")]
        let ((cold, counts), cold_clones, cold_projections, cold_diagnostic_projections) =
            bench.check_with_assembly_counts();
        #[cfg(not(feature = "assembly_probe"))]
        let (cold, counts) = bench.check();
        report("cold setup + check", &[(setup + cold, counts.clone())]);
        report("cold check", &[(cold, counts.clone())]);
        #[cfg(feature = "assembly_probe")]
        {
            report_assembly_counts(
                "cold check assembly",
                cold_clones,
                cold_projections,
                cold_diagnostic_projections,
            );
            report("assembly: package_scope", &[bench.package_scope_pass()]);
            report(
                "assembly: file_diagnostics",
                &[bench.file_diagnostics_pass()],
            );
            report("assembly: file_model", &[bench.file_model_pass()]);
        }
        report("warm declaration pass", &[bench.declaration_pass()]);
        let mut body_edit_samples = None;
        for (name, edit) in [
            (
                "body edit + check",
                Edit {
                    offset: body_offset,
                    before: "0",
                    after: "7",
                },
            ),
            (
                "signature edit + check",
                Edit {
                    offset: source.find("seed()").unwrap() + "seed(".len(),
                    before: "",
                    after: "extra: Int = 1",
                },
            ),
            (
                "rename item + check",
                Edit {
                    offset: source.rfind(&last_name).unwrap(),
                    before: &last_name,
                    after: "renamed",
                },
            ),
        ] {
            let samples = bench.edit_samples(&path, &edit);
            report(name, &samples);
            if functions == 8_000 && name == "body edit + check" {
                body_edit_samples = Some(samples);
            }
        }
        #[cfg(feature = "assembly_probe")]
        if functions == 8_000 {
            let (scope, check) = bench.append_scope_vs_check(&path, source.len());
            let scope_ms = scope.0.as_secs_f64() * 1e3;
            let check_ms = check.0.as_secs_f64() * 1e3;
            report("append attribution: package_scope", &[scope]);
            report("append attribution: check", &[check]);
            let share = if check_ms > 0.0 {
                scope_ms / check_ms * 100.0
            } else {
                0.0
            };
            println!(
                "append attribution (8k): package_scope {scope_ms:.1} ms; post-append check {check_ms:.1} ms \
                 ({share:.0}% in package_scope); per-function diagnostics projection dominates check"
            );
        }
        let middle_offset = source
            .find(&format!("pub function f{}(", functions / 2))
            .unwrap();
        let mut append = None;
        let mut prepend = None;
        let mut middle_samples = None;
        let mut remove_samples = None;
        for (label, offset, remove_item) in [
            ("append", source.len(), false),
            ("prepend", 0, false),
            ("middle", middle_offset, false),
            ("remove", middle_offset, true),
        ] {
            let samples = bench.declaration_samples(&path, offset, label, remove_item);
            report(&format!("{label} item + check"), &samples);
            match label {
                "append" => append = Some(samples),
                "prepend" => prepend = Some(samples),
                "middle" => middle_samples = Some(samples),
                "remove" => remove_samples = Some(samples),
                _ => {}
            }
        }

        if functions == 8_000 {
            let body_edit = body_edit_samples.as_ref().unwrap();
            let cold_ms = cold.as_secs_f64() * 1e3;
            let append_samples = append.as_ref().unwrap();
            let append_infer = infer_body_count(append_samples);
            let body_edit_ms = mean_ms(body_edit);
            let append_ms = mean_ms(append_samples);
            assert_eq!(
                append_infer, 1,
                "append must still run a single infer_body after assembly changes"
            );
            assert!(
                cold_ms <= 285.0,
                "8k cold check regressed past post-#59 baseline (~286 ms): {cold_ms:.1} ms"
            );
            assert!(
                body_edit_ms <= 95.0,
                "8k body edit regressed past stack-#60 baseline (~66 ms): {body_edit_ms:.1} ms"
            );
            assert!(
                append_ms <= 280.0,
                "8k append regressed past stack-#60 baseline (~236 ms): {append_ms:.1} ms"
            );
            #[cfg(feature = "assembly_probe")]
            {
                targets_8k = Some((
                    cold_ms,
                    mean_ms(body_edit),
                    infer_body_count(body_edit),
                    mean_ms(append_samples),
                    append_infer,
                    mean_ms(prepend.as_ref().unwrap()),
                    infer_body_count(prepend.as_ref().unwrap()),
                    infer_body_count(middle_samples.as_ref().unwrap()),
                    infer_body_count(remove_samples.as_ref().unwrap()),
                    cold_clones,
                    cold_projections,
                    cold_diagnostic_projections,
                ));
            }
            #[cfg(not(feature = "assembly_probe"))]
            {
                targets_8k = Some((
                    cold_ms,
                    mean_ms(body_edit),
                    infer_body_count(body_edit),
                    mean_ms(append_samples),
                    append_infer,
                    mean_ms(prepend.as_ref().unwrap()),
                    infer_body_count(prepend.as_ref().unwrap()),
                    infer_body_count(middle_samples.as_ref().unwrap()),
                    infer_body_count(remove_samples.as_ref().unwrap()),
                ));
            }
        }

        let broken = Edit {
            offset: body_offset,
            before: "0",
            after: "(",
        };
        report(
            "broken edit + repair parse",
            &bench.broken_samples(&path, &broken, false),
        );
        report(
            "broken edit + repair checks",
            &bench.broken_samples(&path, &broken, true),
        );
    }
    #[cfg(feature = "assembly_probe")]
    if let Some((
        cold_ms,
        body_edit_ms,
        body_edit_infer,
        append_ms,
        append_infer,
        prepend_ms,
        prepend_infer,
        middle_infer,
        remove_infer,
        cold_clones,
        cold_projections,
        cold_diagnostic_projections,
    )) = targets_8k
    {
        println!(
            "\nstable-bodies targets (8k functions, release):\n  \
             cold check {cold_ms:.0} ms (stack-#60 ~253 ms; infer baseline 202 ms)\n  \
             body edit {body_edit_ms:.0} ms, infer_body={body_edit_infer} (stack-#60 ~66 ms)\n  \
             append {append_ms:.0} ms, infer_body={append_infer} (stack-#60 ~236 ms)\n  \
             prepend {prepend_ms:.0} ms, infer_body={prepend_infer} (target 1)\n  \
             middle infer_body={middle_infer} (target 1)\n  \
             remove infer_body={remove_infer} (target 0)\n  \
             cold assembly body_model_clone={cold_clones} project_body_spans={cold_projections} \
             project_body_diagnostic_spans={cold_diagnostic_projections}"
        );
    }
    #[cfg(not(feature = "assembly_probe"))]
    if let Some((
        cold_ms,
        body_edit_ms,
        body_edit_infer,
        append_ms,
        append_infer,
        prepend_ms,
        prepend_infer,
        middle_infer,
        remove_infer,
    )) = targets_8k
    {
        println!(
            "\nstable-bodies targets (8k functions, release):\n  \
             cold check {cold_ms:.0} ms (stack-#60 ~253 ms; infer baseline 202 ms)\n  \
             body edit {body_edit_ms:.0} ms, infer_body={body_edit_infer} (stack-#60 ~66 ms)\n  \
             append {append_ms:.0} ms, infer_body={append_infer} (stack-#60 ~236 ms)\n  \
             prepend {prepend_ms:.0} ms, infer_body={prepend_infer} (target 1)\n  \
             middle infer_body={middle_infer} (target 1)\n  \
             remove infer_body={remove_infer} (target 0)"
        );
    }
}
