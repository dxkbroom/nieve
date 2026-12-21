use lsp_server::{ErrorCode, Request, Response};
use lsp_types::ReferenceParams;

use super::documents::{View, unwind};
use crate::position;

pub(super) fn respond(request: Request, documents: &View) -> Response {
    let params: ReferenceParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let params_at = params.text_document_position;
    let uri = params_at.text_document.uri;
    let mut locations = Vec::new();
    if let Some(document) = documents.get(&uri)
        && let Some(offset) = position::byte_offset(document.text, params_at.position)
        && let Some(at) = documents.at(&uri, offset)
    {
        locations.extend(
            unwind(
                documents
                    .snapshot()
                    .references(at, params.context.include_declaration),
            )
            .iter()
            .filter_map(|location| documents.location(location)),
        );
    }
    Response::new_ok(request.id, locations)
}

#[cfg(test)]
mod tests {
    use lsp_server::Notification;
    use serde_json::json;

    use crate::server::{documents::Documents, respond};

    #[test]
    fn references_follow_same_file_bindings() {
        let uri = "file:///references.nv";
        let text = "\
fn target(label value: Int, tail: Int) -> Int { target(label: value, tail: tail) }
fn shadow(_ target: Int) -> Int { target }
fn main() -> Int { target(label: 1, tail: 2) }
fn isolated(_ value: Int) -> Int { value }
fn idle() -> Int { missing } // target label
fn ambiguous() -> Int { ambiguous }
fn ambiguous() -> Int { 1 }";
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": text }
                }),
            ))
            .unwrap();

        let cases = [
            (0, 4, true, [(0, 3, 9), (0, 48, 54), (2, 19, 25)].as_slice()),
            (2, 19, false, &[(0, 48, 54), (2, 19, 25)]),
            (1, 34, true, &[(1, 12, 18), (1, 34, 40)]),
            (0, 10, false, &[(0, 55, 60), (2, 26, 31)]),
            (2, 26, true, &[(0, 10, 15), (0, 55, 60), (2, 26, 31)]),
            (0, 16, true, &[(0, 16, 21), (0, 62, 67)]),
            (
                0,
                75,
                true,
                &[(0, 28, 32), (0, 69, 73), (0, 75, 79), (2, 36, 40)],
            ),
            (4, 3, false, &[]),
            (4, 19, true, &[]),
            (4, 32, true, &[]),
            (5, 24, true, &[]),
        ];
        for (line, character, include_declaration, expected) in cases {
            let response = respond(
                lsp_server::Request::new(
                    1.into(),
                    "textDocument/references".to_owned(),
                    json!({
                        "textDocument": { "uri": uri },
                        "position": { "line": line, "character": character },
                        "context": { "includeDeclaration": include_declaration },
                    }),
                ),
                &documents,
                false,
            );
            let locations: Vec<_> = expected
                .iter()
                .map(|&(line, start, end)| {
                    json!({
                        "uri": uri,
                        "range": {
                            "start": { "line": line, "character": start },
                            "end": { "line": line, "character": end },
                        },
                    })
                })
                .collect();
            assert_eq!(
                response.response_result.unwrap(),
                json!(locations),
                "line {line}, character {character}, include declaration {include_declaration}"
            );
        }
    }
}
