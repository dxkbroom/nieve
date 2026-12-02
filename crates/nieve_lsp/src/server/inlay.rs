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
    let module = documents.module(&params.text_document.uri);
    let Some(file) = module.index(&params.text_document.uri) else {
        return Response::new_ok(request.id, Vec::<InlayHint>::new());
    };
    let analysis = module.analyze();
    let mut hints: Vec<_> = analysis
        .parameter_type_hints(&document.parsed, &document.text, file)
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
    hints.extend(analysis.inferred_throws(file).iter().filter_map(|hint| {
        let position = position::position(&document.text, hint.offset);
        (params.range.start <= position && position < params.range.end).then(|| InlayHint {
            position,
            label: hint.label.clone().into(),
            kind: None,
            text_edits: None,
            tooltip: Some(lsp_types::InlayHintTooltip::String(
                "Inferred from errors that can escape this body.".into(),
            )),
            padding_left: None,
            padding_right: Some(true),
            data: None,
        })
    }));
    hints.sort_by_key(|hint| hint.position);
    Response::new_ok(request.id, hints)
}
