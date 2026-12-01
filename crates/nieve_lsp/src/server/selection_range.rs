use std::ops::Range;

use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{SelectionRange, SelectionRangeParams};

use super::documents::Documents;
use crate::position::{byte_offset, lsp_range};

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let params: SelectionRangeParams = match serde_json::from_value(request.params) {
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
            params
                .positions
                .into_iter()
                .map(|position| {
                    let offset = byte_offset(&document.text, position)?;
                    nested(&document.text, &document.parsed.selection_ranges(offset))
                })
                .collect::<Option<Vec<_>>>()
        });
    Response::new_ok(request.id, result)
}

fn nested(source: &str, spans: &[Range<usize>]) -> Option<SelectionRange> {
    let mut parent = None;
    for span in spans.iter().rev() {
        parent = Some(Box::new(SelectionRange {
            range: lsp_range(source, span.clone()),
            parent,
        }));
    }
    parent.map(|range| *range)
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use serde_json::json;

    use crate::server::{documents::Documents, respond};

    const URI: &str = "file:///selection_range.nv";
    const TEXT: &str = "function main() -> Int { 1 }";

    #[test]
    fn selection_ranges_nest_from_the_token_to_the_file() {
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": { "uri": URI, "languageId": "nieve", "version": 1, "text": TEXT }
                }),
            ))
            .unwrap();
        let response = respond(
            Request::new(
                1.into(),
                "textDocument/selectionRange".to_owned(),
                json!({
                    "textDocument": { "uri": URI },
                    "positions": [{ "line": 0, "character": 10 }],
                }),
            ),
            &documents,
            false,
        );
        assert_eq!(
            response.response_result.unwrap(),
            json!([
                {
                    "range": {
                        "start": { "line": 0, "character": 9 },
                        "end": { "line": 0, "character": 13 },
                    },
                    "parent": {
                        "range": {
                            "start": { "line": 0, "character": 0 },
                            "end": { "line": 0, "character": 28 },
                        },
                    },
                },
            ])
        );
    }
}
