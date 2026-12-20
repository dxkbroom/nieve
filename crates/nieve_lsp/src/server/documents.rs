//! Open documents on a [`Session`]: editor text overlays the files on disk, each document is
//! analyzed as part of the package whose source tree contains it, and requests read a
//! [`View`] that can move to a worker thread.

// `Uri` caches parsed parts in cells, which clippy flags in map keys. The cache never changes
// what a URI hashes or compares as, so maps keyed by `Uri` are sound.
#![allow(clippy::mutable_key_type)]

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use lsp_server::Notification;
use lsp_types::{
    Diagnostic, DiagnosticSeverity, DiagnosticTag, DidChangeTextDocumentParams,
    DidChangeWatchedFilesParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    FileChangeType, Location, NumberOrString, PublishDiagnosticsParams, Uri,
};
use nieve_analysis::{Package, ParsedSource, is_source_file};
use nieve_base::VfsPath;
use nieve_session::{
    Cancelled, FilePosition, HostPackageSource, PackageData, PackageKind, Session, Snapshot,
    SourceFile,
};
use url::Url;

use crate::{Result, position};

/// The editor's open documents and the session that analyzes them.
pub(super) struct Documents {
    session: Session,
    open: HashMap<Uri, Open>,
    pub(super) completion_snippets: bool,
}

/// An open document: its session path, its version and the unit that analyzes it.
struct Open {
    path: VfsPath,
    version: i32,
    /// The canonical root of the package whose source tree contains it, or `None` when it is
    /// analyzed on its own.
    package: Option<PathBuf>,
}

impl Default for Documents {
    fn default() -> Self {
        Self {
            session: Session::new(),
            open: HashMap::new(),
            completion_snippets: false,
        }
    }
}

/// A read-only view of the open documents for one request. Queries on it unwind with
/// [`Cancelled`] once a later change reaches the session; [`super::handle`] turns that into a
/// `ContentModified` error.
pub(super) struct View {
    snapshot: Snapshot,
    open: HashMap<Uri, (PackageData, SourceFile)>,
    uris: HashMap<SourceFile, Uri>,
    versions: HashMap<Uri, i32>,
    pub(super) completion_snippets: bool,
}

/// An open document's text and parse, borrowed from a [`View`].
#[derive(Clone, Copy)]
pub(super) struct Document<'a> {
    pub(super) text: &'a str,
    pub(super) parsed: &'a ParsedSource,
}

/// Unwind a cancelled query so that [`super::handle`] reports it.
pub(super) fn unwind<T>(result: std::result::Result<T, Cancelled>) -> T {
    result.unwrap_or_else(|cancelled| std::panic::resume_unwind(Box::new(cancelled)))
}

impl View {
    pub(super) fn get(&self, uri: &Uri) -> Option<Document<'_>> {
        let &(_, file) = self.open.get(uri)?;
        Some(self.document(file))
    }

    /// The snapshot every request reads.
    pub(super) fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// The package and file that analyze the open document `uri`.
    pub(super) fn open_file(&self, uri: &Uri) -> Option<(PackageData, SourceFile)> {
        self.open.get(uri).copied()
    }

    /// A byte offset in the open document `uri`, as analyzed within its package.
    pub(super) fn at(&self, uri: &Uri, offset: usize) -> Option<FilePosition> {
        let (package, file) = self.open_file(uri)?;
        Some(FilePosition {
            package,
            file,
            offset,
        })
    }

    /// The text of any file the session has, open or not.
    pub(super) fn text(&self, file: SourceFile) -> &str {
        self.snapshot.source_text(file)
    }

    /// Whether `file` is a module of the bundled `nv` package.
    pub(super) fn is_bundled(&self, file: SourceFile) -> bool {
        self.snapshot.bundled_source(file).is_some()
    }

    /// The protocol location of a span. Bundled modules resolve to their read-only cache copy.
    pub(super) fn location(&self, location: &nieve_session::Location) -> Option<Location> {
        if let Some(source) = self.snapshot.bundled_source(location.file) {
            let path = crate::core_cache::bundled_path(&source)?;
            let uri = Url::from_file_path(path).ok()?.as_str().parse().ok()?;
            return Some(Location::new(
                uri,
                position::lsp_range(source.text, location.span.clone()),
            ));
        }
        Some(Location::new(
            self.uri(location.file)?,
            position::lsp_range(self.text(location.file), location.span.clone()),
        ))
    }

    fn document(&self, file: SourceFile) -> Document<'_> {
        Document {
            text: self.snapshot.source_text(file),
            parsed: self.snapshot.parse(file),
        }
    }

    pub(super) fn uri(&self, file: SourceFile) -> Option<Uri> {
        if let Some(uri) = self.uris.get(&file) {
            return Some(uri.clone());
        }
        Url::from_file_path(self.snapshot.path(file).as_path())
            .ok()
            .and_then(|url| url.as_str().parse().ok())
    }

    /// Diagnostics for every open document, or `Cancelled` if the session changed meanwhile.
    pub(super) fn diagnostics(&self) -> std::result::Result<Vec<Notification>, Cancelled> {
        let mut uris: Vec<_> = self.open.keys().collect();
        uris.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        let mut notifications = Vec::new();
        for uri in uris {
            let (package, file) = self.open[uri];
            let text = self.snapshot.source_text(file);
            let diagnostics = self
                .snapshot
                .diagnostics(package, file)?
                .unwrap_or_default()
                .iter()
                .map(|diagnostic| lsp_diagnostic(text, diagnostic))
                .collect();
            notifications.push(publish(PublishDiagnosticsParams::new(
                uri.clone(),
                diagnostics,
                self.versions.get(uri).copied(),
            )));
        }
        Ok(notifications)
    }
}

