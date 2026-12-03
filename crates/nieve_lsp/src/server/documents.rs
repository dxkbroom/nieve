use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

use lsp_server::Notification;
use lsp_types::{
    Diagnostic, DiagnosticSeverity, DiagnosticTag, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, Location, NumberOrString,
    PublishDiagnosticsParams, Uri,
};
use nieve_frontend::{
    FileId, ModuleAnalysis, Package, ParsedSource, analyze_files, analyze_package, is_source_file,
};
use url::Url;

use crate::{Result, position};

#[derive(Default)]
pub(super) struct Documents {
    open: HashMap<Uri, Document>,
    pub(super) completion_snippets: bool,
}

#[derive(Clone)]
pub(super) struct Document {
    pub(super) text: String,
    pub(super) parsed: ParsedSource,
    version: Option<i32>,
}

pub(super) struct ModuleDocuments<'a> {
    files: Vec<(Uri, Cow<'a, Document>)>,
    package: Option<(Vec<PathBuf>, PathBuf)>,
}

impl ModuleDocuments<'_> {
    pub(super) fn file(&self, file: FileId) -> (&Uri, &Document) {
        let (uri, document) = &self.files[file.index()];
        (uri, document)
    }

    pub(super) fn location(
        &self,
        analysis: &ModuleAnalysis<'_>,
        file: FileId,
        span: std::ops::Range<usize>,
    ) -> Option<Location> {
        if let Some(source) = analysis.bundled_source(file) {
            let path = crate::core_cache::bundled_path(&source)?;
            let uri = Url::from_file_path(path).ok()?.as_str().parse().ok()?;
            Some(Location::new(uri, position::lsp_range(source.text, span)))
        } else {
            let (uri, document) = self.files.get(file.index())?;
            Some(Location::new(
                uri.clone(),
                position::lsp_range(&document.text, span),
            ))
        }
    }

    pub(super) fn index(&self, uri: &Uri) -> Option<FileId> {
        self.files
            .iter()
            .position(|(entry, _)| entry == uri)
            .map(FileId::new)
    }

    pub(super) fn analyze(&self) -> ModuleAnalysis<'_> {
        let sources = self.sources();
        match &self.package {
            Some((paths, source_root)) => analyze_package(&sources, paths.clone(), source_root),
            None => analyze_files(&sources),
        }
    }

    pub(super) fn sources(&self) -> Vec<(&ParsedSource, &str)> {
        self.files
            .iter()
            .map(|(_, doc)| (&doc.parsed, doc.text.as_str()))
            .collect()
    }
}

impl Documents {
    pub(super) fn new(completion_snippets: bool) -> Self {
        Self {
            completion_snippets,
            ..Self::default()
        }
    }

    pub(super) fn get(&self, uri: &Uri) -> Option<&Document> {
        self.open.get(uri)
    }

