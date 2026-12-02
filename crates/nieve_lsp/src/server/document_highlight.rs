use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams};

use super::documents::Documents;
use crate::position::{byte_offset, lsp_range};

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let params: DocumentHighlightParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let params = params.text_document_position_params;
    let result = documents
        .get(&params.text_document.uri)
        .and_then(|document| {
            let offset = byte_offset(&document.text, params.position)?;
            let module = documents.module(&params.text_document.uri);
            let index = module.index(&params.text_document.uri)?;
            let analysis = module.analyze();
            let (definition_file, symbol) = analysis.symbol_at(index, offset)?;
            let highlights: Vec<_> = analysis
                .references_at(index, offset, true)
                .into_iter()
                .filter(|(file, _)| *file == index)
                .map(|(_, span)| DocumentHighlight {
                    kind: Some(if definition_file == index && span == symbol.definition {
                        DocumentHighlightKind::WRITE
                    } else {
                        DocumentHighlightKind::READ
                    }),
                    range: lsp_range(&document.text, span),
                })
                .collect();
            (!highlights.is_empty()).then_some(highlights)
        });
    Response::new_ok(request.id, result)
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use serde_json::json;

    use crate::server::{documents::Documents, respond};

    const URI: &str = "file:///document_highlight.nv";
    const TEXT: &str = "\
function target(label value: Int) -> Int { value }
function main() -> Int { target(label: 1) }";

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

    fn highlights(line: u32, character: u32) -> serde_json::Value {
        respond(
            Request::new(
                1.into(),
                "textDocument/documentHighlight".to_owned(),
                json!({
                    "textDocument": { "uri": URI },
                    "position": { "line": line, "character": character },
                }),
            ),
            &documents(),
            false,
        )
        .response_result
        .unwrap()
    }

    #[test]
    fn document_highlights_mark_the_declaration_as_write_and_uses_as_read() {
        assert_eq!(
            highlights(1, 27),
            json!([
                {
                    "range": {
                        "start": { "line": 0, "character": 9 },
                        "end": { "line": 0, "character": 15 },
                    },
                    "kind": 3,
                },
                {
                    "range": {
                        "start": { "line": 1, "character": 25 },
                        "end": { "line": 1, "character": 31 },
                    },
                    "kind": 2,
                },
            ])
        );
        assert_eq!(
            highlights(0, 23),
            json!([
                {
                    "range": {
                        "start": { "line": 0, "character": 22 },
                        "end": { "line": 0, "character": 27 },
                    },
                    "kind": 3,
                },
                {
                    "range": {
                        "start": { "line": 0, "character": 43 },
                        "end": { "line": 0, "character": 48 },
                    },
                    "kind": 2,
                },
            ])
        );
    }
}
