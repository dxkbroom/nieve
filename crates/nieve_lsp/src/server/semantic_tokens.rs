use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    SemanticToken, SemanticTokenModifier, SemanticTokenType, SemanticTokens,
    SemanticTokensFullOptions, SemanticTokensLegend, SemanticTokensOptions, SemanticTokensParams,
};

use super::documents::{View, unwind};
use crate::position::position;

pub(super) fn options() -> SemanticTokensOptions {
    SemanticTokensOptions {
        legend: SemanticTokensLegend {
            token_types: vec![SemanticTokenType::INTERFACE],
            token_modifiers: vec![SemanticTokenModifier::DECLARATION],
        },
        full: Some(SemanticTokensFullOptions::Bool(true)),
        ..SemanticTokensOptions::default()
    }
}

pub(super) fn respond(request: Request, documents: &View) -> Response {
    let params: SemanticTokensParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    let uri = params.text_document.uri;
    let mut data = Vec::new();
    if let Some(document) = documents.get(&uri)
        && let Some((package, file)) = documents.open_file(&uri)
    {
        let snapshot = documents.snapshot();
        let mut previous = lsp_types::Position::default();
        for (span, declaration) in unwind(snapshot.trait_occurrences(package, file)) {
            let start = position(document.text, span.start);
            let end = position(document.text, span.end);
            if start.line != end.line || start == end {
                continue;
            }
            let delta_line = start.line - previous.line;
            let delta_start = if delta_line == 0 {
                start.character - previous.character
            } else {
                start.character
            };
            data.push(SemanticToken {
                delta_line,
                delta_start,
                length: end.character - start.character,
                token_type: 0,
                token_modifiers_bitset: u32::from(declaration),
            });
            previous = start;
        }
    }
    Response::new_ok(
        request.id,
        SemanticTokens {
            result_id: None,
            data,
        },
    )
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use lsp_types::{SemanticTokenType, SemanticTokens};
    use serde_json::json;

    use crate::server::documents::Documents;

    #[test]
    fn labels_trait_declarations_and_uses_as_interfaces() {
        let uri = "file:///interfaces.nv";
        let source = "trait Source {}\nfunction use_source(_ source: Source) -> Unit { () }";
        let mut documents = Documents::default();
        documents.update(Notification::new(
            "textDocument/didOpen".into(),
            json!({ "textDocument": { "uri": uri, "version": 1, "languageId": "nieve", "text": source } }),
        )).unwrap();
        let response = super::respond(
            Request::new(
                1.into(),
                "textDocument/semanticTokens/full".into(),
                json!({ "textDocument": { "uri": uri } }),
            ),
            &documents.view(),
        );
        let tokens: SemanticTokens =
            serde_json::from_value(response.response_result.unwrap()).unwrap();
        assert_eq!(
            super::options().legend.token_types,
            vec![SemanticTokenType::INTERFACE]
        );
        assert_eq!(tokens.data.len(), 2);
        assert_eq!(tokens.data[0].delta_start, 6);
        assert_eq!(tokens.data[0].token_modifiers_bitset, 1);
        assert_eq!(tokens.data[1].delta_line, 1);
        assert_eq!(tokens.data[1].length, 6);
        assert_eq!(tokens.data[1].token_modifiers_bitset, 0);
    }
}