impl Documents {
    pub(super) fn new(completion_snippets: bool) -> Self {
        Self {
            completion_snippets,
            ..Self::default()
        }
    }

    /// A view of the current documents for a request or a diagnostics pass.
    pub(super) fn view(&self) -> View {
        let mut open = HashMap::new();
        let mut uris = HashMap::new();
        for (uri, document) in &self.open {
            let Some(file) = self.session.file(&document.path) else {
                continue;
            };
            let root = match &document.package {
                Some(root) => VfsPath::in_memory(root),
                None => document.path.clone(),
            };
            let Some(package) = self.session.package(&root) else {
                continue;
            };
            open.insert(uri.clone(), (package, file));
            uris.insert(file, uri.clone());
        }
        View {
            snapshot: self.session.snapshot(),
            open,
            uris,
            versions: self
                .open
                .iter()
                .map(|(uri, document)| (uri.clone(), document.version))
                .collect(),
            completion_snippets: self.completion_snippets,
        }
    }

    /// Apply a document notification and return the diagnostics to publish.
    #[cfg(test)]
    pub(super) fn update(&mut self, notification: Notification) -> Result<Vec<Notification>> {
        let mut notifications = self.apply(notification)?;
        notifications.extend(unwind(self.view().diagnostics()));
        Ok(notifications)
    }

    /// Apply a document notification to the session. Returns notifications that clear the
    /// diagnostics of closed documents; the caller publishes the rest from a [`View`].
    pub(super) fn apply(&mut self, notification: Notification) -> Result<Vec<Notification>> {
        let mut notifications = Vec::new();
        match notification.method.as_str() {
            "textDocument/didOpen" => {
                let params: DidOpenTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let document = params.text_document;
                self.open(document.uri, document.text, document.version);
            }
            "textDocument/didChange" => {
                let params: DidChangeTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let uri = params.text_document.uri;
                let Some(document) = self.open.get_mut(&uri) else {
                    return Err(format!("{} is not open", uri.as_str()).into());
                };
                document.version = params.text_document.version;
                let path = document.path.clone();
                for change in params.content_changes {
                    let Some(range) = change.range else {
                        self.session.set_file_text(path.clone(), change.text.into());
                        continue;
                    };
                    let file = self
                        .session
                        .file(&path)
                        .ok_or("an open document has a session file")?;
                    let text = self.session.snapshot().text(file);
                    let start = position::byte_offset(&text, range.start)
                        .ok_or("change starts outside the document")?;
                    let end = position::byte_offset(&text, range.end)
                        .ok_or("change ends outside the document")?;
                    if start > end
                        || self
                            .session
                            .edit_file(&path, start..end, &change.text)
                            .is_none()
                    {
                        return Err("invalid change range".into());
                    }
                }
            }
            "textDocument/didClose" => {
                let params: DidCloseTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let uri = params.text_document.uri;
                if let Some(document) = self.open.remove(&uri) {
                    self.session.reload_file(&document.path);
                    match document.package {
                        Some(root) => self.sync_package(&root),
                        None => self.session.remove_package(&document.path),
                    }
                }
                notifications.push(publish(PublishDiagnosticsParams::new(
                    uri,
                    Vec::new(),
                    None,
                )));
            }
            "workspace/didChangeWatchedFiles" => {
                let params: DidChangeWatchedFilesParams =
                    serde_json::from_value(notification.params)?;
                let mut packages = Vec::new();
                for change in params.changes {
                    let Some(path) = file_path(&change.uri) else {
                        continue;
                    };
                    let Ok(path) = VfsPath::new(&path) else {
                        continue;
                    };
                    if self.open.values().any(|document| document.path == path) {
                        continue;
                    }
                    if change.typ == FileChangeType::CHANGED {
                        self.session.reload_file(&path);
                    } else if let Some(root) = package_root(path.as_path()) {
                        packages.push(root);
                    }
                }
                packages.sort();
                packages.dedup();
                for root in packages {
                    if self.session.package(&VfsPath::in_memory(&root)).is_some() {
                        self.sync_package(&root);
                    }
                }
                // Descriptor files and configuration may live outside the package using them.
                let mut roots: Vec<_> = self
                    .open
                    .values()
                    .filter_map(|document| document.package.clone())
                    .collect();
                roots.sort();
                roots.dedup();
                for root in roots {
                    if let Some(package) = self.session.package(&VfsPath::in_memory(&root)) {
                        self.sync_host_api(&root, package);
                    }
                }
            }
            _ => {}
        }
        Ok(notifications)
    }

