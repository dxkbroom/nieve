use std::collections::HashMap;

use lsp_server::Notification;
use lsp_types::{
    Diagnostic, DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, NumberOrString, PublishDiagnosticsParams, Uri,
};
use nieve_frontend::ParsedSource;

use crate::{Result, position};

#[derive(Default)]
pub(super) struct Documents(HashMap<Uri, Document>);

pub(super) struct Document {
    pub(super) text: String,
    pub(super) parsed: ParsedSource,
}

impl Documents {
    pub(super) fn get(&self, uri: &Uri) -> Option<&Document> {
        self.0.get(uri)
    }

    pub(super) fn update(&mut self, notification: Notification) -> Result<Option<Notification>> {
        let diagnostics = match notification.method.as_str() {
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
                    return Ok(None);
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
                PublishDiagnosticsParams::new(uri, Vec::new(), None)
            }
            _ => return Ok(None),
        };
        Ok(Some(Notification::new(
            "textDocument/publishDiagnostics".into(),
            diagnostics,
        )))
    }

    fn set(&mut self, uri: Uri, text: String, version: i32) -> Result<PublishDiagnosticsParams> {
        let parsed = nieve_frontend::parse(&text)?;
        let diagnostics = parsed
            .diagnostics(&text)
            .into_iter()
            .map(|diagnostic| Diagnostic {
                range: position::lsp_range(&text, diagnostic.span),
                severity: Some(DiagnosticSeverity::ERROR),
                code: Some(NumberOrString::String(diagnostic.code.to_owned())),
                source: Some("nieve".to_owned()),
                message: diagnostic.message,
                ..Diagnostic::default()
            })
            .collect();
        self.0.insert(uri.clone(), Document { text, parsed });
        Ok(PublishDiagnosticsParams::new(
            uri,
            diagnostics,
            Some(version),
        ))
    }
}
