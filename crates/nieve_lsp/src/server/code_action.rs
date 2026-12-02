use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{CodeAction, CodeActionKind, CodeActionParams, TextEdit, WorkspaceEdit};

use super::documents::{Documents, lsp_diagnostic};
use crate::position::{byte_offset, lsp_range};

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let params: CodeActionParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    Response::new_ok(request.id, actions(documents, params).unwrap_or_default())
}

fn actions(documents: &Documents, params: CodeActionParams) -> Option<Vec<CodeAction>> {
    if let Some(only) = params.context.only
        && !only
            .iter()
            .any(|kind| kind.as_str().is_empty() || *kind == CodeActionKind::QUICKFIX)
    {
        return None;
    }
    let uri = params.text_document.uri;
    let document = documents.get(&uri)?;
    let start = byte_offset(&document.text, params.range.start)?;
    let end = byte_offset(&document.text, params.range.end)?;
    if start > end {
        return None;
    }
    let package = documents.module(&uri);
    let file = package.index(&uri)?;
    let fixes = package
        .analyze()
        .import_fixes(&package.sources(), file, start..end);
    let preferred = fixes.len() == 1;
    Some(
        fixes
            .into_iter()
            .map(|fix| {
                let edit = TextEdit::new(
                    lsp_range(&document.text, fix.offset..fix.offset),
                    fix.insertion,
                );
                CodeAction {
                    title: format!("Import {} from {}", fix.name, fix.module),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![lsp_diagnostic(&document.text, &fix.diagnostic)]),
                    edit: Some(WorkspaceEdit {
                        changes: Some([(uri.clone(), vec![edit])].into_iter().collect()),
                        ..WorkspaceEdit::default()
                    }),
                    is_preferred: preferred.then_some(true),
                    ..CodeAction::default()
                }
            })
            .collect(),
    )
}