    fn open(&mut self, uri: Uri, text: String, version: i32) {
        let (path, package) = match file_path(&uri) {
            Some(path) => (
                VfsPath::new(&path).unwrap_or_else(|_| VfsPath::in_memory(&path)),
                package_root(&path),
            ),
            None => (VfsPath::in_memory(uri.as_str()), None),
        };
        let file = self.session.set_file_text(path.clone(), text.into());
        let package = package.filter(|root| self.session.load_package(root).is_ok());
        self.open.insert(
            uri,
            Open {
                path: path.clone(),
                version,
                package: package.clone(),
            },
        );
        match package {
            Some(root) => self.sync_package(&root),
            None => {
                self.session
                    .set_package(path, PackageKind::Detached, None, vec![file]);
            }
        }
    }

    /// Make a loaded package's files its source files on disk plus its open documents.
    fn sync_package(&mut self, root: &Path) {
        let Some(package) = self.session.package(&VfsPath::in_memory(root)) else {
            return;
        };
        let disk = Package::at(root)
            .ok()
            .flatten()
            .and_then(|package| package.source_files().ok())
            .unwrap_or_default();
        let mut files = Vec::new();
        for path in disk {
            let loaded = VfsPath::new(&path)
                .ok()
                .and_then(|key| self.session.file(&key))
                .or_else(|| self.session.load_file(&path).ok());
            files.extend(loaded);
        }
        for document in self.open.values() {
            if document.package.as_deref() == Some(root)
                && let Some(file) = self.session.file(&document.path)
            {
                files.push(file);
            }
        }
        self.session.set_package_files(package, files);
        self.sync_host_api(root, package);
    }

