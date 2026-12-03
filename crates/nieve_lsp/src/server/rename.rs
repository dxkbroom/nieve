use std::{collections::HashMap, ops::Range};

use super::documents::{Documents, ModuleDocuments};
use crate::position::{byte_offset, lsp_range};
use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    PrepareRenameResponse, RenameParams, TextDocumentPositionParams, TextEdit, WorkspaceEdit,
};
use nieve_frontend::{FileId, SymbolKind};

pub(super) fn prepare(request: Request, documents: &Documents) -> Response {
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
            let offset = byte_offset(&document.text, params.position)?;
            let uri = &params.text_document.uri;
            let module = documents.module(uri);
            let index = module.index(uri)?;
            let semantic = module.analyze();
            let (file, symbol) = semantic.symbol_at(index, offset)?;
            if semantic.bundled_source(file).is_some() {
                return None;
            }
            let (_, target) = module.file(file);
            let placeholder = target.text.get(symbol.definition.clone())?.to_owned();
            let span = if file != index
                || matches!(symbol.kind, SymbolKind::Local | SymbolKind::TypeParameter)
            {
                semantic
                    .references_at(index, offset, true)
                    .into_iter()
                    .find(|(file, span)| *file == index && span.contains(&offset))?
                    .1
            } else {
                symbol.definition
            };
            Some(PrepareRenameResponse::RangeWithPlaceholder {
                range: lsp_range(&document.text, span),
                placeholder,
            })
        });
    Response::new_ok(request.id, result)
}

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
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
    let Some(offset) = byte_offset(&document.text, position.position) else {
        return Response::new_ok(request.id, None::<WorkspaceEdit>);
    };
    let module = documents.module(&uri);
    let Some(index) = module.index(&uri) else {
        return Response::new_ok(request.id, None::<WorkspaceEdit>);
    };
    let semantic = module.analyze();
    let Some(spans) = semantic.rename_spans(&module.sources(), index, offset, &params.new_name)
    else {
        return Response::new_err(
            request.id,
            ErrorCode::InvalidParams as i32,
            "renaming this binding would change name resolution".to_owned(),
        );
    };
    Response::new_ok(request.id, workspace_edit(&module, spans, &params.new_name))
}

pub(super) fn workspace_edit(
    module: &ModuleDocuments<'_>,
    spans: Vec<(FileId, Range<usize>)>,
    new_name: &str,
) -> Option<WorkspaceEdit> {
    let mut changes: HashMap<FileId, Vec<TextEdit>> = HashMap::new();
    for (file, span) in spans {
        let (_, target) = module.file(file);
        changes.entry(file).or_default().push(TextEdit::new(
            lsp_range(&target.text, span),
            new_name.to_owned(),
        ));
    }
    (!changes.is_empty()).then_some(WorkspaceEdit {
        changes: Some(
            changes
                .into_iter()
                .map(|(file, edits)| (module.file(file).0.clone(), edits))
                .collect(),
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
