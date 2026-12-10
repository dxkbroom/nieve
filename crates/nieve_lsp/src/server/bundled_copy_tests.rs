//! Language server behavior on on-disk copies of the bundled `nv` package: the checkout that
//! built the binary and the cache copy that definitions open.

use std::{
    fs,
    path::{Path, PathBuf},
};

use indoc::indoc;
use lsp_server::{Notification, Request};
use nieve_analysis::bundled_package;
use serde_json::{Value, json};
use url::Url;

use super::{documents::Documents, respond};

const ANNOTATION: &str = "nv::semantic::annotation";

fn checkout() -> PathBuf {
    let bundle = bundled_package();
    let source = &bundle.sources[0];
    let depth = Path::new(source.relative_path).components().count();
    source
        .development_path
        .ancestors()
        .nth(depth)
        .unwrap()
        .to_owned()
}

fn uri(path: &Path) -> String {
    Url::from_file_path(path).unwrap().to_string()
}

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nieve-lsp-copy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

fn write_bundle(root: &Path) {
    let bundle = bundled_package();
    let files = std::iter::once(("package.nv", bundle.manifest)).chain(
        bundle
            .sources
            .iter()
            .map(|source| (source.relative_path, source.text)),
    );
    for (relative, text) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

struct Editor {
    documents: Documents,
    next_id: i32,
}

impl Editor {
    fn new() -> Self {
        Self {
            documents: Documents::default(),
            next_id: 0,
        }
    }

    /// Open the file at `path` with its text on disk and return the diagnostics published.
    fn open(&mut self, path: &Path) -> (String, Vec<Value>) {
        let text = fs::read_to_string(path).unwrap();
        let diagnostics = self.open_text(path, &text);
        (text, diagnostics)
    }

    fn open_text(&mut self, path: &Path, text: &str) -> Vec<Value> {
        let uri = uri(path);
        let notifications = self
            .documents
            .update(Notification::new(
                "textDocument/didOpen".into(),
                json!({
                    "textDocument": { "uri": uri, "languageId": "nieve", "version": 1, "text": text }
                }),
            ))
            .unwrap();
        diagnostics_of(&notifications, &uri)
    }

    fn append(&mut self, path: &Path, text: &str, addition: &str) -> Vec<Value> {
        let uri = uri(path);
        let end = position(text, text.len());
        let notifications = self
            .documents
            .update(Notification::new(
                "textDocument/didChange".into(),
                json!({
                    "textDocument": { "uri": uri, "version": 2 },
                    "contentChanges": [{
                        "range": { "start": end, "end": end },
                        "text": addition,
                    }],
                }),
            ))
            .unwrap();
        diagnostics_of(&notifications, &uri)
    }

    fn close(&mut self, path: &Path) {
        self.documents
            .update(Notification::new(
                "textDocument/didClose".into(),
                json!({ "textDocument": { "uri": uri(path) } }),
            ))
            .unwrap();
    }

    fn request(&mut self, method: &str, path: &Path, at: Value, extra: Value) -> Value {
        self.next_id += 1;
        let mut params = json!({ "textDocument": { "uri": uri(path) }, "position": at });
        if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
            params.extend(extra.clone());
        }
        let response = respond(
            Request::new(self.next_id.into(), method.to_owned(), params),
            &self.documents,
            false,
        );
        response
            .response_result
            .unwrap_or_else(|error| json!({ "error": error.message }))
    }
}

fn diagnostics_of(notifications: &[Notification], uri: &str) -> Vec<Value> {
    notifications
        .iter()
        .find(|notification| notification.params["uri"] == uri)
        .map(|notification| {
            notification.params["diagnostics"]
                .as_array()
                .unwrap()
                .clone()
        })
        .unwrap_or_default()
}

fn codes(diagnostics: &[Value]) -> Vec<&str> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap())
        .collect()
}

/// The LSP position of byte `offset` in `text`, which these sources keep to ASCII.
fn position(text: &str, offset: usize) -> Value {
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let character = before.len() - before.rfind('\n').map_or(0, |newline| newline + 1);
    json!({ "line": line, "character": character })
}

/// The position of the `nth` occurrence of `needle`, `inside` characters into it.
fn find(text: &str, needle: &str, nth: usize, inside: usize) -> Value {
    let offset = text.match_indices(needle).nth(nth).unwrap().0 + inside;
    position(text, offset)
}

fn text_at(text: &str, range: &Value) -> String {
    let line_start =
        |line: usize| -> usize { text.split_inclusive('\n').take(line).map(str::len).sum() };
    let at = |position: &Value| {
        line_start(position["line"].as_u64().unwrap() as usize)
            + position["character"].as_u64().unwrap() as usize
    };
    text[at(&range["start"])..at(&range["end"])].to_owned()
}

#[test]
fn the_checkout_copy_opens_without_permission_or_name_errors() {
    let mut editor = Editor::new();
    let scope = checkout().join("src/lang/scope.nv");
    let (text, diagnostics) = editor.open(&scope);
    assert!(text.contains("#[compiler::lang("));
    assert_eq!(codes(&diagnostics), Vec::<&str>::new());
    for other in ["src/lang/compiler.nv", "src/prelude.nv", "src/lang/refs.nv"] {
        let (_, diagnostics) = editor.open(&checkout().join(other));
        assert_eq!(codes(&diagnostics), Vec::<&str>::new(), "{other}");
    }
}