    fn sync_host_api(&mut self, root: &Path, package: PackageData) {
        let result = HostPackageSource::read_configured(root).and_then(|hosts| {
            self.session
                .set_package_host_api(package, hosts)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = result {
            eprintln!("nieve lsp: {}: {error}", root.display());
        }
    }
}

/// The canonical root of the package whose source tree contains `path`, if `path` is a source
/// file in one.
fn package_root(path: &Path) -> Option<PathBuf> {
    if !is_source_file(path) {
        return None;
    }
    let package = Package::for_source_directory(path.parent()?).ok()??;
    package.root().canonicalize().ok()
}

pub(super) fn lsp_diagnostic(text: &str, diagnostic: &nieve_analysis::Diagnostic) -> Diagnostic {
    Diagnostic {
        range: position::lsp_range(text, diagnostic.span.clone()),
        severity: Some(if diagnostic.is_warning() {
            DiagnosticSeverity::WARNING
        } else {
            DiagnosticSeverity::ERROR
        }),
        tags: matches!(
            nieve_analysis::Code::of(diagnostic),
            Some(nieve_analysis::Code::UnreachableCode | nieve_analysis::Code::UnreachablePattern)
        )
        .then(|| vec![DiagnosticTag::UNNECESSARY]),
        code: Some(NumberOrString::String(diagnostic.code.to_owned())),
        source: Some("nieve".to_owned()),
        message: diagnostic.message.clone(),
        ..Diagnostic::default()
    }
}

pub(super) fn is_package_manifest(uri: &Uri) -> bool {
    file_path(uri).is_some_and(|path| path.ends_with("package.nv"))
}

fn file_path(uri: &Uri) -> Option<PathBuf> {
    Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

fn publish(diagnostics: PublishDiagnosticsParams) -> Notification {
    Notification::new("textDocument/publishDiagnostics".into(), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use indoc::{formatdoc, indoc};
    use serde_json::json;

    #[test]
    fn configured_host_packages_are_visible_only_in_their_analysis_unit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .unwrap();
        let deploy = root.join("examples/run/src/deploy.nv");
        let text = std::fs::read_to_string(&deploy).unwrap();
        let deploy_uri = Url::from_file_path(deploy).unwrap().to_string();
        let other_uri =
            Url::from_file_path(root.join("examples/packages/basic/src/unsaved_deploy.nv"))
                .unwrap()
                .to_string();
        let mut documents = Documents::default();
        documents
            .update(open_notification(&deploy_uri, 1, &text))
            .unwrap();
        let notifications = documents
            .update(open_notification(&other_uri, 1, &text))
            .unwrap();
        let diagnostics = |uri: &str| {
            notifications
                .iter()
                .find(|notification| notification.params["uri"] == uri)
                .unwrap()
                .params["diagnostics"]
                .clone()
        };
        assert_eq!(diagnostics(&deploy_uri), json!([]));
        assert!(
            diagnostics(&other_uri)
                .as_array()
                .unwrap()
                .iter()
                .any(|diagnostic| diagnostic["code"] == "nv::semantic::unknown_module")
        );
    }

    #[test]
    fn unsaved_export_updates_importers_without_leaking_into_sibling_files() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/packages/basic/src")
            .canonicalize()
            .unwrap();
        let uri = |file| {
            Url::from_file_path(directory.join(file))
                .unwrap()
                .to_string()
        };
        let main = uri("unsaved_consumer.nv");
        let helper = uri("unsaved_helper.nv");
        let sibling = uri("unsaved_sibling.nv");
        let open = |uri: &str, text| {
            Notification::new(
                "textDocument/didOpen".into(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": text }
                }),
            )
        };
        let diagnostics = |notifications: &[Notification], uri: &str| {
            notifications
                .iter()
                .find(|notification| notification.params["uri"] == uri)
                .unwrap()
                .params["diagnostics"]
                .clone()
        };
        let mut documents = Documents::default();
        let call = "function main() -> Int { helper() }";
        documents.update(open(&sibling, call)).unwrap();
        let importer = formatdoc! {r#"
            #![scope::import(unsaved_helper, members: [helper])]
            {call}"#};
        let first = documents.update(open(&main, &importer)).unwrap();
        assert_eq!(
            diagnostics(&first, &main)[0]["code"],
            "nv::semantic::unknown_module"
        );

        let resolved = documents
            .update(open(&helper, "pub function helper() -> Int { 1 }"))
            .unwrap();
        assert_eq!(diagnostics(&resolved, &main), json!([]));
        assert_eq!(
            diagnostics(&resolved, &sibling)[0]["code"],
            "nv::semantic::unknown_function"
        );

        let changed = documents
            .update(Notification::new(
                "textDocument/didChange".into(),
                json!({
                    "textDocument": { "uri": helper, "version": 2 },
                    "contentChanges": [{ "text": "function helper() -> Int { 1 }" }]
                }),
            ))
            .unwrap();
        assert_eq!(
            diagnostics(&changed, &main)[0]["code"],
            "nv::semantic::private_member"
        );

        let closed = documents
            .update(Notification::new(
                "textDocument/didClose".into(),
                json!({
                    "textDocument": { "uri": helper }
                }),
            ))
            .unwrap();
        assert_eq!(diagnostics(&closed, &helper), json!([]));
        assert_eq!(
            diagnostics(&closed, &main)[0]["code"],
            "nv::semantic::unknown_module"
        );
    }

    /// A small deterministic generator, so failures reproduce.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, bound: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) as usize) % bound.max(1)
        }
    }

