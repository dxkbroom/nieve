use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    path::Path,
};

use lsp_server::Notification;
use lsp_types::{
    Diagnostic, DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, NumberOrString, PublishDiagnosticsParams, Uri,
};
use nieve_frontend::{
    ModuleAnalysis, ParsedSource, analyze_module, is_module_directory, is_module_source,
    module_files,
};
use url::Url;

use crate::{Result, position};

#[derive(Default)]
pub(super) struct Documents(HashMap<Uri, Document>);

#[derive(Clone)]
pub(super) struct Document {
    pub(super) text: String,
    pub(super) parsed: ParsedSource,
    version: Option<i32>,
}

pub(super) struct ModuleDocuments<'a>(Vec<(Uri, Cow<'a, Document>)>);

impl ModuleDocuments<'_> {
    pub(super) fn file(&self, index: usize) -> (&Uri, &Document) {
        let (uri, document) = &self.0[index];
        (uri, document)
    }

    pub(super) fn index(&self, uri: &Uri) -> Option<usize> {
        self.0.iter().position(|(entry, _)| entry == uri)
    }

    pub(super) fn analyze(&self) -> ModuleAnalysis<'_> {
        analyze_module(&self.sources())
    }

    pub(super) fn sources(&self) -> Vec<(&ParsedSource, &str)> {
        self.0
            .iter()
            .map(|(_, doc)| (&doc.parsed, doc.text.as_str()))
            .collect()
    }
}

impl Documents {
    pub(super) fn get(&self, uri: &Uri) -> Option<&Document> {
        self.0.get(uri)
    }

    pub(super) fn module(&self, uri: &Uri) -> ModuleDocuments<'_> {
        let Some(path) = Url::parse(uri.as_str())
            .ok()
            .and_then(|url| url.to_file_path().ok())
            .filter(|path| {
                is_module_source(path)
                    && path
                        .parent()
                        .is_some_and(|directory| is_module_directory(directory).unwrap_or(false))
            })
        else {
            return ModuleDocuments(
                self.get(uri)
                    .map(|document| (uri.clone(), Cow::Borrowed(document)))
                    .into_iter()
                    .collect(),
            );
        };
        let Some(directory) = path.parent() else {
            return ModuleDocuments(Vec::new());
        };
        let mut files = BTreeMap::new();
        for (open_uri, document) in &self.0 {
            if let Some(open_path) = Url::parse(open_uri.as_str())
                .ok()
                .and_then(|url| url.to_file_path().ok())
                && open_path.parent() == Some(directory)
                && is_module_source(&open_path)
            {
                files.insert(open_path, (open_uri.clone(), Cow::Borrowed(document)));
            }
        }
        if let Some(document) = self.get(uri) {
            files.insert(path.clone(), (uri.clone(), Cow::Borrowed(document)));
        }
        for path in module_files(directory).unwrap_or_default() {
            if let std::collections::btree_map::Entry::Vacant(entry) = files.entry(path)
                && let Some((uri, document)) = load_file(entry.key())
            {
                entry.insert((uri, Cow::Owned(document)));
            }
        }
        ModuleDocuments(files.into_values().collect())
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
                self.0.remove(&uri);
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
        for (index, (uri, document)) in module.0.iter().enumerate() {
            if let Some(version) = document.version {
                let diagnostics = analysis
                    .diagnostics(index)
                    .iter()
                    .map(|diagnostic| Diagnostic {
                        range: position::lsp_range(&document.text, diagnostic.span.clone()),
                        severity: Some(DiagnosticSeverity::ERROR),
                        code: Some(NumberOrString::String(diagnostic.code.to_owned())),
                        source: Some("nieve".to_owned()),
                        message: diagnostic.message.clone(),
                        ..Diagnostic::default()
                    })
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
        self.0.insert(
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
    fn unsaved_buffers_update_diagnostics_for_siblings() {
        const MAIN: &str = "file:///unsaved-module/main.nv";
        const HELPER: &str = "file:///unsaved-module/helper.nv";
        const CHILD: &str = "file:///unsaved-module/child/main.nv";
        let open = |uri, text| {
            Notification::new(
                "textDocument/didOpen".into(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": text }
                }),
            )
        };
        let mut documents = Documents::default();
        let main = "function main() -> Int { helper() }";
        let function = "function helper() -> Int { 1 }";
        documents.update(open(CHILD, main)).unwrap();
        let first = documents.update(open(MAIN, main)).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(
            first[0].params["diagnostics"][0]["code"],
            "nv::semantic::unknown_function"
        );

        let resolved = documents.update(open(HELPER, function)).unwrap();
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[1].params["uri"], MAIN);
        assert_eq!(resolved[1].params["diagnostics"], json!([]));

        let duplicates = documents
            .update(Notification::new(
                "textDocument/didChange".into(),
                json!({
                    "textDocument": { "uri": MAIN, "version": 2 },
                    "contentChanges": [{ "text": format!("{main}\n{function}") }]
                }),
            ))
            .unwrap();
        assert_eq!(duplicates[1].params["uri"], MAIN);
        assert_eq!(
            duplicates[1].params["diagnostics"][0]["code"],
            "nv::semantic::duplicate_declaration"
        );

        let closed = documents
            .update(Notification::new(
                "textDocument/didClose".into(),
                json!({
                    "textDocument": { "uri": HELPER }
                }),
            ))
            .unwrap();
        assert_eq!(closed[0].params["uri"], HELPER);
        assert_eq!(closed[1].params["diagnostics"], json!([]));
    }
}