#[test]
fn navigation_in_the_checkout_copy_stays_in_the_checkout() {
    let mut editor = Editor::new();
    let scope = checkout().join("src/lang/scope.nv");
    let refs = checkout().join("src/lang/refs.nv");
    let (text, _) = editor.open(&scope);
    let refs_text = fs::read_to_string(&refs).unwrap();
    let at = find(&text, ": ModuleRef", 0, 5);

    let definition = editor.request("textDocument/definition", &scope, at.clone(), json!({}));
    let target = definition
        .as_array()
        .map(|all| all[0].clone())
        .unwrap_or(definition);
    assert_eq!(target["uri"], uri(&refs), "{target}");
    assert_eq!(text_at(&refs_text, &target["range"]), "ModuleRef");

    let hover = editor.request("textDocument/hover", &scope, at.clone(), json!({}));
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("ModuleRef"),
        "{hover}"
    );

    let references = editor.request(
        "textDocument/references",
        &scope,
        at,
        json!({ "context": { "includeDeclaration": true } }),
    );
    let uris: Vec<_> = references
        .as_array()
        .unwrap()
        .iter()
        .map(|location| location["uri"].as_str().unwrap().to_owned())
        .collect();
    assert!(uris.contains(&uri(&scope)), "{uris:?}");
    assert!(uris.contains(&uri(&refs)), "{uris:?}");

    let completion = editor.request(
        "textDocument/completion",
        &scope,
        find(&text, ": ModuleRef", 0, ": ModuleRef".len()),
        json!({}),
    );
    let items = completion
        .as_array()
        .cloned()
        .or_else(|| completion["items"].as_array().cloned())
        .unwrap();
    assert!(
        items.iter().any(|item| item["label"] == "ModuleRef"),
        "{} items",
        items.len()
    );
}

#[test]
fn edits_in_a_checkout_copy_are_analyzed_as_the_bundled_module() {
    let mut editor = Editor::new();
    let scope = checkout().join("src/lang/scope.nv");
    let refs = checkout().join("src/lang/refs.nv");
    let (text, _) = editor.open(&scope);
    let addition = indoc! {r#"

        #[compiler::lang("scope_import")]
        #[meta::targets([.Module])]
        pub attribute probe(_ module: ModuleRef);

        function added() -> Int { 1 }

        function user() -> Int { added() }

        function broken() -> Int { missing_name }
    "#};
    let diagnostics = editor.append(&scope, &text, addition);
    assert_eq!(
        codes(&diagnostics),
        ["nv::semantic::unknown_name"],
        "{diagnostics:?}"
    );

    let edited = format!("{text}{addition}");
    // A definition made in the edited buffer points into the edited buffer...
    let local = editor.request(
        "textDocument/definition",
        &scope,
        find(&edited, "added()", 1, 1),
        json!({}),
    );
    let local = local.as_array().map(|all| all[0].clone()).unwrap_or(local);
    assert_eq!(local["uri"], uri(&scope), "{local}");
    assert_eq!(text_at(&edited, &local["range"]), "added");
    // ...and one made from the edited buffer into another module still lands in the checkout.
    let remote = editor.request(
        "textDocument/definition",
        &scope,
        find(&edited, ": ModuleRef", 0, 5),
        json!({}),
    );
    let remote = remote
        .as_array()
        .map(|all| all[0].clone())
        .unwrap_or(remote);
    assert_eq!(remote["uri"], uri(&refs), "{remote}");

    // Closing drops the edit: the file is analyzed from disk again.
    editor.close(&scope);
    let (_, diagnostics) = editor.open(&scope);
    assert_eq!(codes(&diagnostics), Vec::<&str>::new());
}

#[test]
fn renaming_bundled_declarations_through_a_copy_is_refused() {
    let mut editor = Editor::new();
    let scope = checkout().join("src/lang/scope.nv");
    let (text, _) = editor.open(&scope);
    let rename = editor.request(
        "textDocument/rename",
        &scope,
        find(&text, ": ModuleRef", 0, 5),
        json!({ "newName": "ModuleHandle" }),
    );
    assert!(
        rename.is_null() || rename.get("error").is_some(),
        "{rename}"
    );
}

#[test]
fn a_cache_layout_copy_opens_clean_and_navigates_within_itself() {
    let base = scratch("cache");
    let root = base.join("nieve/core/0.0.0-0123456789abcdef");
    write_bundle(&root);
    let mut editor = Editor::new();
    let scope = root.join("src/lang/scope.nv");
    let refs = root.join("src/lang/refs.nv");
    let (text, diagnostics) = editor.open(&scope);
    assert_eq!(codes(&diagnostics), Vec::<&str>::new());
    let definition = editor.request(
        "textDocument/definition",
        &scope,
        find(&text, ": ModuleRef", 0, 5),
        json!({}),
    );
    let target = definition
        .as_array()
        .map(|all| all[0].clone())
        .unwrap_or(definition);
    assert_eq!(target["uri"], uri(&refs), "{target}");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_user_package_called_nv_still_lacks_the_trusted_permissions() {
    let base = scratch("user");
    let root = base.join("nv");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("package.nv"),
        "#![project::package(nv, permissions: [.LangItems, .Intrinsics])]\n",
    )
    .unwrap();
    let source = root.join("src/main.nv");
    let text = indoc! {r#"
        #[compiler::lang("scope_import")]
        #[meta::targets([.Module])]
        pub attribute import(_ module: ModuleRef);
    "#};
    fs::write(&source, text).unwrap();
    let mut editor = Editor::new();
    let diagnostics = editor.open_text(&source, text);
    assert!(codes(&diagnostics).contains(&ANNOTATION), "{diagnostics:?}");
    fs::remove_dir_all(base).unwrap();
}