    fn example_files(directory: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                example_files(&path, out);
            } else if is_source_file(&path) {
                out.push(path);
            }
        }
    }

    fn open_notification(uri: &str, version: i32, text: &str) -> Notification {
        Notification::new(
            "textDocument/didOpen".into(),
            json!({
                "textDocument": { "uri": uri, "languageId": "nieve", "version": version, "text": text }
            }),
        )
    }

    /// Ranged changes in UTF-16 positions, applied incrementally, leave the same text, tree and
    /// diagnostics as opening the final text.
    #[test]
    fn incremental_changes_match_reopening_the_final_text() {
        let mut paths = Vec::new();
        example_files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples"),
            &mut paths,
        );
        paths.sort();
        let snippets = [
            "",
            "x",
            "\n",
            "{",
            "}",
            "(",
            "é",
            "😀",
            "let a: Int = 1;\n",
            ": ",
            "\"s\"",
        ];
        let mut random = Lcg(11);
        let mut changes = 0;
        for (index, path) in paths.iter().enumerate() {
            let uri = format!("file:///incremental/{index}.nv");
            let mut text = std::fs::read_to_string(path).unwrap();
            let mut documents = Documents::default();
            documents.update(open_notification(&uri, 1, &text)).unwrap();
            for version in 2..22 {
                let mut start = random.next(text.len() + 1);
                while !text.is_char_boundary(start) {
                    start -= 1;
                }
                let mut end = (start + random.next(10)).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                let end = end.max(start);
                let replacement = snippets[random.next(snippets.len())];
                let range = position::lsp_range(&text, start..end);
                documents
                    .apply(Notification::new(
                        "textDocument/didChange".into(),
                        json!({
                            "textDocument": { "uri": uri, "version": version },
                            "contentChanges": [{ "range": range, "text": replacement }],
                        }),
                    ))
                    .unwrap();
                text.replace_range(start..end, replacement);
                changes += 1;
            }
            let uri_value: Uri = uri.parse().unwrap();
            let view = documents.view();
            let document = view.get(&uri_value).unwrap();
            assert_eq!(document.text, text, "{}", path.display());
            let fresh = nieve_analysis::parse(&text).unwrap();
            assert_eq!(
                document.parsed.pretty_tree(&text),
                fresh.pretty_tree(&text),
                "{}",
                path.display()
            );
            let incremental = view.diagnostics().unwrap();
            let mut reopened = Documents::default();
            reopened.update(open_notification(&uri, 21, &text)).unwrap();
            assert_eq!(
                serde_json::to_value(
                    incremental
                        .iter()
                        .map(|notification| &notification.params)
                        .collect::<Vec<_>>()
                )
                .unwrap(),
                serde_json::to_value(
                    reopened
                        .view()
                        .diagnostics()
                        .unwrap()
                        .iter()
                        .map(|notification| &notification.params)
                        .collect::<Vec<_>>()
                )
                .unwrap(),
                "{}",
                path.display()
            );
        }
        assert!(changes > 500, "{changes}");
    }

    /// A request that is running when a change arrives answers `ContentModified`, and the change
    /// waits for it instead of racing it.
    #[test]
    fn a_change_cancels_running_requests_with_content_modified() {
        let uri = "file:///cancel.nv";
        let text = indoc! {r#"
            function helper(value: Int) -> Int { value }
            function main() -> Int { helper(value: 1) }
        "#};
        let mut documents = Documents::default();
        documents.update(open_notification(uri, 1, text)).unwrap();
        let view = documents.view();
        let started = std::sync::Arc::new(std::sync::Barrier::new(2));
        let worker = {
            let started = started.clone();
            std::thread::spawn(move || {
                let request = |id: i32| {
                    lsp_server::Request::new(
                        id.into(),
                        "textDocument/hover".to_owned(),
                        json!({
                            "textDocument": { "uri": uri },
                            "position": { "line": 1, "character": 26 },
                        }),
                    )
                };
                let first = crate::server::handle(request(0), &view, false);
                assert!(first.response_result.is_ok(), "{first:?}");
                started.wait();
                // Keep asking on the same snapshot until the change reaches it.
                for id in 1.. {
                    let response = crate::server::handle(request(id), &view, false);
                    if let Err(error) = response.response_result {
                        return (id, error.code);
                    }
                }
                unreachable!()
            })
        };
        started.wait();
        documents
            .apply(Notification::new(
                "textDocument/didChange".into(),
                json!({
                    "textDocument": { "uri": uri, "version": 2 },
                    "contentChanges": [{
                        "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } },
                        "text": "// edited\n",
                    }],
                }),
            ))
            .unwrap();
        let (requests, code) = worker.join().unwrap();
        assert_eq!(code, lsp_server::ErrorCode::ContentModified as i32);
        assert!(requests >= 1);
        let view = documents.view();
        assert!(
            view.get(&uri.parse().unwrap())
                .unwrap()
                .text
                .starts_with("// edited\n")
        );
    }
}
