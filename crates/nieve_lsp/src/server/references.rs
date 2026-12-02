use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{Location, ReferenceParams};

use super::documents::Documents;
use crate::position;

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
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
        && let Some(offset) = position::byte_offset(&document.text, params_at.position)
    {
        let module = documents.module(&uri);
        if let Some(index) = module.index(&uri) {
            locations.extend(
                module
                    .analyze()
                    .references_at(index, offset, params.context.include_declaration)
                    .into_iter()
                    .map(|(file, span)| {
                        let (uri, target) = module.file(file);
                        Location::new(uri.clone(), position::lsp_range(&target.text, span))
                    }),
            );
        }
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
function target(label value: Int, tail: Int) -> Int { target(label: value, tail: tail) }
function shadow(_ target: Int) -> Int { target }
function main() -> Int { target(label: 1, tail: 2) }
function isolated(_ value: Int) -> Int { value }
function idle() -> Int { missing } // target label
function ambiguous() -> Int { ambiguous }
function ambiguous() -> Int { 1 }";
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
            (
                0,
                10,
                true,
                [(0, 9, 15), (0, 54, 60), (2, 25, 31)].as_slice(),
            ),
            (2, 25, false, &[(0, 54, 60), (2, 25, 31)]),
            (1, 40, true, &[(1, 18, 24), (1, 40, 46)]),
            (0, 16, false, &[(0, 61, 66), (2, 32, 37)]),
            (2, 32, true, &[(0, 16, 21), (0, 61, 66), (2, 32, 37)]),
            (0, 22, true, &[(0, 22, 27), (0, 68, 73)]),
            (
                0,
                81,
                true,
                &[(0, 34, 38), (0, 75, 79), (0, 81, 85), (2, 42, 46)],
            ),
            (4, 9, false, &[]),
            (4, 25, true, &[]),
            (4, 38, true, &[]),
            (5, 30, true, &[]),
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
