use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{InlayHint, InlayHintKind, InlayHintParams};

use super::documents::{View, unwind};
use crate::position;

pub(super) fn respond(request: Request, documents: &View) -> Response {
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
    let Some((package, file)) = documents.open_file(&params.text_document.uri) else {
        return Response::new_ok(request.id, Vec::<InlayHint>::new());
    };
    let snapshot = documents.snapshot();
    let mut hints: Vec<_> = unwind(snapshot.parameter_type_hints(package, file))
        .into_iter()
        .filter_map(|hint| {
            let position = position::position(document.text, hint.offset);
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
    hints.extend(
        unwind(snapshot.binding_type_hints(package, file))
            .into_iter()
            .filter_map(|(offset, ty)| {
                let position = position::position(document.text, offset);
                (params.range.start <= position && position < params.range.end).then(|| InlayHint {
                    position,
                    label: format!(": {ty}").into(),
                    kind: Some(InlayHintKind::TYPE),
                    text_edits: None,
                    tooltip: None,
                    padding_left: None,
                    padding_right: None,
                    data: None,
                })
            }),
    );
    hints.extend(
        unwind(snapshot.inferred_throws(package, file))
            .iter()
            .filter_map(|hint| {
                let position = position::position(document.text, hint.offset);
                (params.range.start <= position && position < params.range.end).then(|| InlayHint {
                    position,
                    label: hint.label.clone().into(),
                    kind: None,
                    text_edits: None,
                    tooltip: Some(lsp_types::InlayHintTooltip::String(
                        "Inferred from effects that can escape this body.".into(),
                    )),
                    padding_left: None,
                    padding_right: Some(true),
                    data: None,
                })
            }),
    );
    hints.sort_by_key(|hint| hint.position);
    Response::new_ok(request.id, hints)
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
    use serde_json::json;

    use super::respond;
    use crate::server::documents::Documents;

    #[test]
    fn shows_inferred_binding_types_after_unannotated_let_names() {
        let uri = "file:///binding_hints.nv";
        let source = "function first_batch<T>(_ batch: List<T>) -> List<T> { batch }
function readings() -> List<Int> {
    let first = first_batch<Int>([10, 12]);
    let next = first_batch([14]);
    let stated: List<Int> = [16];
    let unresolved = missing();
    var mutable = 18;
    next
}";
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".into(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": source }
                }),
            ))
            .unwrap();
        let response = respond(
            Request::new(
                1.into(),
                "textDocument/inlayHint".into(),
                json!({
                    "textDocument": { "uri": uri },
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 9, "character": 0 } }
                }),
            ),
            &documents.view(),
        );
        let hints: Vec<InlayHint> =
            serde_json::from_value(response.response_result.unwrap()).unwrap();
        let bindings: Vec<_> = hints
            .into_iter()
            .filter_map(|hint| match hint.label {
                InlayHintLabel::String(label) if label.starts_with(':') => {
                    Some((hint.position, label, hint.kind))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            bindings,
            [
                (
                    Position::new(2, 13),
                    ": List<Int>".into(),
                    Some(InlayHintKind::TYPE)
                ),
                (
                    Position::new(3, 12),
                    ": List<Int>".into(),
                    Some(InlayHintKind::TYPE)
                ),
            ]
        );
    }
}