    pub(super) fn module(&self, uri: &Uri) -> ModuleDocuments<'_> {
        let location = source_path(uri).and_then(|path| {
            let package = Package::for_source_directory(path.parent()?).ok()??;
            Some((path, package))
        });
        let Some((path, package)) = location else {
            return ModuleDocuments {
                files: self
                    .get(uri)
                    .map(|document| (uri.clone(), Cow::Borrowed(document)))
                    .into_iter()
                    .collect(),
                package: None,
            };
        };
        let disk = package.analysis_source_files().unwrap_or_default();
        let mut files = BTreeMap::new();
        for (open_uri, document) in &self.open {
            let Some(open_path) = source_path(open_uri) else {
                continue;
            };
            let Some(parent) = open_path.parent() else {
                continue;
            };
            let in_scope = Package::for_source_directory(parent)
                .ok()
                .flatten()
                .is_some_and(|owner| owner.root() == package.root());
            if in_scope || disk.binary_search(&open_path).is_ok() {
                files.insert(open_path, (open_uri.clone(), Cow::Borrowed(document)));
            }
        }
        if let Some(document) = self.get(uri) {
            files.insert(path.clone(), (uri.clone(), Cow::Borrowed(document)));
        }
        for path in disk {
            if let std::collections::btree_map::Entry::Vacant(entry) = files.entry(path)
                && let Some((uri, document)) = load_file(entry.key())
            {
                entry.insert((uri, Cow::Owned(document)));
            }
        }
        let package = Some((files.keys().cloned().collect(), package.source_root()));
        ModuleDocuments {
            files: files.into_values().collect(),
            package,
        }
    }

    pub(super) fn update(&mut self, notification: Notification) -> Result<Vec<Notification>> {
        let mut notifications = Vec::new();
        let uri = match notification.method.as_str() {
            "textDocument/didOpen" => {
                let params: DidOpenTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let document = params.text_document;
                self.set(document.uri, document.text, document.version)?
            }
            "textDocument/didChange" => {
                let params: DidChangeTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let Some(change) = params.content_changes.into_iter().last() else {
                    return Ok(notifications);
                };
                if change.range.is_some() {
                    return Err("expected full document text".into());
                }
                self.set(
                    params.text_document.uri,
                    change.text,
                    params.text_document.version,
                )?
            }
            "textDocument/didClose" => {
                let params: DidCloseTextDocumentParams =
                    serde_json::from_value(notification.params)?;
                let uri = params.text_document.uri;
                self.open.remove(&uri);
                notifications.push(publish(PublishDiagnosticsParams::new(
                    uri.clone(),
                    Vec::new(),
                    None,
                )));
                uri
            }
            _ => return Ok(notifications),
        };
        let module = self.module(&uri);
        let analysis = module.analyze();
        for (index, (uri, document)) in module.files.iter().enumerate() {
            if let Some(version) = document.version {
                let diagnostics = analysis
                    .diagnostics(FileId::new(index))
                    .iter()
                    .map(|diagnostic| lsp_diagnostic(&document.text, diagnostic))
                    .collect();
                notifications.push(publish(PublishDiagnosticsParams::new(
                    uri.clone(),
                    diagnostics,
                    Some(version),
                )));
            }
        }
        Ok(notifications)
    }

    fn set(&mut self, uri: Uri, text: String, version: i32) -> Result<Uri> {
        let parsed = nieve_frontend::parse(&text)?;
        self.open.insert(
            uri.clone(),
            Document {
                text,
                parsed,
                version: Some(version),
            },
        );
        Ok(uri)
    }
}

pub(super) fn lsp_diagnostic(text: &str, diagnostic: &nieve_frontend::Diagnostic) -> Diagnostic {
    Diagnostic {
        range: position::lsp_range(text, diagnostic.span.clone()),
        severity: Some(if diagnostic.is_warning() {
            DiagnosticSeverity::WARNING
        } else {
            DiagnosticSeverity::ERROR
        }),
        tags: diagnostic
            .is_warning()
            .then(|| vec![DiagnosticTag::UNNECESSARY]),
        code: Some(NumberOrString::String(diagnostic.code.to_owned())),
        source: Some("nieve".to_owned()),
        message: diagnostic.message.clone(),
        ..Diagnostic::default()
    }
}

fn source_path(uri: &Uri) -> Option<PathBuf> {
    let path = file_path(uri)?;
    is_source_file(&path).then(|| path.canonicalize().unwrap_or(path))
}

pub(super) fn is_package_manifest(uri: &Uri) -> bool {
    file_path(uri).is_some_and(|path| path.ends_with("package.nv"))
}

fn file_path(uri: &Uri) -> Option<PathBuf> {
    Url::parse(uri.as_str()).ok()?.to_file_path().ok()
}

fn load_file(path: &Path) -> Option<(Uri, Document)> {
    let uri = Url::from_file_path(path).ok()?.as_str().parse().ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let parsed = nieve_frontend::parse(&text).ok()?;
    Some((
        uri,
        Document {
            text,
            parsed,
            version: None,
        },
    ))
}

fn publish(diagnostics: PublishDiagnosticsParams) -> Notification {
    Notification::new("textDocument/publishDiagnostics".into(), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        let importer = format!("#![scope::import(unsaved_helper, members: [helper])]\n{call}");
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
}
