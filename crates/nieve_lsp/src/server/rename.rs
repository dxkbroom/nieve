use std::collections::HashMap;

use super::documents::{View, unwind};
use crate::position::{byte_offset, lsp_range};
use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    PrepareRenameResponse, RenameParams, TextDocumentPositionParams, TextEdit, WorkspaceEdit,
};
use nieve_analysis::SymbolKind;
use nieve_session::{Location, SourceFile};

pub(super) fn prepare(request: Request, documents: &View) -> Response {
    let params: TextDocumentPositionParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let result = documents
        .get(&params.text_document.uri)
        .and_then(|document| {
            let offset = byte_offset(document.text, params.position)?;
            let at = documents.at(&params.text_document.uri, offset)?;
            let snapshot = documents.snapshot();
            let (file, symbol) = unwind(snapshot.symbol_at(at))?;
            if documents.is_bundled(file) || documents.uri(file).is_none() {
                return None;
            }
            let placeholder = documents
                .text(file)
                .get(symbol.definition.clone())?
                .to_owned();
            let span = if file != at.file
                || matches!(symbol.kind, SymbolKind::Local | SymbolKind::TypeParameter)
            {
                unwind(snapshot.references(at, true))
                    .into_iter()
                    .find(|location| location.file == at.file && location.span.contains(&offset))?
                    .span
            } else {
                symbol.definition
            };
            Some(PrepareRenameResponse::RangeWithPlaceholder {
                range: lsp_range(document.text, span),
                placeholder,
            })
        });
    Response::new_ok(request.id, result)
}

pub(super) fn respond(request: Request, documents: &View) -> Response {
    let params: RenameParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    if !is_identifier(&params.new_name) {
        return Response::new_err(
            request.id,
            ErrorCode::InvalidParams as i32,
            format!("{} is not a valid Nieve identifier", params.new_name),
        );
    }
    let position = params.text_document_position;
    let uri = position.text_document.uri;
    let Some(document) = documents.get(&uri) else {
        return Response::new_ok(request.id, None::<WorkspaceEdit>);
    };
    let Some(offset) = byte_offset(document.text, position.position) else {
        return Response::new_ok(request.id, None::<WorkspaceEdit>);
    };
    let Some(at) = documents.at(&uri, offset) else {
        return Response::new_ok(request.id, None::<WorkspaceEdit>);
    };
    let Some(spans) = unwind(documents.snapshot().rename(at, &params.new_name)) else {
        return Response::new_err(
            request.id,
            ErrorCode::InvalidParams as i32,
            "renaming this binding would change name resolution".to_owned(),
        );
    };
    Response::new_ok(
        request.id,
        workspace_edit(documents, spans, &params.new_name),
    )
}

/// Replace every span with `new_name`, grouped by document.
pub(super) fn workspace_edit(
    documents: &View,
    spans: Vec<Location>,
    new_name: &str,
) -> Option<WorkspaceEdit> {
    let mut changes: HashMap<SourceFile, Vec<TextEdit>> = HashMap::new();
    for Location { file, span } in spans {
        changes.entry(file).or_default().push(TextEdit::new(
            lsp_range(documents.text(file), span),
            new_name.to_owned(),
        ));
    }
    if changes.is_empty() {
        return None;
    }
    Some(WorkspaceEdit {
        changes: Some(
            changes
                .into_iter()
                .map(|(file, edits)| Some((documents.uri(file)?, edits)))
                .collect::<Option<_>>()?,
        ),
        ..WorkspaceEdit::default()
    })
}

fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    name != "_"
        && !matches!(name, "function" | "let" | "pub")
        && (first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use serde_json::{Value, json};

    use crate::server::{documents::Documents, respond};

    const URI: &str = "file:///rename.nv";
    const TEXT: &str = "\
function target(label value: Int, _ tail: Int) -> Int { value }
function main() -> Int { target(label: 1, 2) }";

    fn documents() -> Documents {
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": { "uri": URI, "languageId": "nieve", "version": 1, "text": TEXT }
                }),
            ))
            .unwrap();
        documents
    }

    fn position(line: u32, character: u32) -> Value {
        json!({ "line": line, "character": character })
    }

    fn range(line: u32, start: u32, end: u32) -> Value {
        json!({
            "start": { "line": line, "character": start },
            "end": { "line": line, "character": end },
        })
    }

    fn prepare(line: u32, character: u32) -> Value {
        respond(
            Request::new(
                1.into(),
                "textDocument/prepareRename".to_owned(),
                json!({
                    "textDocument": { "uri": URI },
                    "position": position(line, character),
                }),
            ),
            &documents(),
            false,
        )
        .response_result
        .unwrap()
    }

    fn rename(line: u32, character: u32, new_name: &str) -> Value {
        respond(
            Request::new(
                1.into(),
                "textDocument/rename".to_owned(),
                json!({
                    "textDocument": { "uri": URI },
                    "position": position(line, character),
                    "newName": new_name,
                }),
            ),
            &documents(),
            false,
        )
        .response_result
        .unwrap()
    }

    fn edit(line: u32, start: u32, end: u32, new_text: &str) -> Value {
        json!({ "range": range(line, start, end), "newText": new_text })
    }

    #[test]
    fn prepare_rename_returns_the_symbol_at_the_cursor() {
        assert_eq!(
            prepare(0, 10),
            json!({ "range": range(0, 9, 15), "placeholder": "target" })
        );
        assert_eq!(
            prepare(1, 27),
            json!({ "range": range(0, 9, 15), "placeholder": "target" })
        );
        assert_eq!(
            prepare(0, 23),
            json!({ "range": range(0, 22, 27), "placeholder": "value" })
        );
        assert_eq!(
            prepare(0, 17),
            json!({ "range": range(0, 16, 21), "placeholder": "label" })
        );
        assert_eq!(
            prepare(1, 10),
            json!({ "range": range(1, 9, 13), "placeholder": "main" })
        );
        assert_eq!(prepare(0, 0), Value::Null);
        assert_eq!(prepare(1, 40), Value::Null);
    }

    #[test]
    fn rename_updates_declarations_and_references() {
        assert_eq!(
            rename(0, 10, "other"),
            json!({
                "changes": {
                    (URI): [
                        edit(0, 9, 15, "other"),
                        edit(1, 25, 31, "other"),
                    ],
                },
            })
        );
        assert_eq!(
            rename(0, 23, "input"),
            json!({
                "changes": {
                    (URI): [
                        edit(0, 22, 27, "input"),
                        edit(0, 56, 61, "input"),
                    ],
                },
            })
        );
        assert_eq!(
            rename(0, 17, "tag"),
            json!({
                "changes": {
                    (URI): [
                        edit(0, 16, 21, "tag"),
                        edit(1, 32, 37, "tag"),
                    ],
                },
            })
        );
        assert_eq!(
            rename(0, 37, "rest"),
            json!({
                "changes": {
                    (URI): [edit(0, 36, 40, "rest")],
                },
            })
        );
    }

    #[test]
    fn rename_rejects_invalid_identifiers() {
        for name in ["", "_", "function", "9lives", "two words", "snow❄"] {
            let response = respond(
                Request::new(
                    1.into(),
                    "textDocument/rename".to_owned(),
                    json!({
                        "textDocument": { "uri": URI },
                        "position": position(0, 10),
                        "newName": name,
                    }),
                ),
                &documents(),
                false,
            );
            assert!(response.response_result.is_err(), "{name}");
        }
    }
}
