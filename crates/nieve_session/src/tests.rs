use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

use indoc::indoc;
use nieve_analysis::{FileId, SourceAnalysis as _, analyze_files, parse};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageData, PackageKind, Session, Snapshot, SourceFile, Vfs};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .canonicalize()
        .unwrap()
}

/// Files kept in memory, standing in for unsaved editor buffers.
struct MemoryVfs(HashMap<PathBuf, String>);

impl Vfs for MemoryVfs {
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        self.0
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}

fn detached(session: &mut Session, file: SourceFile) -> PackageData {
    session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    )
}

#[test]
fn two_spellings_of_a_package_root_are_one_package() {
    let mut session = Session::new();
    let root = examples().join("packages/basic");
    let direct = session.load_package(&root).unwrap();
    let dotted = session
        .load_package(&root.join("src/./network/../.."))
        .unwrap();
    assert_eq!(direct, dotted);
    let snapshot = session.snapshot();
    assert!(!snapshot.package_files(direct).is_empty());
    for &file in snapshot.package_files(direct) {
        assert_eq!(
            snapshot.diagnostics(direct, file).unwrap(),
            Some(Vec::new())
        );
    }
}

#[test]
fn standalone_files_match_the_one_pass_analysis() {
    let mut session = Session::new();
    let directory = examples().join("semantics/invalid");
    let mut paths: Vec<_> = std::fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "nv"))
        .collect();
    paths.sort();
    let package = session.load_detached(&directory, &paths).unwrap();
    let snapshot = session.snapshot();

    let texts: Vec<_> = paths
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    let parsed: Vec<_> = texts.iter().map(|text| parse(text).unwrap()).collect();
    let inputs: Vec<_> = parsed
        .iter()
        .zip(&texts)
        .map(|(p, t)| (p, t.as_str()))
        .collect();
    let expected = analyze_files(&inputs);
    for (index, path) in paths.iter().enumerate() {
        let file = session.load_file(path).unwrap();
        let actual = snapshot.diagnostics(package, file).unwrap().unwrap();
        assert!(!actual.is_empty(), "{}", paths[index].display());
        assert_eq!(actual, expected.diagnostics(FileId::new(index)));
    }
}

#[test]
fn unsaved_text_comes_from_the_vfs_and_edits_update_diagnostics() {
    let path = PathBuf::from("/memory/main.nv");
    let vfs = MemoryVfs(HashMap::from([(
        path.clone(),
        "function main() -> Int { 1 }".to_owned(),
    )]));
    let mut session = Session::with_vfs(Box::new(vfs));
    let file = session.load_file(&path).unwrap();
    let package = detached(&mut session, file);
    assert_eq!(
        session.snapshot().diagnostics(package, file).unwrap(),
        Some(Vec::new())
    );

    let edited = session.set_file_text(
        VfsPath::new(&path).unwrap(),
        "function main() -> Int { missing }".into(),
    );
    assert_eq!(edited, file);
    let snapshot = session.snapshot();
    let diagnostics = snapshot.diagnostics(package, file).unwrap().unwrap();
    assert_eq!(diagnostics[0].code, "nv::semantic::unknown_name");
    assert_eq!(&*snapshot.text(file), "function main() -> Int { missing }");
    assert!(snapshot.parse(file).diagnostics(&snapshot.text(file)).len() == 1);
}

#[test]
fn setting_the_same_text_does_not_reanalyze() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(MemoryVfs(HashMap::new())), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(path.clone(), "function main() -> Int { 1 }".into());
    let package = detached(&mut session, file);
    let _ = session.snapshot().analysis(package).unwrap();
    let executions = |log: &Mutex<Vec<salsa::Event>>| {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter(|event| matches!(event.kind, EventKind::WillExecute { .. }))
            .count()
    };
    assert!(executions(&log) > 0);

    session.set_file_text(path.clone(), "function main() -> Int { 1 }".into());
    let _ = session.snapshot().analysis(package).unwrap();
    assert_eq!(executions(&log), 0);

    session.set_file_text(path, "function main() -> Int { 2 }".into());
    let _ = session.snapshot().analysis(package).unwrap();
    assert!(executions(&log) > 0);
}

#[test]
fn writing_cancels_queries_on_live_snapshots() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/main.nv");
    let file = session.set_file_text(path.clone(), "function main() -> Int { 1 }".into());
    let package = detached(&mut session, file);
    let snapshot = session.snapshot();
    let (started, ready) = mpsc::channel();
    let reader = thread::spawn(move || {
        let mut sent = false;
        loop {
            match snapshot.analysis(package) {
                Ok(_) if !sent => {
                    started.send(()).unwrap();
                    sent = true;
                }
                Ok(_) => {}
                Err(cancelled) => return cancelled,
            }
        }
    });
    ready.recv().unwrap();
    // The write waits until the reader observes cancellation and drops its snapshot.
    session.set_file_text(path, "function main() -> Int { 2 }".into());
    let _cancelled = reader.join().unwrap();
    assert!(session.snapshot().analysis(package).is_ok());
}

#[test]
fn snapshots_move_across_threads() {
    fn assert_send<T: Send>() {}
    assert_send::<Snapshot>();
}

#[test]
fn edits_reparse_incrementally_and_reject_bad_ranges() {
    let mut session = Session::new();
    let path = VfsPath::in_memory("/memory/edit.nv");
    let file = session.set_file_text(path.clone(), "function main() -> Int { 1 }\n".into());
    assert_eq!(session.edit_file(&path, 25..26, "2"), Some(file));
    assert_eq!(session.edit_file(&path, 0..0, "// é\n"), Some(file));
    // Inside the two-byte `é`.
    assert_eq!(session.edit_file(&path, 4..5, "x"), None);
    assert_eq!(session.edit_file(&path, 0..1000, ""), None);
    assert_eq!(
        session.edit_file(&VfsPath::in_memory("/memory/missing.nv"), 0..0, ""),
        None
    );
    let snapshot = session.snapshot();
    let text = snapshot.text(file);
    assert_eq!(
        &*text,
        indoc! {r#"
        // é
        function main() -> Int { 2 }
    "#}
    );
    assert_eq!(
        snapshot.parse(file).pretty_tree(&text),
        parse(&text).unwrap().pretty_tree(&text)
    );
}
