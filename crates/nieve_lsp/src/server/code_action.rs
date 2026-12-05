use lsp_server::{ErrorCode, Request, Response};
use lsp_types::{CodeAction, CodeActionKind, CodeActionParams, TextEdit, WorkspaceEdit};

use super::documents::{View, lsp_diagnostic, unwind};
use super::rename::workspace_edit;
use crate::position::{byte_offset, lsp_range};

pub(super) fn respond(request: Request, documents: &View) -> Response {
    let params: CodeActionParams = match serde_json::from_value(request.params) {
        Ok(params) => params,
        Err(error) => {
            return Response::new_err(
                request.id,
                ErrorCode::InvalidParams as i32,
                error.to_string(),
            );
        }
    };
    Response::new_ok(request.id, actions(documents, params).unwrap_or_default())
}

fn actions(documents: &View, params: CodeActionParams) -> Option<Vec<CodeAction>> {
    if let Some(only) = params.context.only
        && !only
            .iter()
            .any(|kind| kind.as_str().is_empty() || *kind == CodeActionKind::QUICKFIX)
    {
        return None;
    }
    let uri = params.text_document.uri;
    let document = documents.get(&uri)?;
    let start = byte_offset(document.text, params.range.start)?;
    let end = byte_offset(document.text, params.range.end)?;
    if start > end {
        return None;
    }
    let (package, file) = documents.open_file(&uri)?;
    let snapshot = documents.snapshot();
    let fixes = unwind(snapshot.import_fixes(package, file, start..end));
    let preferred = fixes.len() == 1;
    let mut actions: Vec<_> = fixes
        .into_iter()
        .map(|fix| {
            let edit = TextEdit::new(
                lsp_range(document.text, fix.offset..fix.offset),
                fix.insertion,
            );
            CodeAction {
                title: format!("Import {} from {}", fix.name, fix.module),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![lsp_diagnostic(document.text, &fix.diagnostic)]),
                edit: Some(WorkspaceEdit {
                    changes: Some([(uri.clone(), vec![edit])].into_iter().collect()),
                    ..WorkspaceEdit::default()
                }),
                is_preferred: preferred.then_some(true),
                ..CodeAction::default()
            }
        })
        .collect();
    actions.extend(
        unwind(snapshot.constant_name_fixes(package, file, start..end))
            .into_iter()
            .map(|fix| CodeAction {
                title: format!("Rename constant to {}", fix.new_name),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![lsp_diagnostic(document.text, &fix.diagnostic)]),
                edit: workspace_edit(documents, fix.edits, &fix.new_name),
                is_preferred: Some(true),
                ..CodeAction::default()
            }),
    );
    actions.extend(
        unwind(snapshot.call_fixes(package, file, start..end))
            .into_iter()
            .map(|fix| {
                let edits = fix
                    .edits
                    .into_iter()
                    .map(|(range, text)| TextEdit::new(lsp_range(document.text, range), text))
                    .collect();
                CodeAction {
                    title: format!("Use {}", fix.label),
                    kind: Some(CodeActionKind::QUICKFIX),
                    diagnostics: Some(vec![lsp_diagnostic(document.text, &fix.diagnostic)]),
                    edit: Some(WorkspaceEdit {
                        changes: Some([(uri.clone(), edits)].into_iter().collect()),
                        ..WorkspaceEdit::default()
                    }),
                    ..CodeAction::default()
                }
            }),
    );
    Some(actions)
}

#[cfg(test)]
mod tests {
    use lsp_server::{Notification, Request};
    use nieve_session::{PackageKind, Session, VfsPath};
    use serde_json::{Value, json};

    use crate::{position::position, server::documents::Documents};

    /// The diagnostics of `source` as a loose file.
    fn diagnostics(source: &str) -> Vec<nieve_analysis::Diagnostic> {
        let mut session = Session::new();
        let file = session.set_file_text(VfsPath::in_memory("/memory/main.nv"), source.into());
        let package = session.set_package(
            VfsPath::in_memory("/memory"),
            PackageKind::Detached,
            None,
            vec![file],
        );
        session
            .snapshot()
            .diagnostics(package, file)
            .unwrap()
            .unwrap()
    }

