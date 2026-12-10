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
    // Missing or empty `only` means every supported kind. Clients such as Neovim's
    // default `gra` omit the filter entirely.
    let only = params
        .context
        .only
        .as_ref()
        .filter(|kinds| !kinds.is_empty());
    let wants = |kind: &CodeActionKind| {
        only.is_none_or(|kinds| {
            kinds.iter().any(|requested| {
                requested.as_str().is_empty()
                    || requested == kind
                    || kind
                        .as_str()
                        .starts_with(&format!("{}.", requested.as_str()))
            })
        })
    };
    let wants_quickfix = wants(&CodeActionKind::QUICKFIX);
    let wants_refactor = wants(&CodeActionKind::REFACTOR);
    if !wants_quickfix && !wants_refactor {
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
    let mut actions = Vec::new();
    if wants_quickfix {
        let fixes = unwind(snapshot.import_fixes(package, file, start..end));
        let preferred = fixes.len() == 1;
        actions.extend(fixes.into_iter().map(|fix| {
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
        }));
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
    }
    if wants_refactor {
        let refactor = |title: String, edits: Vec<(std::ops::Range<usize>, String)>| {
            let edits = edits
                .into_iter()
                .map(|(range, text)| TextEdit::new(lsp_range(document.text, range), text))
                .collect();
            CodeAction {
                title,
                kind: Some(CodeActionKind::REFACTOR),
                edit: Some(WorkspaceEdit {
                    changes: Some([(uri.clone(), edits)].into_iter().collect()),
                    ..WorkspaceEdit::default()
                }),
                ..CodeAction::default()
            }
        };
        actions.extend(
            unwind(snapshot.throws_fixes(package, file, start..end))
                .into_iter()
                .map(|fix| refactor(fix.title, fix.edits)),
        );
        actions.extend(
            unwind(snapshot.binding_fixes(package, file, start..end))
                .into_iter()
                .map(|fix| refactor(fix.title, fix.edits)),
        );
    }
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
        actions_at(source, offset, &["quickfix"])
    }

    fn actions_at(source: &str, offset: usize, only: &[&str]) -> Vec<Value> {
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
                    "context": { "diagnostics": [], "only": only },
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

    #[test]
    fn toggles_inferred_and_explicit_throws() {
        let inferred = "struct Failed {}
function fail() -> Int {
    throw(Failed())
}";
        let actions = actions_at(inferred, inferred.find("fail").unwrap(), &["refactor"]);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["title"], "Add throws Failed");
        assert_eq!(actions[0]["kind"], "refactor");
        let edit = &actions[0]["edit"]["changes"]["file:///constant_name.nv"][0];
        assert_eq!(edit["newText"], " throws Failed ");

        let explicit = include_str!("../../../../examples/syntax/valid/function_throws.nv");
        // Neovim's default `gra` sends no `only` filter.
        let actions = actions_at(explicit, explicit.find("fail").unwrap(), &[]);
        assert!(
            actions
                .iter()
                .any(|action| action["title"] == "Omit throws Failed"),
            "{actions:?}"
        );
        let omit = actions
            .iter()
            .find(|action| action["title"] == "Omit throws Failed")
            .unwrap();
        assert_eq!(omit["kind"], "refactor");
        assert_eq!(
            omit["edit"]["changes"]["file:///constant_name.nv"][0]["newText"],
            ""
        );
    }

    #[test]
    fn toggles_inferred_and_explicit_let_types() {
        let source = include_str!("../../../../examples/syntax/valid/lambda_implicit.nv");
        let actions = actions_at(source, source.find("double").unwrap(), &[]);
        assert!(
            actions
                .iter()
                .any(|action| action["title"] == "Omit type function(_ x: Int) -> Int"),
            "{actions:?}"
        );

        let inferred = "function sample() -> Int {
    let count = 1;
    count
}";
        let actions = actions_at(inferred, inferred.find("count").unwrap(), &["refactor"]);
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["title"], "Add type Int");
        assert_eq!(
            actions[0]["edit"]["changes"]["file:///constant_name.nv"][0]["newText"],
            ": Int"
        );
    }

    #[test]
    fn replaces_a_redundant_interpolation_with_its_value() {
        let source = "function f(_ name: String) -> String {\n    \"\\(name)\"\n}\n";
        let offset = source.find("name)").unwrap();
        let fixes = fixes_at(source, offset);
        let fix = fixes
            .iter()
            .find(|fix| fix["diagnostics"][0]["code"] == "nv::semantic::redundant_interpolation")
            .unwrap_or_else(|| panic!("{fixes:?}"));
        assert_eq!(fix["title"], "Use the value itself");
        let edits = fix["edit"]["changes"]["file:///constant_name.nv"]
            .as_array()
            .unwrap();
        assert_eq!(edits.len(), 2);
        assert!(edits.iter().all(|edit| edit["newText"] == ""));
    }

    #[test]
    fn wraps_a_value_that_cannot_be_interpolated_in_debug() {
        let source = "struct Point { x: Int }\n\nfunction f(_ point: Point) -> String {\n    \"at \\(point)\"\n}\n";
        let offset = source.find("point)").unwrap();
        let fixes = fixes_at(source, offset);
        let fix = fixes
            .iter()
            .find(|fix| fix["diagnostics"][0]["code"] == "nv::semantic::not_interpolatable")
            .unwrap_or_else(|| panic!("{fixes:?}"));
        assert_eq!(fix["title"], "Use `debug(...)`");
        let edits = fix["edit"]["changes"]["file:///constant_name.nv"]
            .as_array()
            .unwrap();
        let texts: Vec<_> = edits.iter().map(|edit| edit["newText"].clone()).collect();
        assert_eq!(texts, vec!["debug(", ")"]);
    }
}
