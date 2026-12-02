use std::collections::BTreeMap;

use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{DocumentSymbolParams, Location};
use serde_json::{Value, json};

use super::documents::Documents;
use crate::position;

pub(super) fn respond(request: Request, documents: &Documents) -> Response {
    let mut params = request.params;
    let name = match params
        .as_object_mut()
        .and_then(|params| params.remove("name"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(name),
        _ => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                "expected a function or struct name".into(),
            );
        }
    };
    let params: DocumentSymbolParams = match serde_json::from_value(params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };

    let uri = &params.text_document.uri;
    let module = documents.module(uri);
    let mut families = BTreeMap::<_, Vec<_>>::new();
    if let Some(file) = module.index(uri) {
        let analysis = module.analyze();
        for callable in analysis.callable_declarations(&module.sources(), file, name.as_deref()) {
            let (uri, document) = module.file(callable.file);
            let location = Location::new(
                uri.clone(),
                position::lsp_range(&document.text, callable.span),
            );
            families.entry(callable.name).or_default().push(json!({
                "signature": callable.signature,
                "declaration": callable.declaration,
                "location": location,
            }));
        }
    }
    let response: Vec<_> = families
        .into_iter()
        .map(|(name, overloads)| json!({ "name": name, "overloads": overloads }))
        .collect();
    Response::new_ok(request.id, response)
}
