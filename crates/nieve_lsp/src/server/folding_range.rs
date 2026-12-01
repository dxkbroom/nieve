use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{FoldingRange, FoldingRangeKind, FoldingRangeParams};
use nieve_frontend::FoldKind;

use super::documents::Documents;
use crate::position;

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let params: FoldingRangeParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let ranges: Vec<FoldingRange> = documents
        .get(&params.text_document.uri)
        .map(|document| {
            document
                .parsed
                .folding_ranges(&document.text)
                .into_iter()
                .map(|fold| {
                    let start = position::position(&document.text, fold.span.start);
                    let end = position::position(&document.text, fold.span.end);
                    FoldingRange {
                        start_line: start.line,
                        start_character: Some(start.character),
                        end_line: end.line,
                        end_character: Some(end.character),
                        kind: Some(match fold.kind {
                            FoldKind::Comment => FoldingRangeKind::Comment,
                            FoldKind::Region => FoldingRangeKind::Region,
                        }),
                        collapsed_text: None,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Response::new_ok(request.id, ranges)
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use serde_json::json;

    use crate::server::{documents::Documents, respond};

    const URI: &str = "file:///folding_range.nv";

    #[test]
    fn folding_ranges_cover_code_and_comment_runs() {
        let text = "\
function choose(
    first: Int,
) -> Int {
    first
}

// one
// two
";
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": { "uri": URI, "languageId": "nieve", "version": 1, "text": text }
                }),
            ))
            .unwrap();
        let response = respond(
            Request::new(
                1.into(),
                "textDocument/foldingRange".to_owned(),
                json!({ "textDocument": { "uri": URI } }),
            ),
            &documents,
            false,
        );
        let ranges = response.response_result.unwrap();
        assert!(
            ranges
                .as_array()
                .unwrap()
                .iter()
                .any(|range| { range["kind"] == "region" && range["startLine"] == json!(0) }),
            "{ranges}"
        );
        assert!(
            ranges
                .as_array()
                .unwrap()
                .iter()
                .any(|range| { range["kind"] == "comment" && range["startLine"] == json!(6) }),
            "{ranges}"
        );
    }
}
