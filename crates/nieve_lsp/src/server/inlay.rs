use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{InlayHint, InlayHintKind, InlayHintParams};

use super::documents::Documents;
use crate::position;

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let params: InlayHintParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let Some(document) = documents.get(&params.text_document.uri) else {
        return Response::new_ok(request.id, Vec::<InlayHint>::new());
    };
    let hints: Vec<_> = document
        .parsed
        .parameter_type_hints(&document.text)
        .into_iter()
        .filter_map(|hint| {
            let position = position::position(&document.text, hint.offset);
            (params.range.start <= position && position < params.range.end).then(|| InlayHint {
                position,
                label: hint.expected_type.to_owned().into(),
                kind: Some(InlayHintKind::TYPE),
                text_edits: None,
                tooltip: None,
                padding_left: None,
                padding_right: Some(true),
                data: None,
            })
        })
        .collect();
    Response::new_ok(request.id, hints)
}
