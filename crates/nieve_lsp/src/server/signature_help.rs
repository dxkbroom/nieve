use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    ParameterInformation, ParameterLabel, SignatureHelp, SignatureHelpParams, SignatureInformation,
};

use super::documents::View;
use crate::position;

pub(super) fn respond(request: Request, documents: &View) -> Response {
    let params: SignatureHelpParams = match serde_json::from_value(request.params) {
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
            let offset = position::byte_offset(document.text, params.position)?;
            let module = documents.module(&params.text_document.uri);
            let file = module.index(&params.text_document.uri)?;
            let help = module
                .analyze()
                .call_signature(&module.sources(), file, offset)?;
            Some(SignatureHelp {
                signatures: help
                    .signatures
                    .into_iter()
                    .map(|signature| SignatureInformation {
                        label: signature.label.into_owned(),
                        documentation: None,
                        parameters: Some(
                            signature
                                .parameters
                                .into_iter()
                                .map(|parameter| ParameterInformation {
                                    label: ParameterLabel::Simple(parameter.into_owned()),
                                    documentation: None,
                                })
                                .collect(),
                        ),
                        active_parameter: None,
                    })
                    .collect(),
                active_signature: Some(0),
                active_parameter: help
                    .active_parameter
                    .and_then(|index| index.try_into().ok()),
            })
        });
    Response::new_ok(request.id, result)
}

#[cfg(test)]
mod tests {
    use indoc::indoc;
    use lsp_server::{Notification, Request};
    use serde_json::json;

    use super::position;
    use crate::server::{documents::Documents, respond};

    #[test]
    fn signature_help_tracks_the_innermost_call_during_edits() {
        let uri = "file:///signature_help.nv";
        let declarations = "\
function choose(value input: Int, _ fallback: Int) -> Int { input }
function zero() -> Int { 0 }
function ambiguous() -> Int { 0 }
function ambiguous() -> Int { 1 }
function pick(left: Int) -> Int { left }
function pick(right: Int) -> Int { right }
";
        let choose = "function choose(value input: Int, _ fallback: Int) -> Int";
        let zero = "function zero() -> Int";
        let pick_left = "function pick(left: Int) -> Int";
        let pick_right = "function pick(right: Int) -> Int";
        let cases = [
            (
                "function main() -> Int { choose(¦",
                Some((vec![choose], Some(0))),
            ),
            (
                "function main() -> Int { choose(value: 42, ¦",
                Some((vec![choose], Some(1))),
            ),
            (
                "function main() -> Int { choose(value: 4¦2, 0) }",
                Some((vec![choose], Some(0))),
            ),
            (
                "function main() -> Int { choose(value: choose(value: 1, ¦2), 3) }",
                Some((vec![choose], Some(1))),
            ),
            (
                "function main() -> Int { choose(value: choose(value: 1, 2)¦, 3) }",
                Some((vec![choose], Some(0))),
            ),
            (
                "function main() -> Int { choose(value: zero(¦), 2) }",
                Some((vec![zero], None)),
            ),
            (
                indoc! {r#"
                    function main() -> Int { choose(// 雪 ❄
                        value: 1, ¦2) }"#},
                Some((vec![choose], Some(1))),
            ),
            (
                indoc! {r#"
                    function main() -> Int { choose(// snow,¦
                        1, 2) }"#},
                None,
            ),
            ("function main(_ choose: Int) -> Int { choose(¦", None),
            ("function main() -> Int { ambiguous(¦) }", None),
            ("function main() -> Int { missing(¦) }", None),
            ("function main(¦) -> Int { choose(value: 1, 2) }", None),
            ("function main() -> Int { choose(value: 1, 2)¦ }", None),
            (
                "function main() -> Int { pick(¦",
                Some((vec![pick_left, pick_right], Some(0))),
            ),
            (
                "function main() -> Int { pick(right:¦",
                Some((vec![pick_right], Some(0))),
            ),
            (
                "function main() -> Int { pick(left: 1¦",
                Some((vec![pick_left], Some(0))),
            ),
        ];

        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": {
                        "uri": uri, "languageId": "nieve", "version": 1, "text": declarations,
                    },
                }),
            ))
            .unwrap();
        for (index, (body, expected)) in cases.into_iter().enumerate() {
            let marked = format!("{declarations}{body}");
            let offset = marked.find('¦').unwrap();
            let text = marked.replace('¦', "");
            let cursor = position::position(&text, offset);
            documents
                .update(Notification::new(
                    "textDocument/didChange".to_owned(),
                    json!({
                        "textDocument": { "uri": uri, "version": index + 2 },
                        "contentChanges": [{ "text": text }],
                    }),
                ))
                .unwrap();

            let response = respond(
                Request::new(
                    1.into(),
                    "textDocument/signatureHelp".to_owned(),
                    json!({
                        "textDocument": { "uri": uri },
                        "position": cursor,
                    }),
                ),
                &documents,
                false,
            );
            let result = response.response_result.unwrap();
            if let Some((labels, active)) = expected {
                let signatures: Vec<_> = labels
                    .into_iter()
                    .map(|label| {
                        let parameters = if label == choose {
                            json!([{ "label": "value input: Int" }, { "label": "_ fallback: Int" }])
                        } else if label == pick_left {
                            json!([{ "label": "left: Int" }])
                        } else if label == pick_right {
                            json!([{ "label": "right: Int" }])
                        } else {
                            json!([])
                        };
                        json!({ "label": label, "parameters": parameters })
                    })
                    .collect();
                assert_eq!(result["signatures"], json!(signatures), "{body}");
                assert_eq!(result["activeSignature"], json!(0), "{body}");
                assert_eq!(
                    result.get("activeParameter").cloned(),
                    active.map(|active| json!(active)),
                    "{body}"
                );
            } else {
                assert!(result.is_null(), "{body}: {result}");
            }
        }
    }
}