    fn fixes_at(source: &str, offset: usize) -> Vec<Value> {
        let uri = "file:///constant_name.nv";
        let mut documents = Documents::default();
        documents
            .update(Notification::new(
                "textDocument/didOpen".into(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": source },
                }),
            ))
            .unwrap();
        let cursor = position(source, offset);
        let response = super::respond(
            Request::new(
                1.into(),
                "textDocument/codeAction".into(),
                json!({
                    "textDocument": { "uri": uri },
                    "range": { "start": cursor, "end": cursor },
                    "context": { "diagnostics": [], "only": ["quickfix"] },
                }),
            ),
            &documents.view(),
        );
        serde_json::from_value(response.response_result.unwrap()).unwrap()
    }

    #[test]
    fn changes_the_local_binding_for_a_writable_receiver() {
        let source = include_str!("../../../../examples/semantics/invalid/immutable_receiver.nv");
        let offset = source.find("counter.increment").unwrap();
        let fixes = fixes_at(source, offset);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0]["title"], "Use `var counter`");
        assert_eq!(
            fixes[0]["diagnostics"][0]["code"],
            "nv::semantic::immutable_receiver"
        );
        let edit = &fixes[0]["edit"]["changes"]["file:///constant_name.nv"][0];
        let let_start = source.find("let counter").unwrap();
        assert_eq!(
            edit["range"],
            json!({
                "start": position(source, let_start),
                "end": position(source, let_start + "let".len()),
            })
        );
        assert_eq!(edit["newText"], "var");
        assert!(diagnostics(&source.replacen("let counter", "var counter", 1)).is_empty());
    }

    #[test]
    fn replaces_a_collection_trait_annotation_for_a_storage_method() {
        let source = indoc::indoc! {r#"
            function sample() -> Unit {
                var values: List<Int> = [1, 2];
                values.push(3);
            }
        "#};
        let offset = source.find("push").unwrap();
        let fixes = fixes_at(source, offset);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0]["title"], "Use Vec<Int>");
        let edit = &fixes[0]["edit"]["changes"]["file:///constant_name.nv"][0];
        let annotation = source.find("List<Int>").unwrap();
        assert_eq!(
            edit["range"],
            json!({
                "start": position(source, annotation),
                "end": position(source, annotation + "List<Int>".len()),
            })
        );
        assert_eq!(edit["newText"], "Vec<Int>");
        assert!(diagnostics(&source.replacen("List<Int>", "Vec<Int>", 1)).is_empty());
    }

    #[test]
    fn qualifies_ambiguous_collection_initializers() {
        let source = "function publish(_ value: List<Int>) -> Int { 1 }
function publish(_ value: Set<Int>) -> Int { 2 }
function run() -> Int { publish([1, 2]) }";
        let offset = source.find("[1, 2]").unwrap();
        let fixes = fixes_at(source, offset);
        assert_eq!(fixes.len(), 2);
        for (fix, ty) in fixes.iter().zip(["List<Int>", "Set<Int>"]) {
            assert_eq!(fix["title"], format!("Use {ty}"));
            let edit = &fix["edit"]["changes"]["file:///constant_name.nv"][0];
            let insertion = edit["newText"].as_str().unwrap();
            assert_eq!(insertion, format!("{ty} "));
            let mut updated = source.to_owned();
            updated.insert_str(offset, insertion);
            assert!(diagnostics(&updated).is_empty());
        }
    }

    #[test]
    fn renames_constant_declarations_and_their_bound_references() {
        let source = "const retryDelay = 2;
function local_delay() -> Int {
    const retryDelay = 3;
    retryDelay
}
function standard_delay() -> Int {
    retryDelay
}";
        for (ordinal, expected_lines) in [(0, [0, 6]), (1, [2, 3])] {
            let offset = source.match_indices("retryDelay").nth(ordinal).unwrap().0;
            let fixes = fixes_at(source, offset);
            assert_eq!(fixes.len(), 1);
            assert_eq!(fixes[0]["title"], "Rename constant to RETRY_DELAY");
            assert_eq!(
                fixes[0]["diagnostics"][0]["code"],
                "nv::semantic::constant_name"
            );
            let edits = fixes[0]["edit"]["changes"]["file:///constant_name.nv"]
                .as_array()
                .unwrap();
            assert_eq!(edits.len(), 2);
            for (edit, line) in edits.iter().zip(expected_lines) {
                assert_eq!(edit["newText"], "RETRY_DELAY");
                assert_eq!(edit["range"]["start"]["line"], line);
            }
        }
    }

    #[test]
    fn omits_the_fix_when_the_new_name_would_capture_a_reference() {
        let source = "const retryDelay = 2;
function read() -> Int {
    let RETRY_DELAY = 4;
    retryDelay
}";
        assert!(fixes_at(source, source.find("retryDelay").unwrap()).is_empty());
    }
}
