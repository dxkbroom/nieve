//! Signature and struct queries: their values, and that body edits leave them cached.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use nieve_analysis::db::{
    FieldData, FunctionSignature, ParameterSignature, function_signature, package_functions,
    package_structs, struct_data,
};
use nieve_base::VfsPath;
use salsa::EventKind;

use super::{PackageKind, Session, Snapshot, StdVfs};

fn signature(snapshot: &Snapshot, package: super::PackageData, name: &str) -> FunctionSignature {
    package_functions(&snapshot.db, package)
        .iter()
        .filter_map(|&function| function_signature(&snapshot.db, function).clone())
        .find(|signature| signature.name.as_deref() == Some(name))
        .unwrap()
}

fn parameter(label: Option<&str>, binding: &str, ty: &str) -> ParameterSignature {
    ParameterSignature {
        label: label.map(str::to_owned),
        binding: Some(binding.to_owned()),
        ty: Some(ty.to_owned()),
        has_default: false,
    }
}

#[test]
fn signatures_and_struct_shapes_come_from_the_package_scope() {
    let mut session = Session::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/packages/upload_client");
    let package = session.load_package(&root).unwrap();
    let snapshot = session.snapshot();
    let db = &snapshot.db;

    let checked = signature(&snapshot, package, "checked_length");
    assert_eq!(
        checked.parameters,
        vec![
            parameter(None, "start", "Int"),
            parameter(None, "end_exclusive", "Int")
        ]
    );
    assert_eq!(checked.return_type.as_deref(), Some("Int"));
    assert_eq!(checked.error_type.as_deref(), Some("InvalidRange"));
    assert_eq!(checked.initializer_of, None);
    assert_eq!(
        checked.declared_type,
        "function(Int, Int) -> Int throws InvalidRange"
    );
    assert_eq!(
        signature(&snapshot, package, "validate_chunk").declared_type,
        "function(Int, Int) -> Unit"
    );
    assert!(!checked.public);

    let (index, chunk) = package_structs(db, package)
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| Some((index, struct_data(db, id).clone()?)))
        .find(|(_, data)| data.name == "UploadChunk")
        .unwrap();
    assert!(chunk.public);
    let field = |name: &str, mutable, has_default| FieldData {
        name: Some(name.to_owned()),
        ty: Some("Int".to_owned()),
        mutable,
        has_default,
    };
    assert_eq!(
        chunk.fields,
        vec![
            field("offset", false, false),
            field("length", false, false),
            field("attempts_made", true, true)
        ]
    );
    assert_eq!(chunk.initializers.len(), 2);
    let functions = package_functions(db, package);
    let initializers: Vec<_> = chunk
        .initializers
        .iter()
        .map(|&position| function_signature(db, functions[position]).clone().unwrap())
        .collect();
    assert_eq!(
        initializers[1].parameters,
        vec![
            parameter(Some("start"), "start", "Int"),
            parameter(Some("end_exclusive"), "end_exclusive", "Int")
        ]
    );
    assert!(
        initializers
            .iter()
            .all(|initializer| initializer.initializer_of == Some(index)
                && initializer.error_type.as_deref() == Some("InvalidRange"))
    );
}

#[test]
fn editing_a_body_leaves_signatures_cached() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut session = Session::with_event_log(Box::new(StdVfs), log.clone());
    let path = VfsPath::in_memory("/memory/main.nv");
    let source = |parameters: &str, body: &str| {
        format!(
            "struct Point {{ x: Int }}\n\nfunction helper({parameters}) -> Int {{ {body} }}\n\nfunction main() -> Int {{ helper(value: 1) }}\n"
        )
    };
    let file = session.set_file_text(path.clone(), source("value: Int", "value").into());
    let package = session.set_package(
        VfsPath::in_memory("/memory"),
        PackageKind::Detached,
        None,
        vec![file],
    );
    let read = |session: &Session| {
        let snapshot = session.snapshot();
        let helper = signature(&snapshot, package, "helper");
        let main = signature(&snapshot, package, "main");
        for &id in package_structs(&snapshot.db, package) {
            let _ = struct_data(&snapshot.db, id);
        }
        (helper, main)
    };
    let executed = |session: &Session| -> Vec<String> {
        std::mem::take(&mut *log.lock().unwrap())
            .into_iter()
            .filter_map(|event| match event.kind {
                EventKind::WillExecute { database_key } => Some(database_key),
                _ => None,
            })
            .map(|key| {
                salsa::Database::ingredient_debug_name(&session.db, key.ingredient_index())
                    .into_owned()
            })
            .collect()
    };
    let (_, main) = read(&session);
    assert!(executed(&session).contains(&"function_signature".to_owned()));

    session.set_file_text(
        path.clone(),
        source("value: Int", "let copied: Int = value;\n    copied").into(),
    );
    let (helper, unchanged) = read(&session);
    let ran = executed(&session);
    for query in ["package_scope", "function_signature", "struct_data"] {
        assert!(!ran.contains(&query.to_owned()), "{query}: {ran:?}");
    }
    assert_eq!(
        helper.parameters,
        vec![parameter(Some("value"), "value", "Int")]
    );
    assert_eq!(unchanged, main);

    session.set_file_text(path, source("value: Int, scale: Int", "value").into());
    let (helper, unchanged) = read(&session);
    let ran = executed(&session);
    assert!(ran.contains(&"function_signature".to_owned()), "{ran:?}");
    assert_eq!(helper.parameters.len(), 2);
    assert_eq!(unchanged, main);
}
