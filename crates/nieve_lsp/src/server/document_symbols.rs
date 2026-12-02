use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, Location, SymbolInformation,
    SymbolKind, Uri,
};
use nieve_frontend::ast::{Function, Parameter};

use super::documents::Documents;
use crate::position::lsp_range;

pub(super) fn respond(request: Request, documents: &Documents, hierarchical: bool) -> Response {
    let params: DocumentSymbolParams = match serde_json::from_value(request.params) {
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
    let symbols = documents.get(&uri).map_or_else(Vec::new, |document| {
        document
            .parsed
            .ast(&document.text)
            .functions
            .into_iter()
            .filter_map(|function| function_symbol(&document.text, function))
            .collect()
    });
    let result = if hierarchical {
        DocumentSymbolResponse::Nested(symbols)
    } else {
        let mut flat = Vec::new();
        flatten(&uri, None, symbols, &mut flat);
        DocumentSymbolResponse::Flat(flat)
    };
    Response::new_ok(request.id, result)
}

#[allow(deprecated)]
fn function_symbol(source: &str, function: Function<'_>) -> Option<DocumentSymbol> {
    let name = function.name?;
    let detail = function
        .body
        .and_then(|body| source.get(function.span.start..body.span.start))
        .map(|header| header.trim_end().to_owned());
    let children: Vec<_> = function
        .parameters
        .into_iter()
        .filter_map(|parameter| parameter_symbol(source, parameter))
        .collect();
    Some(DocumentSymbol {
        name: name.text.to_owned(),
        detail,
        kind: SymbolKind::FUNCTION,
        tags: None,
        deprecated: None,
        range: lsp_range(source, function.span),
        selection_range: lsp_range(source, name.span),
        children: (!children.is_empty()).then_some(children),
    })
}

#[allow(deprecated)]
fn parameter_symbol(source: &str, parameter: Parameter<'_>) -> Option<DocumentSymbol> {
    let binding = parameter.binding?;
    Some(DocumentSymbol {
        name: binding.text.to_owned(),
        detail: parameter
            .ty
            .and_then(|ty| source.get(ty.span))
            .map(str::to_owned),
        kind: SymbolKind::VARIABLE,
        tags: None,
        deprecated: None,
        range: lsp_range(source, parameter.span),
        selection_range: lsp_range(source, binding.span),
        children: None,
    })
}

#[allow(deprecated)]
fn flatten(
    uri: &Uri,
    parent: Option<&str>,
    symbols: Vec<DocumentSymbol>,
    flat: &mut Vec<SymbolInformation>,
) {
    for symbol in symbols {
        let name = symbol.name;
        let children = symbol.children;
        flat.push(SymbolInformation {
            name: name.clone(),
            kind: symbol.kind,
            tags: symbol.tags,
            deprecated: None,
            location: Location::new(uri.clone(), symbol.range),
            container_name: parent.map(str::to_owned),
        });
        if let Some(children) = children {
            flatten(uri, Some(&name), children, flat);
        }
    }
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use serde_json::{Value, json};

    use crate::server::{documents::Documents, respond};

    fn open(uri: &str, text: &str) -> Documents {
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".to_owned(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": text }
                }),
            ))
            .unwrap();
        documents
    }

    fn request(uri: &str) -> Request {
        Request::new(
            1.into(),
            "textDocument/documentSymbol".to_owned(),
            json!({ "textDocument": { "uri": uri } }),
        )
    }

    fn range(line: u32, start: u32, end: u32) -> Value {
        json!({
            "start": { "line": line, "character": start },
            "end": { "line": line, "character": end },
        })
    }

    #[test]
    fn document_symbols_nest_functions_and_parameters() {
        let uri = "file:///document_symbols.nv";
        let text = "\
function greet(name: Text, _ times: Int) -> Text { name }
function answer() -> Int { 42 }";
        let documents = open(uri, text);

        let nested = respond(request(uri), &documents, true)
            .response_result
            .unwrap();
        assert_eq!(
            nested,
            json!([
                {
                    "name": "greet",
                    "detail": "function greet(name: Text, _ times: Int) -> Text",
                    "kind": 12,
                    "range": range(0, 0, 57),
                    "selectionRange": range(0, 9, 14),
                    "children": [
                        {
                            "name": "name",
                            "detail": "Text",
                            "kind": 13,
                            "range": range(0, 15, 25),
                            "selectionRange": range(0, 15, 19),
                        },
                        {
                            "name": "times",
                            "detail": "Int",
                            "kind": 13,
                            "range": range(0, 27, 39),
                            "selectionRange": range(0, 29, 34),
                        },
                    ],
                },
                {
                    "name": "answer",
                    "detail": "function answer() -> Int",
                    "kind": 12,
                    "range": range(1, 0, 31),
                    "selectionRange": range(1, 9, 15),
                },
            ])
        );

        let flat = respond(request(uri), &documents, false)
            .response_result
            .unwrap();
        assert_eq!(
            flat,
            json!([
                {
                    "name": "greet",
                    "kind": 12,
                    "location": { "uri": uri, "range": range(0, 0, 57) },
                },
                {
                    "name": "name",
                    "kind": 13,
                    "location": { "uri": uri, "range": range(0, 15, 25) },
                    "containerName": "greet",
                },
                {
                    "name": "times",
                    "kind": 13,
                    "location": { "uri": uri, "range": range(0, 27, 39) },
                    "containerName": "greet",
                },
                {
                    "name": "answer",
                    "kind": 12,
                    "location": { "uri": uri, "range": range(1, 0, 31) },
                },
            ])
        );
    }

    #[test]
    fn document_symbols_are_empty_without_functions() {
        let uri = "file:///empty.nv";
        let documents = open(uri, "// nothing yet\n");

        for hierarchical in [true, false] {
            let response = respond(request(uri), &documents, hierarchical);
            assert_eq!(response.response_result.unwrap(), json!([]));
        }

        let response = respond(request("file:///missing.nv"), &documents, true);
        assert_eq!(response.response_result.unwrap(), json!([]));
    }
}
