use std::collections::BTreeMap;

use lsp_server::{ErrorCode, Request, Response};
use lsp_types::DocumentSymbolParams;
use serde_json::{Value, json};

use nieve_session::{Declaration, Location};

use super::documents::{View, unwind};

pub(super) fn respond(request: Request, documents: &View) -> Response {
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
    let mut families = BTreeMap::<_, Vec<_>>::new();
    if let Some((package, file)) = documents.open_file(uri) {
        let declarations = unwind(documents.snapshot().callable_declarations(
            package,
            file,
            name.as_deref(),
        ));
        for Declaration { file, declaration } in declarations {
            let Some(location) = documents.location(&Location {
                file,
                span: declaration.span,
            }) else {
                continue;
            };
            families.entry(declaration.name).or_default().push(json!({
                "signature": declaration.signature,
                "declaration": declaration.declaration,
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
