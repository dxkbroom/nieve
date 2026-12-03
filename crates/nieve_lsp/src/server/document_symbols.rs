use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{
    DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, Location, SymbolInformation,
    SymbolKind, Uri,
};
use nieve_analysis::ast::{Enum, Function, Parameter};

use super::documents::View;
use crate::position::lsp_range;

pub(super) fn respond(request: Request, documents: &View, hierarchical: bool) -> Response {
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
        let ast = document.parsed.ast(document.text);
        let mut symbols: Vec<_> = ast
            .functions
            .into_iter()
            .filter_map(|function| {
                let start = function.span.start;
                function_symbol(document.text, function).map(|symbol| (start, symbol))
            })
            .collect();
        symbols.extend(ast.enums.into_iter().filter_map(|enumeration| {
            let start = enumeration.span.start;
            enum_symbol(document.text, enumeration).map(|symbol| (start, symbol))
        }));
        symbols.sort_by_key(|(start, _)| *start);
        symbols.into_iter().map(|(_, symbol)| symbol).collect()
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
fn function_symbol(source: &str, function: Function) -> Option<DocumentSymbol> {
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
        name: name.text.to_string(),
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
fn enum_symbol(source: &str, enumeration: Enum) -> Option<DocumentSymbol> {
    let name = enumeration.name?;
    let children: Vec<_> = enumeration
        .variants
        .into_iter()
        .filter_map(|variant| {
            let variant_name = variant.name?;
            Some(DocumentSymbol {
                name: variant_name.text.to_string(),
                detail: None,
                kind: SymbolKind::ENUM_MEMBER,
                tags: None,
                deprecated: None,
                range: lsp_range(source, variant.span),
                selection_range: lsp_range(source, variant_name.span),
                children: None,
            })
        })
        .collect();
    Some(DocumentSymbol {
        name: name.text.to_string(),
        detail: source.get(enumeration.span.clone()).map(|text| {
            text.lines()
                .next()
                .unwrap_or(text)
                .trim_end_matches('{')
                .trim()
                .to_owned()
        }),
        kind: SymbolKind::ENUM,
        tags: None,
        deprecated: None,
        range: lsp_range(source, enumeration.span),
        selection_range: lsp_range(source, name.span),
        children: (!children.is_empty()).then_some(children),
    })
}

#[allow(deprecated)]
fn parameter_symbol(source: &str, parameter: Parameter) -> Option<DocumentSymbol> {
    let binding = parameter.binding?;
    Some(DocumentSymbol {
        name: binding.text.to_string(),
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
    fn document_symbols_include_enums_and_variants() {
        let uri = "file:///enums.nv";
        let text = "enum Color { Red, Blue }\n";
        let documents = open(uri, text);
        let nested = respond(request(uri), &documents, true)
            .response_result
            .unwrap();
        assert_eq!(
            nested,
            json!([{
                "name": "Color",
                "detail": "enum Color { Red, Blue }",
                "kind": 10,
                "range": range(0, 0, 24),
                "selectionRange": range(0, 5, 10),
                "children": [
                    {
                        "name": "Red",
                        "kind": 22,
                        "range": range(0, 13, 16),
                        "selectionRange": range(0, 13, 16),
                    },
                    {
                        "name": "Blue",
                        "kind": 22,
                        "range": range(0, 18, 22),
                        "selectionRange": range(0, 18, 22),
                    },
                ],
            }])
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
