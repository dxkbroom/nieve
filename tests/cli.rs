use indoc::indoc;

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

fn nieve(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nieve"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("run nieve")
}

fn example_nv_files(dir: &str) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {dir}: {error}"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "nv"))
        .collect();
    files.sort();
    files
}

fn assert_valid_examples(dir: &str) {
    for path in example_nv_files(dir) {
        let file = path.to_str().unwrap();
        let clean = nieve(&["check", file, "--format", "json"]);
        assert!(clean.status.success(), "{file}: {clean:?}");
        assert_eq!(clean.stdout, b"[]\n", "{file}");
    }
}

fn assert_invalid_examples(dir: &str, prefix: &str) {
    for path in example_nv_files(dir) {
        let file = path.to_str().unwrap();
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let expected = format!("{prefix}{stem}");
        let output = nieve(&["check", file, "--format", "json"]);
        assert!(
            output.status.success() || output.status.code() == Some(1),
            "{file}: {output:?}"
        );
        let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| {
                panic!(
                    "{file}: invalid json {}",
                    String::from_utf8_lossy(&output.stdout)
                )
            });
        assert!(
            !diagnostics.is_empty(),
            "{file}: expected diagnostics for {expected}"
        );
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["code"] == expected),
            "{file}: expected {expected} in {diagnostics:?}"
        );
        let only_warnings = diagnostics
            .iter()
            .all(|diagnostic| diagnostic["severity"] == "warning");
        if only_warnings {
            assert!(output.status.success(), "{file}: {output:?}");
        } else {
            assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
        }
    }
}

#[test]
fn tree_and_ast_show_source_structure() {
    let file = "examples/syntax/valid/function_syntax.nv";
    let tree = nieve(&["tree", file]);
    assert!(tree.status.success(), "{tree:?}");
    let tree = String::from_utf8_lossy(&tree.stdout);
    assert!(
        tree.contains("    name: identifier \"identity\" [1:4"),
        "{tree}"
    );
    assert!(
        tree.contains("external_label: identifier \"value\""),
        "{tree}"
    );

    let sexp = nieve(&["tree", file, "--sexp"]);
    assert!(sexp.status.success(), "{sexp:?}");
    assert_eq!(String::from_utf8_lossy(&sexp.stdout).lines().count(), 1);

    let ast = nieve(&["ast", file]);
    assert!(ast.status.success(), "{ast:?}");
    let ast = String::from_utf8_lossy(&ast.stdout);
    assert!(ast.contains("Parameter label=value binding=input"), "{ast}");
    assert!(ast.contains("Parameter label=input binding=input"), "{ast}");
    assert!(ast.contains("Parameter label=_ binding=fallback"), "{ast}");
    assert!(
        ast.contains("Call identity") && ast.contains("Integer 42"),
        "{ast}"
    );

    let recovered = nieve(&["tree", "examples/syntax/invalid/missing_token.nv"]);
    assert!(recovered.status.success(), "{recovered:?}");
    assert!(String::from_utf8_lossy(&recovered.stdout).contains("MISSING"));
}

#[test]
fn syntax_examples_report_errors_and_keep_the_parse_tree() {
    assert_valid_examples("examples/syntax/valid");
    assert_invalid_examples("examples/syntax/invalid", "nv::syntax::");

    let missing_token = "examples/syntax/invalid/missing_token.nv";
    let output = nieve(&["check", missing_token, "--format", "json"]);
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let syntax: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic["code"]
                .as_str()
                .unwrap()
                .starts_with("nv::syntax::")
        })
        .collect();
    assert_eq!(syntax.len(), 1, "{missing_token}");
    assert_eq!(syntax[0]["code"], "nv::syntax::missing_token");
    assert_eq!(syntax[0]["message"], "expected `)`");
    let semantic: Vec<_> = diagnostics
        .iter()
        .filter(|diagnostic| !syntax.contains(diagnostic))
        .map(|diagnostic| diagnostic["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        semantic,
        ["nv::semantic::unknown_function"],
        "{missing_token}"
    );

    let tree = nieve(&["tree", missing_token]);
    assert!(tree.status.success(), "{tree:?}");
    let text = String::from_utf8_lossy(&tree.stdout);
    assert!(text.contains("call_expression"), "{text}");
    assert!(text.contains("MISSING"), "{text}");
}

#[test]
fn collection_key_constraints_apply_to_types_and_literals() {
    let file = "examples/semantics/invalid/trait_bound.nv";
    let output = nieve(&["check", file, "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let source = fs::read_to_string(file).unwrap();
    let bounds: Vec<_> = diagnostics
        .iter()
        .filter_map(|diagnostic| {
            if diagnostic["code"] != "nv::semantic::trait_bound" {
                return None;
            }
            let start = diagnostic["span"]["start"].as_u64().unwrap() as usize;
            let end = diagnostic["span"]["end"].as_u64().unwrap() as usize;
            Some((&source[start..end], diagnostic["message"].as_str().unwrap()))
        })
        .collect();
    assert_eq!(
        bounds,
        [
            ("read(Empty())", "`Empty` does not satisfy `Source`"),
            (
                "HashMap<Unkeyed, Int>",
                "`Unkeyed` does not satisfy `Hashable`"
            ),
            (
                "TreeSet [Unkeyed()]",
                "`Unkeyed` does not satisfy `Ordered`"
            ),
            (
                "HashSet [Unkeyed()]",
                "`Unkeyed` does not satisfy `Hashable`"
            ),
            (
                "TreeMap [Unkeyed(): 1]",
                "`Unkeyed` does not satisfy `Ordered`"
            ),
        ],
    );
}

#[test]
fn derived_field_errors_point_at_the_field_and_the_impl() {
    let file = "examples/semantics/invalid/derive_field.nv";
    let output = nieve(&["check", file, "--format", "json"]);
    assert_eq!(output.status.code(), Some(1));
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let source = fs::read_to_string(file).unwrap();
    let mut anchors: Vec<_> = diagnostics
        .iter()
        .filter_map(|diagnostic| {
            let message = diagnostic["message"].as_str()?;
            if diagnostic["code"] != "nv::semantic::derive_field"
                || !message.starts_with("cannot derive for field `payload`")
            {
                return None;
            }
            let start = diagnostic["span"]["start"].as_u64()? as usize;
            let end = diagnostic["span"]["end"].as_u64()? as usize;
            Some(&source[start..end])
        })
        .collect();
    anchors.sort_unstable();
    assert_eq!(anchors, ["RejectedKey", "payload"]);
}

#[test]
fn lsp_probes_query_a_stdio_server() {
    let file = "examples/syntax/valid/function_syntax.nv";
    let hover = nieve(&["lsp", "hover", file, "6:5"]);
    assert!(hover.status.success(), "{hover:?}");
    let hover: serde_json::Value = serde_json::from_slice(&hover.stdout).unwrap();
    assert_eq!(
        hover["contents"]["value"],
        "fn identity(value input: Int) -> Int"
    );
    assert_eq!(hover["contents"]["kind"], "plaintext");

    let keyword = nieve(&["lsp", "hover", file, "1:1"]);
    assert!(keyword.status.success(), "{keyword:?}");
    let keyword: serde_json::Value = serde_json::from_slice(&keyword.stdout).unwrap();
    assert_eq!(keyword["contents"]["kind"], "markdown");
    assert!(
        keyword["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("Declare a function")
    );
    assert_eq!(
        keyword["range"]["end"],
        serde_json::json!({ "line": 0, "character": 2 })
    );

    let definition = nieve(&["lsp", "definition", file, "6:5"]);
    assert!(definition.status.success(), "{definition:?}");
    let definition: serde_json::Value = serde_json::from_slice(&definition.stdout).unwrap();
    assert_eq!(
        definition["range"]["start"],
        serde_json::json!({ "line": 0, "character": 3 })
    );
    let alias = nieve(&["lsp", "goto-definition", file, "6:5"]);
    assert!(alias.status.success(), "{alias:?}");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&alias.stdout).unwrap(),
        definition
    );

    let label_definition = nieve(&["lsp", "definition", file, "6:14"]);
    assert!(label_definition.status.success(), "{label_definition:?}");
    let label_definition: serde_json::Value =
        serde_json::from_slice(&label_definition.stdout).unwrap();
    assert_eq!(label_definition["uri"], definition["uri"]);
    assert_eq!(
        label_definition["range"],
        serde_json::json!({
            "start": { "line": 0, "character": 12 },
            "end": { "line": 0, "character": 17 }
        })
    );

    let completion = nieve(&["lsp", "completion", file, "2:7"]);
    assert!(completion.status.success(), "{completion:?}");
    let candidates: Vec<serde_json::Value> = serde_json::from_slice(&completion.stdout).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["label"], "input");

    let label = nieve(&["lsp", "completion", file, "6:16"]);
    assert!(label.status.success(), "{label:?}");
    let candidates: Vec<serde_json::Value> = serde_json::from_slice(&label.stdout).unwrap();
    assert_eq!(candidates[0]["label"], "value:");
    assert_eq!(candidates[0]["textEdit"]["newText"], "value");

    let references = nieve(&["lsp", "references", file, "6:5"]);
    assert!(references.status.success(), "{references:?}");
    let references: Vec<serde_json::Value> = serde_json::from_slice(&references.stdout).unwrap();
    assert_eq!(references.len(), 3);
    assert_eq!(
        references[0]["range"]["start"],
        serde_json::json!({ "line": 0, "character": 3 })
    );
    assert_eq!(
        references[1]["range"]["start"],
        serde_json::json!({ "line": 5, "character": 4 })
    );

    let symbols = nieve(&["lsp", "symbols", file]);
    assert!(symbols.status.success(), "{symbols:?}");
    let symbols: Vec<serde_json::Value> = serde_json::from_slice(&symbols.stdout).unwrap();
    assert_eq!(symbols[0]["name"], "identity");
    assert_eq!(symbols[0]["children"][0]["name"], "input");

    let flat = nieve(&["lsp", "symbols", file, "--flat"]);
    assert!(flat.status.success(), "{flat:?}");
    let flat: Vec<serde_json::Value> = serde_json::from_slice(&flat.stdout).unwrap();
    assert_eq!(flat[0]["name"], "identity");
    assert_eq!(flat[1]["containerName"], "identity");

    let rename = nieve(&["lsp", "rename", file, "6:5", "identity2"]);
    assert!(rename.status.success(), "{rename:?}");
    let rename: serde_json::Value = serde_json::from_slice(&rename.stdout).unwrap();
    let edits = rename["changes"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(edits.as_array().unwrap().len(), 3);
    assert_eq!(edits[0]["newText"], "identity2");

    let hints = nieve(&["lsp", "inlay-hints", file]);
    assert!(hints.status.success(), "{hints:?}");
    let hints: Vec<serde_json::Value> = serde_json::from_slice(&hints.stdout).unwrap();
    assert!(!hints.is_empty());
    assert_eq!(hints[0]["label"], "Int");

    let signature = nieve(&["lsp", "signature-help", file, "6:16"]);
    assert!(signature.status.success(), "{signature:?}");
    let signature: serde_json::Value = serde_json::from_slice(&signature.stdout).unwrap();
    assert_eq!(
        signature["signatures"][0]["label"],
        "fn identity(value input: Int) -> Int"
    );
    assert_eq!(signature["activeParameter"], 0);

    let outside = nieve(&["lsp", "hover", file, "999:1"]);
    assert_eq!(outside.status.code(), Some(2), "{outside:?}");
    assert!(String::from_utf8_lossy(&outside.stderr).contains("LINE:COLUMN"));
}

#[test]
fn check_reports_semantic_diagnostics() {
    assert_valid_examples("examples/semantics/valid");
    assert_invalid_examples("examples/semantics/invalid", "nv::semantic::");
    assert_invalid_examples("examples/semantics/contracts/invalid", "nv::contract::");
    assert_invalid_examples("examples/semantics/annotations/invalid", "nv::annotation::");
    assert_invalid_examples("examples/semantics/eval/invalid", "nv::eval::");

    let cases = [
        (
            "unknown_function.nv",
            "nv::semantic::unknown_function",
            "unknown function `missing`",
            1,
        ),
        (
            "unknown_name.nv",
            "nv::semantic::unknown_name",
            "unknown name `missing`",
            1,
        ),
        (
            "unknown_type.nv",
            "nv::semantic::unknown_type",
            "unknown type `Missing`",
            1,
        ),
        (
            "duplicate_declaration.nv",
            "nv::semantic::duplicate_declaration",
            "function `duplicate` has the same call signature as a previous declaration",
            1,
        ),
        (
            "argument_count.nv",
            "nv::semantic::argument_count",
            "expected 1 argument, found 0",
            1,
        ),
        (
            "argument_label.nv",
            "nv::semantic::argument_label",
            "expected label `value` for argument 1, found `other`",
            1,
        ),
        (
            "no_match.nv",
            "nv::semantic::no_match",
            "no overload of `take` matches this call",
            1,
        ),
        (
            "ambiguous_call.nv",
            "nv::semantic::ambiguous_call",
            "call to `take` is ambiguous between 2 overloads",
            2,
        ),
    ];
    for (name, code, message, count) in cases {
        let file = format!("examples/semantics/invalid/{name}");
        let output = nieve(&["check", &file]);
        assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
        assert!(output.stderr.is_empty(), "{file}: {output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains(code), "{text}");
        assert!(text.contains(message), "{text}");
        assert!(text.contains(&file), "{text}");

        let output = nieve(&["check", &file, "--format", "json"]);
        assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
        let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(diagnostics.len(), count, "{file}: {diagnostics:?}");
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["code"] == code && diagnostic["message"] == message),
            "{file}: {diagnostics:?}"
        );
    }
}

#[test]
fn package_checks_follow_source_roots_and_nested_boundaries() {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct PackageFixture(PathBuf);
    impl Drop for PackageFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("nieve-package-{}-{unique}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let fixture = PackageFixture(root);
    let write = |relative: &str, text| {
        let file = fixture.0.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let check = |relative: &str| {
        let path = fixture.0.join(relative);
        nieve(&["check", path.to_str().unwrap(), "--format", "json"])
    };

    write("copo.nv", "// Package marker.");
    let missing_root = check("");
    assert_eq!(missing_root.status.code(), Some(2), "{missing_root:?}");
    assert!(String::from_utf8_lossy(&missing_root.stderr).contains("/src"));

    write(
        "src/main.nv",
        indoc! {r#"
            #![scope::import(helper, members: [helper])]
            fn main() -> Int { helper(value: 1) }"#},
    );
    write(
        "src/helper.nv",
        "pub fn helper(value: Int) -> Int { value }",
    );
    write("src/child/main.nv", "fn main() -> Int { 2 }");
    write("test/check.nv", "fn main() -> Int { 3 }");
    write("src/nested/copo.nv", "// Separate package.");
    write("src/nested/src/main.nv", "fn main() -> Int { unknown() }");
    write("notes/bad.nv", "fn scratch() -> Int { helper() }");
    write("notes/helper.nv", "fn helper() -> Int { 4 }");

    let clean = check("");
    assert!(clean.status.success(), "{clean:?}");
    assert_eq!(clean.stdout, b"[]\n");

    let nested = check("src/nested");
    assert_eq!(nested.status.code(), Some(1), "{nested:?}");
    assert!(String::from_utf8_lossy(&nested.stdout).contains("unknown function `unknown`"));
    let outside = check("notes/bad.nv");
    assert_eq!(outside.status.code(), Some(1), "{outside:?}");

    let probe = |command, relative: &str, position| {
        let file = fixture.0.join(relative);
        let result = nieve(&["lsp", command, file.to_str().unwrap(), position]);
        assert!(result.status.success(), "{result:?}");
        serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()
    };
    assert!(
        probe("definition", "src/main.nv", "2:20")["uri"]
            .as_str()
            .unwrap()
            .ends_with("/src/helper.nv")
    );
    assert!(probe("definition", "notes/bad.nv", "1:23").is_null());

    assert_eq!(
        probe("completion", "src/main.nv", "2:28")[0]["label"],
        "value:"
    );
    assert_eq!(
        probe("signature-help", "src/main.nv", "2:33")["signatures"][0]["parameters"][0]["label"],
        "value: Int"
    );

    write("test/check.nv", "fn main() -> Int { helper() }");
    let invalid = check("");
    assert_eq!(invalid.status.code(), Some(1), "{invalid:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], "nv::semantic::unknown_function");
    assert!(
        diagnostics[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("/test/check.nv")
    );

    let broken_import = indoc! {r#"
        #![scope::import(helper, )]

        fn main() -> Int { helper() }"#};
    write("src/main.nv", broken_import);
    let broken = check("src/main.nv");
    assert_eq!(broken.status.code(), Some(1), "{broken:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&broken.stdout).unwrap();
    let insertion = broken_import.find(')').unwrap();
    // The incomplete annotation selects nothing, so the recovered call is unresolved.
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert_eq!(diagnostics[1]["code"], "nv::semantic::unknown_function");
    assert_eq!(diagnostics[0]["code"], "nv::semantic::annotation");
    assert_eq!(
        diagnostics[0]["message"],
        "expected `members: [name]` after the comma"
    );
    assert_eq!(
        diagnostics[0]["span"],
        serde_json::json!({"start": insertion, "end": insertion})
    );
}

#[test]
fn cold_chain_package_shows_inferred_and_explicit_generic_calls() {
    let check = nieve(&["check", "examples/packages/cold_chain", "--format", "json"]);
    assert!(check.status.success(), "{check:?}");
    assert_eq!(check.stdout, b"[]\n");
    for (file, needle, ty) in [
        (
            "loading/trailer.nv",
            "prefer_verified(reported: driver",
            "Int",
        ),
        (
            "loading/trailer.nv",
            "prefer_verified(reported: sensor",
            "Bool",
        ),
        ("dispatch.nv", "prefer_verified<Int>(", "Int"),
    ] {
        let file = format!("examples/packages/cold_chain/src/{file}");
        let source = std::fs::read_to_string(&file).unwrap();
        let (line, column) = source
            .lines()
            .enumerate()
            .find_map(|(line, text)| text.find(needle).map(|column| (line + 1, column + 1)))
            .unwrap();
        let probe = |command, position: String| {
            let output = nieve(&["lsp", command, &file, &position]);
            assert!(output.status.success(), "{output:?}");
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        };
        let call = format!("{line}:{column}");
        let expected =
            format!("pub fn prefer_verified(reported _reported: {ty}, verified: {ty}) -> {ty}");
        assert_eq!(probe("hover", call.clone())["contents"]["value"], expected);
        assert!(
            probe("definition", call)["uri"]
                .as_str()
                .unwrap()
                .ends_with("/src/records/review.nv")
        );
        let opening = needle.find('(').unwrap();
        let signature = probe("signature-help", format!("{line}:{}", column + opening + 1));
        assert_eq!(signature["signatures"][0]["label"], expected);
    }
}

#[test]
fn lsp_completes_only_field_labels_in_self_construction() {
    let file = "examples/packages/upload_client/src/transport/chunk.nv";
    let source = std::fs::read_to_string(file).unwrap();
    let (line, column) = source
        .lines()
        .enumerate()
        .find_map(|(line, text)| {
            text.find("Self { ")
                .map(|start| (line + 1, start + "Self { ".len() + 1))
        })
        .unwrap();
    let position = format!("{line}:{column}");
    let completion = nieve(&["lsp", "completion", file, &position]);
    assert!(completion.status.success(), "{completion:?}");
    let items: Vec<serde_json::Value> = serde_json::from_slice(&completion.stdout).unwrap();
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[0]["label"], "offset:");
    assert_eq!(items[0]["textEdit"]["newText"], "offset");
    assert_eq!(items[1]["label"], "attempts_made:");
    assert_eq!(items[1]["textEdit"]["newText"], "attempts_made");
}

#[test]
fn upload_package_supports_initializers_fields_and_omitted_defaults_in_lsp() {
    let package = "examples/packages/upload_client";
    let file = "examples/packages/upload_client/src/resume.nv";
    let check = nieve(&["check", package, "--format", "json"]);
    assert!(check.status.success(), "{check:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&check.stdout).unwrap();
    assert!(diagnostics.iter().all(|item| {
        item["severity"] == "warning" && item["code"] == "nv::semantic::unreachable_code"
    }));

    let source = std::fs::read_to_string(file).unwrap();
    let probe = |command, needle: &str, advance| {
        let (line, column) = source
            .lines()
            .enumerate()
            .find_map(|(line, text)| text.find(needle).map(|column| (line + 1, column + 1)))
            .unwrap();
        let position = format!("{line}:{}", column + advance);
        let response = nieve(&["lsp", command, file, &position]);
        assert!(response.status.success(), "{response:?}");
        serde_json::from_slice::<serde_json::Value>(&response.stdout).unwrap()
    };

    let field = "    policy.delay_ms";
    let field_start = field.find('.').unwrap() + 1;
    assert_eq!(
        probe("hover", field, field_start)["contents"]["value"],
        "var delay_ms: Int"
    );
    assert!(
        probe("definition", field, field_start)["uri"]
            .as_str()
            .unwrap()
            .ends_with("/src/retry/policy.nv")
    );
    let fields = probe("completion", field, field_start);
    for field in ["delay_ms", "max_attempts"] {
        assert!(
            fields
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["label"] == field)
        );
    }

    let call = "request_policy(deadline_ms, max_attempts: 5)";
    let label_start = call.find("max_attempts").unwrap();
    let labels = probe("completion", call, label_start + 1);
    assert!(
        labels
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["label"] == "max_attempts:")
    );
    let signature = probe("signature-help", call, call.find('5').unwrap());
    assert_eq!(signature["activeParameter"], 2);
    assert_eq!(
        signature["signatures"][0]["parameters"][1]["label"],
        "delay_ms: Int = divide(deadline_ms, 10)"
    );

    let constructor = "UploadChunk(start:";
    assert_eq!(
        probe("hover", constructor, 0)["contents"]["value"],
        "UploadChunk(start: Int, end_exclusive: Int) throws InvalidRange"
    );
    assert!(
        probe("definition", constructor, 0)["uri"]
            .as_str()
            .unwrap()
            .ends_with("/src/transport/chunk.nv")
    );
    assert_eq!(
        probe("hover", "-> RetryPolicy", 3)["contents"]["value"],
        indoc! {r#"
            pub struct RetryPolicy {
                pub let max_attempts: Int = 3,
                pub var delay_ms: Int = STANDARD_RETRY_DELAY_MS,
            }"#}
    );
    let hover = probe("hover", "add(policy.delay_ms", 0);
    let hover = hover["contents"]["value"].as_str().unwrap();
    assert!(
        hover.contains("nv::op::add") && hover.contains("fn add(_ self: Int, _ rhs: Int) -> Int")
    );
    let hover = probe("hover", "fn resumed_chunk", "fn ".len());
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .ends_with("throws InvalidRange")
    );

    let response = nieve(&["lsp", "inlay-hints", file]);
    assert!(response.status.success(), "{response:?}");
    let hints: Vec<serde_json::Value> = serde_json::from_slice(&response.stdout).unwrap();
    let (line, header) = source
        .lines()
        .enumerate()
        .find(|(_, line)| line.starts_with("fn resumed_chunk"))
        .unwrap();
    assert!(
        hints.iter().any(|hint| {
            hint["label"] == "throws InvalidRange"
                && hint["position"]["line"] == line
                && hint["position"]["character"] == header.find('{').unwrap()
        }),
        "{hints:?}"
    );
}

#[test]
fn imported_functions_work_in_checks_and_lsp() {
    let package = "examples/packages/basic";
    let file = "examples/packages/basic/src/main.nv";
    let helper = "/src/network/ports.nv";
    for path in [package, file] {
        let check = nieve(&["check", path, "--format", "json"]);
        assert!(check.status.success(), "{check:?}");
        assert_eq!(check.stdout, b"[]\n");
    }
    let query = |command, path, at| {
        let output = nieve(&["lsp", command, path, at]);
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    for (path, at) in [(file, "4:5"), (file, "1:44")] {
        let target = query("definition", path, at);
        assert!(
            target["uri"].as_str().unwrap().ends_with(helper),
            "{target}"
        );
    }
    let hover = query("hover", file, "4:5");
    assert_eq!(hover["contents"]["value"], "pub fn https_port() -> Int");
    for (position, label, replacement) in [
        ("1:4", "scope::import", "scope::import"),
        ("1:28", "ports", "ports"),
        ("1:35", "members:", "members"),
        ("1:47", "https_port", "https_port"),
    ] {
        let items = query("completion", file, position);
        let item = items
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["label"] == label)
            .unwrap_or_else(|| panic!("{position}: {items}"));
        assert_eq!(item["textEdit"]["newText"], replacement);
        if label == "https_port" {
            assert_eq!(item["kind"], 18, "an import member is a reference");
        }
    }
    let completions = query("completion", file, "4:5");
    let labels: Vec<_> = completions
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"https_port") && !labels.contains(&"http_port"));
    let call = completions
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["label"] == "https_port")
        .unwrap();
    assert_eq!(call["kind"], 3, "a function in an expression is callable");
    assert_eq!(
        query("signature-help", file, "4:16")["signatures"][0]["label"],
        "pub fn https_port() -> Int"
    );
    let references = query("references", file, "4:5");
    assert_eq!(references.as_array().unwrap().len(), 3);
    assert!(references.as_array().unwrap().iter().any(|location| {
        location["uri"].as_str().unwrap().ends_with("/src/main.nv")
            && location["range"]["start"]["line"] == 0
    }));

    let rename = nieve(&["lsp", "rename", file, "4:5", "pick"]);
    assert!(rename.status.success(), "{rename:?}");
    let rename: serde_json::Value = serde_json::from_slice(&rename.stdout).unwrap();
    assert_eq!(rename["changes"].as_object().unwrap().len(), 2);
}

#[test]
fn source_files_in_the_same_directory_have_independent_modules() {
    let directory = "examples/modules/basic";
    let file = "examples/modules/basic/https.nv";
    for path in [directory, file] {
        let check = nieve(&["check", path, "--format", "json"]);
        assert!(check.status.success(), "{check:?}");
        assert_eq!(check.stdout, b"[]\n");
    }

    let references = nieve(&["lsp", "references", file, "1:10"]);
    assert!(references.status.success(), "{references:?}");
    let references: Vec<serde_json::Value> = serde_json::from_slice(&references.stdout).unwrap();
    assert_eq!(references.len(), 1);
    assert!(
        references[0]["uri"]
            .as_str()
            .unwrap()
            .ends_with("/https.nv")
    );

    let check = nieve(&["check", "examples/semantics/invalid", "--format", "json"]);
    assert_eq!(check.status.code(), Some(1), "{check:?}");
    let invalid: Vec<serde_json::Value> = serde_json::from_slice(&check.stdout).unwrap();
    for (suffix, code) in [
        ("argument_label.nv", "nv::semantic::argument_label"),
        ("unknown_name.nv", "nv::semantic::unknown_name"),
    ] {
        assert!(
            invalid.iter().any(
                |diagnostic| diagnostic["file"].as_str().unwrap().ends_with(suffix)
                    && diagnostic["code"] == code
            ),
            "{invalid:?}"
        );
    }
}

#[test]
fn local_bindings_are_visible_to_cli_and_editor_tools() {
    let file = "examples/semantics/valid/local_bindings.nv";
    let ast = nieve(&["ast", file]);
    assert!(ast.status.success(), "{ast:?}");
    let ast = String::from_utf8_lossy(&ast.stdout);
    assert!(
        ast.contains("Let selected") && ast.contains("Let input"),
        "{ast}"
    );

    let probe = |command, position| {
        let output = nieve(&["lsp", command, file, position]);
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    assert_eq!(
        probe("hover", "7:5")["contents"]["value"],
        "let selected: Int"
    );
    assert_eq!(probe("definition", "5:9")["range"]["start"]["line"], 3);
    assert_eq!(probe("definition", "4:26")["range"]["start"]["line"], 1);
    let items = probe("completion", "5:11");
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["detail"], "let input: Int");
    assert_eq!(probe("completion", "5:24"), serde_json::json!([]));

    let rename = nieve(&["lsp", "rename", file, "5:9", "inner"]);
    assert!(rename.status.success(), "{rename:?}");
    let rename: serde_json::Value = serde_json::from_slice(&rename.stdout).unwrap();
    let edits = rename["changes"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(edits.as_array().unwrap().len(), 2);
    assert_eq!(edits[0]["range"]["start"]["line"], 3);
    assert_eq!(edits[1]["range"]["start"]["line"], 4);
}

#[test]
fn invalid_invocations_fail_before_dispatch() {
    let cases: &[(&[&str], &str)] = &[
        (&["tree"], "<FILE>"),
        (&["ast"], "<FILE>"),
        (&["check"], "<FILE>"),
        (&["check", "main.nv", "--format", "yaml"], "yaml"),
        (&["lsp", "main.nv"], "main.nv"),
        (&["completion", "unknown"], "unknown"),
        (&["unknown-command"], "unknown-command"),
    ];

    for (args, expected) in cases {
        let output = nieve(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }
}

#[test]
fn help_lists_the_playground_commands() {
    let output = nieve(&["--help"]);
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8_lossy(&output.stdout);
    for command in ["tree", "ast", "check", "docs", "lsp", "schema"] {
        assert!(help.contains(command), "{command} missing from {help}");
    }
}

#[test]
fn schema_config_prints_nieve_jsonc_schema() {
    let output = nieve(&["schema", "config"]);
    assert!(output.status.success(), "{output:?}");
    let schema = String::from_utf8_lossy(&output.stdout);
    assert!(schema.contains("$schema"), "{schema}");
    assert!(schema.contains("lint"), "{schema}");
    assert!(schema.contains("plugins"), "{schema}");
}

#[test]
fn docs_list_read_and_complete_embedded_topics() {
    let index = nieve(&["docs"]);
    assert!(index.status.success(), "{index:?}");
    let completion = nieve(&[
        "__complete_word__",
        "--shell",
        "zsh",
        "--line",
        "nieve docs ref nv::syntax::",
    ]);
    assert!(completion.status.success(), "{completion:?}");
    let completions = String::from_utf8(completion.stdout).unwrap();
    let listing = String::from_utf8(index.stdout).unwrap();
    for (alias, example) in [
        ("function", "fn identity(value input: Int) -> Int"),
        ("parameter", "_ fallback: Int"),
        ("call", "choose(first: 1, second: identity(value: 42), 0)"),
    ] {
        let topic = format!("nv::syntax::{alias}");
        assert!(
            listing.contains(&topic) && completions.contains(&topic),
            "{topic}"
        );
        let page = nieve(&["docs", "ref", &topic]);
        let short = nieve(&["docs", "ref", alias]);
        assert!(page.status.success() && short.status.success());
        assert_eq!(page.stdout, short.stdout);
        assert!(String::from_utf8_lossy(&page.stdout).contains(example));
    }
    assert_eq!(nieve(&["docs", "function"]).status.code(), Some(2));
    assert_eq!(nieve(&["docs", "ref", "unknown"]).status.code(), Some(2));
}

#[test]
fn mdx_reference_selects_an_audience_before_rendering_or_searching() {
    let human = nieve(&["docs", "ref", "try", "--format", "markdown"]);
    assert!(human.status.success(), "{human:?}");
    let human = String::from_utf8(human.stdout).unwrap();
    assert!(human.contains("Read a setting with a fallback"));
    assert!(!human.contains("## Error boundary"));
    let agent = nieve(&["docs", "ref", "try", "--agent", "--format", "json"]);
    assert!(agent.status.success(), "{agent:?}");
    let page: serde_json::Value = serde_json::from_slice(&agent.stdout).unwrap();
    assert_eq!(page["topic"]["id"], "nv::control::try");
    let markdown = page["markdown"].as_str().unwrap();
    assert!(markdown.contains("## Error boundary"));
    assert!(!markdown.contains("Read a setting with a fallback"));
    for view in [&human as &str, markdown] {
        assert!(view.contains("pub fn try<T, effect E>"));
        assert!(view.contains("src/main.nv"));
        assert!(view.contains("#[diagnostic::expect(nv::semantic::escaping_error)]"));
        assert!(view.contains("try.mdx:68:5 `nv::semantic::escaping_error`"));
    }
    let matches = nieve(&["docs", "search", "zero-argument", "--agent"]);
    assert!(
        String::from_utf8(matches.stdout)
            .unwrap()
            .contains("nv::control::try")
    );
}

#[test]
fn docs_render_the_shared_markdown_features_and_search_pages() {
    let expected = [
        (
            "function",
            &[
                "heading",
                "callout",
                "code_title",
                "line_number",
                "keyword",
                "link",
            ][..],
        ),
        (
            "parameter",
            &["heading", "guide", "strong", "parameter", "link"][..],
        ),
        (
            "call",
            &["heading", "code_title", "function", "number", "link"][..],
        ),
        (
            "hover",
            &["heading", "guide", "code_title", "keyword", "link"][..],
        ),
    ];
    for (topic, roles) in expected {
        let output = nieve(&["docs", "ref", topic, "--format", "json"]);
        assert!(output.status.success(), "{output:?}");
        let page: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let lines = page["lines"].as_array().unwrap();
        assert_eq!(page["kind"], "page");
        for role in roles {
            assert!(
                lines.iter().any(|line| line["spans"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|span| span["role"] == *role)),
                "{topic} missing {role}"
            );
        }
    }
    let map_page = nieve(&["docs", "ref", "map", "--format", "json"]);
    assert!(map_page.status.success(), "{map_page:?}");
    let page: serde_json::Value = serde_json::from_slice(&map_page.stdout).unwrap();
    let line = page["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["text"].as_str().unwrap().starts_with("Use [element"))
        .unwrap();
    let text = line["text"].as_str().unwrap();
    let inline: Vec<_> = line["spans"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|span| span["role"] == "inline_code")
        .map(|span| {
            let start = span["start"].as_u64().unwrap() as usize;
            let end = span["end"].as_u64().unwrap() as usize;
            &text[start..end]
        })
        .collect();
    assert_eq!(inline, ["[element, element]", "[key: value]"]);

    let output = nieve(&["docs", "ref", "function"]);
    assert!(output.status.success());
    let rendered = String::from_utf8(output.stdout).unwrap();
    assert!(rendered.contains("╭─ Note") && rendered.contains("┌ identity.nv"));
    assert!(!rendered.contains("```nieve") && !rendered.contains('\x1b'));

    let output = nieve(&["docs", "ref", "function", "--format", "markdown"]);
    assert!(output.status.success());
    let markdown = String::from_utf8(output.stdout).unwrap();
    assert!(markdown.starts_with("# Function declarations\n"));
    assert!(markdown.contains("```nieve line-numbers title=\"identity.nv\""));

    let output = nieve(&[
        "docs",
        "search",
        "positional",
        "parameters",
        "--format",
        "json",
    ]);
    assert!(output.status.success(), "{output:?}");
    let matches: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(matches["topics"][0]["id"], "nv::syntax::parameter");

    let index = nieve(&["docs", "list", "--format", "json"]);
    assert!(index.status.success());
    assert_eq!(index.stdout, nieve(&["docs", "--format", "json"]).stdout);
}

#[test]
fn lsp_declaration_groups_overloads_and_expands_inferred_throws() {
    let probe = |file, name| {
        let mut args = vec!["lsp", "declaration", file];
        args.extend(name);
        let response = nieve(&args);
        assert!(response.status.success(), "{response:?}");
        serde_json::from_slice::<serde_json::Value>(&response.stdout).unwrap()
    };
    let overloads = "examples/semantics/valid/overloads.nv";
    let response = probe(overloads, Some("choose"));
    assert_eq!(response.as_array().unwrap().len(), 1);
    assert_eq!(response[0]["name"], "choose");
    let family = response[0]["overloads"].as_array().unwrap();
    assert_eq!(family.len(), 2);
    assert_eq!(
        family[0]["declaration"],
        indoc! {r#"
            fn choose(left: Int) -> Int {
                left
            }"#}
    );
    assert_eq!(family[1]["signature"], "fn choose(right: Int) -> Int");
    assert_eq!(family[1]["location"]["range"]["start"]["line"], 4);

    let response = probe(overloads, None);
    assert_eq!(
        response
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["choose", "overload_example", "wrap"]
    );
    assert_eq!(probe(overloads, Some("missing")), serde_json::json!([]));

    let resume = "examples/packages/upload_client/src/resume.nv";
    let response = probe(resume, Some("resumed_chunk"));
    let overload = &response[0]["overloads"][0];
    assert!(
        overload["signature"]
            .as_str()
            .unwrap()
            .ends_with("-> UploadChunk throws InvalidRange")
    );
    let source = std::fs::read_to_string(resume).unwrap();
    let original = source.split_once("fn resumed_chunk").unwrap().1.trim_end();
    let expanded = format!(
        "fn resumed_chunk{}",
        original.replacen(
            "-> UploadChunk {",
            "-> UploadChunk throws InvalidRange {",
            1,
        )
    );
    assert_eq!(overload["declaration"], expanded);

    let response = probe(resume, Some("request_policy"));
    let overload = &response[0]["overloads"][0];
    assert!(
        overload["signature"]
            .as_str()
            .unwrap()
            .contains("delay_ms: Int = divide(deadline_ms, 10)")
    );
    assert!(
        overload["location"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("/src/retry/policy.nv")
    );
    assert!(
        probe(resume, None)
            .as_array()
            .unwrap()
            .iter()
            .all(|group| group["name"] != "request_policy")
    );

    let chunk = "examples/packages/upload_client/src/transport/chunk.nv";
    let initializers = probe(resume, Some("UploadChunk"));
    assert_eq!(initializers, probe(chunk, Some("UploadChunk")));
    assert_eq!(initializers[0]["name"], "UploadChunk");
    let overloads = initializers[0]["overloads"].as_array().unwrap();
    assert_eq!(overloads.len(), 2);
    assert_eq!(
        overloads[0]["signature"],
        "pub init(offset: Int, length: Int) throws InvalidRange"
    );
    assert_eq!(
        overloads[1]["signature"],
        "pub init(start: Int, end_exclusive: Int) throws InvalidRange"
    );
    assert!(
        overloads[1]["declaration"]
            .as_str()
            .unwrap()
            .contains("Self(offset: start, length: length)")
    );
    assert!(
        probe(chunk, None)
            .as_array()
            .unwrap()
            .iter()
            .any(|group| group == &initializers[0])
    );
}

#[test]
fn lsp_help_shows_working_examples() {
    let examples: &[(&[&str], &[&str])] = &[
        (
            &["lsp"],
            &[
                "nieve lsp start",
                "nieve lsp hover",
                "nieve lsp completion",
                "nieve lsp symbols",
            ],
        ),
        (&["lsp", "start"], &["nieve lsp start"]),
        (
            &["lsp", "hover"],
            &[
                "nieve lsp hover examples/syntax/valid/function_syntax.nv 6:5",
                "nieve lsp hover examples/syntax/valid/function_syntax.nv 2:5",
            ],
        ),
        (
            &["lsp", "definition"],
            &[
                "nieve lsp goto-definition examples/syntax/valid/function_syntax.nv 6:5",
                "nieve lsp definition examples/syntax/valid/function_syntax.nv 2:5",
                "nieve lsp definition examples/syntax/valid/function_syntax.nv 6:14",
            ],
        ),
        (
            &["lsp", "declaration"],
            &[
                "nieve lsp declaration examples/semantics/valid/overloads.nv choose",
                "nieve lsp declaration examples/packages/upload_client/src/resume.nv",
                "nieve lsp declaration examples/packages/upload_client/src/resume.nv UploadChunk",
            ],
        ),
        (
            &["lsp", "completion"],
            &[
                "nieve lsp completion examples/syntax/valid/function_syntax.nv 2:7",
                "nieve lsp completion examples/syntax/valid/function_syntax.nv 6:8",
                "nieve lsp completion examples/syntax/valid/function_syntax.nv 6:16",
            ],
        ),
        (
            &["lsp", "references"],
            &["nieve lsp references examples/syntax/valid/function_syntax.nv 6:5"],
        ),
        (
            &["lsp", "symbols"],
            &["nieve lsp symbols examples/syntax/valid/function_syntax.nv"],
        ),
        (
            &["lsp", "rename"],
            &["nieve lsp rename examples/syntax/valid/function_syntax.nv 6:5 identity2"],
        ),
        (
            &["lsp", "inlay-hints"],
            &["nieve lsp inlay-hints examples/syntax/valid/function_syntax.nv"],
        ),
        (
            &["lsp", "signature-help"],
            &["nieve lsp signature-help examples/syntax/valid/function_syntax.nv 6:16"],
        ),
    ];
    for &(args, examples) in examples {
        let output = nieve(&[args, &["--help"]].concat());
        assert!(output.status.success(), "{args:?}: {output:?}");
        let help = String::from_utf8_lossy(&output.stdout);
        for example in examples {
            assert!(help.contains(example), "{example:?} missing from {help}");
        }
    }
}

#[test]
fn generated_usage_matches_the_binary() {
    let output = nieve(&["__usage_spec__"]);
    assert!(output.status.success(), "{output:?}");

    let emitted = String::from_utf8(output.stdout).expect("UTF-8 Usage spec");
    let committed = include_str!("../nieve.usage.kdl").replace("\r\n", "\n");
    assert!(
        emitted == committed,
        "run `mise run render` to refresh the Usage spec"
    );
}

#[test]
fn operation_providers_and_documentation_work_across_workspace_packages() {
    let root = "examples/workspaces/resize/packages/app";
    let source = format!("{root}/src/main.nv");
    for path in [root, &format!("{root}/copo.nv")] {
        let checked = Command::new(env!("CARGO_BIN_EXE_nieve"))
            .args(["check", path, "--format", "json"])
            .output()
            .expect("check operation workspace");
        assert!(checked.status.success(), "{checked:?}");
        assert_eq!(String::from_utf8_lossy(&checked.stdout).trim(), "[]");
    }

    let hover = Command::new(env!("CARGO_BIN_EXE_nieve"))
        .args(["lsp", "hover", &source, "11:22"])
        .output()
        .expect("hover operation");
    assert!(hover.status.success(), "{hover:?}");
    let hover = String::from_utf8(hover.stdout).unwrap();
    assert!(hover.contains("printing::press"), "{hover}");
    assert!(hover.contains("dpi: Int = 300"), "{hover}");
    assert!(hover.contains("sets its print density"), "{hover}");
}

#[test]
fn check_matches_a_qualified_constant_from_another_module() {
    let checked = nieve(&[
        "check",
        "examples/packages/pattern_limits",
        "--format",
        "json",
    ]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(checked.stdout, b"[]\n");

    let definition = nieve(&[
        "lsp",
        "definition",
        "examples/packages/pattern_limits/src/main.nv",
        "5:17",
    ]);
    assert!(definition.status.success(), "{definition:?}");
    let location: serde_json::Value = serde_json::from_slice(&definition.stdout).unwrap();
    assert!(
        location["uri"]
            .as_str()
            .unwrap()
            .ends_with("/pattern_limits/src/limits.nv"),
        "{location}"
    );
}

#[test]
fn check_resolves_imports_against_host_packages() {
    let script = "examples/host/scripts/joined.nv";
    let without = nieve(&["check", script, "--format", "json"]);
    assert_eq!(without.status.code(), Some(1), "{without:?}");
    let without = String::from_utf8(without.stdout).unwrap();
    assert!(
        without.contains("nv::semantic::import_outside_package"),
        "{without}"
    );

    let with = nieve(&[
        "check",
        script,
        "--host",
        "examples/host/engine",
        "--format",
        "json",
    ]);
    assert!(with.status.success(), "{with:?}");
    assert_eq!(with.stdout, b"[]\n");

    let twice = nieve(&[
        "check",
        script,
        "--host",
        "examples/host/engine",
        "--host",
        "examples/host/engine",
    ]);
    assert_eq!(twice.status.code(), Some(2), "{twice:?}");
    assert_eq!(
        String::from_utf8(twice.stderr).unwrap().trim(),
        "error: two host copos are named `engine`"
    );
}

#[test]
fn check_resolves_for_over_a_suspending_host_iterator() {
    let checked = nieve(&[
        "check",
        "examples/host/scripts/count_lines.nv",
        "--host",
        "examples/host/net",
        "--format",
        "json",
    ]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(checked.stdout, b"[]\n");
}

#[test]
fn check_type_checks_the_complete_control_flow_example() {
    let checked = nieve(&[
        "check",
        "examples/host/scripts/routes.nv",
        "--host",
        "examples/host/net",
        "--format",
        "json",
    ]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(checked.stdout, b"[]\n");
}

#[test]
fn check_type_checks_host_config_load_with_try_report() {
    let checked = nieve(&[
        "check",
        "examples/host/scripts/load_config.nv",
        "--host",
        "examples/host/files",
        "--format",
        "json",
    ]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(checked.stdout, b"[]\n");
}

#[test]
fn check_reports_manifest_and_workspace_errors() {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let fixture = Fixture(
        std::env::temp_dir().join(format!("nieve-manifest-{}-{unique}", std::process::id())),
    );
    let write = |relative: &str, text: &str| {
        let file = fixture.0.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write("workspace.nv", "// Outer workspace.\n");
    write("inner/workspace.nv", "// Nested workspace.\n");
    write("inner/packages/nv/copo.nv", "#![project::copo(nv)]\n");
    write("inner/packages/nv/src/main.nv", "fn main() -> Int { 1 }\n");

    let package = fixture.0.join("inner/packages/nv");
    let output = nieve(&["check", package.to_str().unwrap(), "--format", "json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostics: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let codes: Vec<_> = diagnostics
        .as_array()
        .unwrap()
        .iter()
        .map(|diagnostic| diagnostic["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "nv::project::reserved_package_name",
            "nv::project::nested_workspace"
        ],
        "{diagnostics:#}"
    );
}

#[test]
fn check_reports_unknown_dependencies_and_duplicate_package_names() {
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let fixture =
        Fixture(std::env::temp_dir().join(format!("nieve-names-{}-{unique}", std::process::id())));
    let write = |relative: &str, text: &str| {
        let file = fixture.0.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write("workspace.nv", "// Workspace.\n");
    write(
        "packages/app/copo.nv",
        indoc! {r#"
            #![project::copo(app)]
            #![project::dependency(audio, source: workspace())]
        "#},
    );
    write("packages/app/src/main.nv", "fn main() -> Int { 1 }\n");
    write("packages/left/copo.nv", "#![project::copo(shared)]\n");
    write("packages/left/src/lib.nv", "fn left() -> Int { 1 }\n");
    write("packages/right/copo.nv", "#![project::copo(shared)]\n");
    write("packages/right/src/lib.nv", "fn right() -> Int { 1 }\n");
    write(
        "packages/bad/copo.nv",
        indoc! {r#"
            #![project::copo(bad)]
            #![project::dependency(audio, source: workspace("unexpected"))]
        "#},
    );
    write("packages/bad/src/main.nv", "fn main() -> Int { 1 }\n");

    let codes = |package: &str| {
        let path = fixture.0.join("packages").join(package);
        let output = nieve(&["check", path.to_str().unwrap(), "--format", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let diagnostics: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        diagnostics
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic["code"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(codes("app"), ["nv::project::unknown_dependency"]);
    assert_eq!(codes("left"), ["nv::project::duplicate_package_name"]);
    assert_eq!(codes("right"), ["nv::project::duplicate_package_name"]);
    assert_eq!(codes("bad"), ["nv::project::annotation"]);
    assert_eq!(codes("bad/copo.nv"), ["nv::project::annotation"]);

    write("copos/extra/copo.nv", "#![project::copo(extra)]");
    write(
        "copos/extra/src/lib.nv",
        "pub fn broken() -> Int { missing }",
    );
    for root in [fixture.0.clone(), fixture.0.join("workspace.nv")] {
        let output = nieve(&["check", root.to_str().unwrap(), "--format", "json"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let diagnostics: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let diagnostics = diagnostics.as_array().unwrap();
        assert_eq!(diagnostics.len(), 5, "{diagnostics:?}");
        assert!(
            diagnostics
                .iter()
                .any(|d| d.to_string().contains("extra/src/lib.nv"))
        );
    }
}

/// The bundled `nv` sources in the checkout that built the binary are the bundled package, so
/// checking them reports neither missing trusted permissions nor the reserved package name.
#[test]
fn checking_the_bundled_sources_in_the_checkout_is_clean() {
    let nv = concat!(env!("CARGO_MANIFEST_DIR"), "/copos/nv");
    for target in [
        format!("{nv}/src/lang/scope.nv"),
        format!("{nv}/src/lang"),
        format!("{nv}/src"),
        nv.to_owned(),
    ] {
        let output = nieve(&["check", &target, "--format", "json"]);
        assert!(output.status.success(), "{target}: {output:?}");
        assert_eq!(output.stdout, b"[]\n", "{target}");
    }
}

/// A package that merely calls itself `nv` and asks for the bundled permissions is not the
/// bundled package.
#[test]
fn a_user_package_called_nv_is_still_rejected() {
    let root = std::env::temp_dir().join(format!("nieve-cli-user-nv-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("copo.nv"),
        "#![project::copo(nv, permissions: [.LangItems, .Intrinsics])]\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.nv"),
        indoc! {r#"
            #[compiler::lang("scope_import")]
            #[meta::targets([.Module])]
            pub attribute import(_ module: ModuleRef);
        "#},
    )
    .unwrap();
    let output = nieve(&["check", root.to_str().unwrap(), "--format", "json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("nv::project::reserved_package_name"),
        "{text}"
    );
    assert!(text.contains("nv::semantic::annotation"), "{text}");
    fs::remove_dir_all(root).unwrap();
}

fn run_example(file: &str, arguments: &[&str]) -> (String, String, Option<i32>) {
    let mut args = vec!["run", file];
    if !arguments.is_empty() {
        args.push("--");
        args.extend_from_slice(arguments);
    }
    let output = nieve(&args);
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
        output.status.code(),
    )
}

#[test]
fn run_examples_check_against_the_sys_host_package() {
    let check = nieve(&["check", "examples/run", "--format", "json"]);
    assert!(check.status.success(), "{check:?}");
    assert_eq!(check.stdout, b"[]\n");
    assert_valid_examples("examples/run/src");
}

#[test]
fn run_executes_the_entry_function() {
    assert_eq!(
        run_example("examples/run/src/hello.nv", &[]),
        ("Hello from Nieve!\n".into(), String::new(), Some(0))
    );
    let (stdout, _, status) = run_example("examples/run/src/greet.nv", &["ada", "grace"]);
    assert_eq!(status, Some(0));
    assert_eq!(stdout, "[\"ada\", \"grace\"]\nHello, ada!\nHello, grace!\n");
    let (stdout, _, status) = run_example("examples/run/src/fizzbuzz.nv", &[]);
    assert_eq!(status, Some(0));
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            "1", "2", "Fizz", "4", "Buzz", "Fizz", "7", "8", "Fizz", "Buzz", "11", "Fizz", "13",
            "14", "FizzBuzz"
        ]
    );
    let (stdout, _, status) = run_example("examples/run/src/shapes.nv", &[]);
    assert_eq!(status, Some(0));
    assert_eq!(
        stdout,
        indoc! {"
            square area:
            9
            rectangle area:
            10
            point area:
            0
            19
            Size(width: 2, height: 5)
            shapes checked: point
        "}
    );
}

#[test]
fn run_accepts_a_shebang_and_completes_script_flags() {
    assert_eq!(
        run_example("examples/run/src/shebang_echo.nv", &["hi"]),
        ("hi\n".into(), String::new(), Some(0))
    );
    let complete = nieve(&["complete", "examples/run/src/echo.nv", "--", "echo", "--l"]);
    assert!(complete.status.success(), "{complete:?}");
    let stdout = String::from_utf8(complete.stdout).unwrap();
    assert!(stdout.lines().any(|line| line == "--loud"), "{stdout}");
}

#[test]
fn run_projects_typed_signature_arguments() {
    assert_eq!(
        run_example(
            "examples/run/src/echo.nv",
            &["hi", "--loud", "--times", "3"]
        ),
        ("hi!\n3\n".into(), String::new(), Some(0))
    );
    let help = nieve(&["run", "examples/run/src/echo.nv", "--", "--help"]);
    assert_eq!(help.status.code(), Some(0));
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.contains("Usage: echo"), "{help}");
    assert!(help.contains("<message>"), "{help}");
    let missing = nieve(&["run", "examples/run/src/echo.nv", "--"]);
    assert_eq!(missing.status.code(), Some(2));
    let stderr = String::from_utf8(missing.stderr).unwrap();
    assert!(stderr.contains("Missing required arg"), "{stderr}");
    assert!(stderr.contains("Usage: echo"), "{stderr}");
    let spec = nieve(&["spec", "examples/run/src/echo.nv"]);
    assert!(spec.status.success(), "{spec:?}");
    let kdl = String::from_utf8(spec.stdout).unwrap();
    assert!(kdl.contains("bin echo"), "{kdl}");
    assert!(kdl.contains("arg <message>"), "{kdl}");
    assert!(kdl.contains("flag --loud"), "{kdl}");
    assert!(kdl.contains("flag --times"), "{kdl}");
}

#[test]
fn run_projects_subcommand_enums_and_command_sugar() {
    assert_eq!(
        run_example("examples/run/src/tool.nv", &["status", "--verbose"]),
        ("status: verbose\n".into(), String::new(), Some(0))
    );
    assert_eq!(
        run_example("examples/run/src/tool.nv", &[]),
        ("status\n".into(), String::new(), Some(0))
    );
    assert_eq!(
        run_example("examples/run/src/tool.nv", &["sw", "main", "--create"]),
        ("main\ntrue\n".into(), String::new(), Some(0))
    );
    let spec = nieve(&["spec", "examples/run/src/tool.nv"]);
    assert!(spec.status.success(), "{spec:?}");
    let kdl = String::from_utf8(spec.stdout).unwrap();
    assert!(kdl.contains("default_subcommand status"), "{kdl}");
    assert!(kdl.contains("cmd switch"), "{kdl}");
    assert!(kdl.contains("alias sw"), "{kdl}");

    assert_eq!(
        run_example("examples/run/src/tasks_cmds.nv", &["build", "--release"]),
        ("release\n".into(), String::new(), Some(0))
    );
    assert_eq!(
        run_example("examples/run/src/tasks_cmds.nv", &["db", "migrate", "2"]),
        ("2\n".into(), String::new(), Some(0))
    );
    let sugar = nieve(&["spec", "examples/run/src/tasks_cmds.nv"]);
    assert!(sugar.status.success(), "{sugar:?}");
    let kdl = String::from_utf8(sugar.stdout).unwrap();
    assert!(kdl.contains("flag --release"), "{kdl}");
    assert!(kdl.contains("cmd migrate"), "{kdl}");

    assert_eq!(
        run_example(
            "examples/run/src/nested.nv",
            &["-q", "config", "-f", "a.toml", "--long"]
        ),
        (
            "true\n.Some(\"a.toml\")\ntrue\n".into(),
            String::new(),
            Some(0)
        )
    );
    assert_eq!(
        run_example("examples/run/src/nested.nv", &["sync", "apply"]),
        ("false\n.Some(.Apply)\n".into(), String::new(), Some(0))
    );
}

#[test]
fn run_projects_enums_option_vec_and_short_flags() {
    assert_eq!(
        run_example(
            "examples/run/src/deploy.nv",
            &[
                "api",
                "-e",
                "staging",
                "--tag",
                "v1",
                "--include",
                "a",
                "--include",
                "b"
            ]
        ),
        (
            "api\n.Staging\n.Some(\"v1\")\n[\"a\", \"b\"]\n".into(),
            String::new(),
            Some(0)
        )
    );
    assert_eq!(
        run_example("examples/run/src/deploy.nv", &["api"]),
        ("api\n.Dev\n.None\n[]\n".into(), String::new(), Some(0))
    );
    let help = nieve(&["run", "examples/run/src/deploy.nv", "--", "--help"]);
    assert_eq!(help.status.code(), Some(0));
    let help = String::from_utf8(help.stdout).unwrap();
    assert!(help.contains("Deploy a named service."), "{help}");
    assert!(help.contains("-e, --environment"), "{help}");
    assert!(help.contains("Target environment."), "{help}");
    let spec = nieve(&["spec", "examples/run/src/deploy.nv"]);
    assert!(spec.status.success(), "{spec:?}");
    let kdl = String::from_utf8(spec.stdout).unwrap();
    assert!(kdl.contains(r#"flag "-e --environment""#), "{kdl}");
    assert!(kdl.contains("choices"), "{kdl}");
    assert!(kdl.contains("flag --tag"), "{kdl}");
    assert!(kdl.contains("var=#true"), "{kdl}");
}

#[test]
fn run_expr_json_errors_and_task_commands() {
    let expr = nieve(&["run", "-e", "println(\"hi\")"]);
    assert_eq!(expr.status.code(), Some(0));
    assert_eq!(String::from_utf8(expr.stdout).unwrap(), "hi\n");
    let json = nieve(&["run", "examples/run/src/divide_by_zero.nv", "--json-errors"]);
    assert_eq!(json.status.code(), Some(1));
    let stderr = String::from_utf8(json.stderr).unwrap();
    assert!(stderr.contains("\"error\""), "{stderr}");
    let root = std::env::temp_dir().join(format!(
        "nieve-task-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::copy("examples/run/src/tasks_cmds.nv", root.join("tasks.nv")).unwrap();
    let task = nieve(&[
        "task",
        "--dir",
        root.to_str().unwrap(),
        "build",
        "--",
        "--release",
    ]);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(task.status.code(), Some(0));
    assert_eq!(String::from_utf8(task.stdout).unwrap(), "release\n");
}

#[test]
fn run_reports_exit_status_and_failures() {
    assert_eq!(
        run_example("examples/run/src/exit_status.nv", &[]),
        (String::new(), "exiting with status 3\n".into(), Some(3))
    );
    assert_eq!(
        run_example("examples/run/src/divide_by_zero.nv", &[]),
        ("5\n".into(), "error: division by zero\n".into(), Some(1))
    );
    assert_eq!(
        run_example("examples/run/src/integer_overflow.nv", &[]),
        (
            "-9223372036854775808\nnone\n".into(),
            "error: integer overflow\n".into(),
            Some(1)
        )
    );
    assert_eq!(
        run_example("examples/run/src/lambdas.nv", &[]),
        ("5\n6\n5\n9\n11\n[4, 5, 6]\n".into(), String::new(), Some(0))
    );
    assert_eq!(
        run_example("examples/run/src/closure_storage.nv", &[]),
        (
            "5\n6\n105\n6\n9\n0\n12\n13\n3\n7\n5\n8\n[1, 2]\n6\n[2, 3, 4]\n.Some(5)\n.Some(4)\n.Ok(5)\n.Err(13)\n".into(),
            String::new(),
            Some(0)
        )
    );
    assert_eq!(
        run_example("examples/run/src/mutable_capture.nv", &[]),
        (
            String::new(),
            "error: `main` uses a construct the VM cannot run yet: mutable lambda capture\n".into(),
            Some(70)
        )
    );
    let missing = nieve(&["run", "examples/run/src/hello.nv", "--entry", "start"]);
    assert_eq!(missing.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(missing.stderr).unwrap(),
        "error: no entry function `start` in this file\n"
    );
    let invalid = nieve(&["run", "examples/semantics/invalid/unknown_function.nv"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(
        String::from_utf8(invalid.stdout)
            .unwrap()
            .contains("nv::semantic::unknown_function")
    );
}

#[test]
fn test_lists_discovered_tests_in_text_and_json() {
    for path in example_nv_files("examples/test") {
        let file = path.to_str().unwrap();
        let clean = nieve(&["check", file, "--format", "json"]);
        assert!(clean.status.success(), "{file}: {clean:?}");
        assert_eq!(clean.stdout, b"[]\n", "{file}");
    }
    let package = nieve(&["check", "examples/test/package", "--format", "json"]);
    assert!(package.status.success(), "{package:?}");
    assert_eq!(package.stdout, b"[]\n", "{package:?}");

    let list = nieve(&["test", "examples/test", "--list"]);
    assert!(list.status.success(), "{list:?}");
    let text = String::from_utf8_lossy(&list.stdout);
    assert!(text.contains("parser_test.nv::parses_a_port"), "{text}");
    assert!(
        text.contains("parser_test.nv::strings::escapes::escapes_decode"),
        "{text}"
    );

    let json = nieve(&["test", "examples/test", "--list", "--format", "json"]);
    assert!(json.status.success(), "{json:?}");
    let listed: Vec<serde_json::Value> = serde_json::from_slice(&json.stdout).unwrap();
    assert!(
        listed
            .iter()
            .any(|test| test["function"] == "rejects_garbage" && test["name"] == "rejects garbage"),
        "{listed:?}"
    );

    let only = nieve(&["check", "examples/test/invalid/only.nv", "--format", "json"]);
    assert!(only.status.success(), "{only:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&only.stdout).unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "nv::test::only"),
        "{diagnostics:?}"
    );

    let run = nieve(&["test", "examples/test"]);
    assert!(run.status.success(), "{run:?}");
    let report = String::from_utf8_lossy(&run.stdout);
    assert!(report.contains("✓ parses_a_port"), "{report}");
    assert!(report.contains("↓ interactive"), "{report}");
    assert!(
        report.contains("✓ known_bug") || report.contains("✓"),
        "{report}"
    );
    assert!(report.contains("Tests  "), "{report}");

    let filtered = nieve(&["test", "examples/test", "-t", "parses_a_port"]);
    assert!(filtered.status.success(), "{filtered:?}");
    let filtered_out = String::from_utf8_lossy(&filtered.stdout);
    assert!(filtered_out.contains("parses_a_port"), "{filtered_out}");
    assert!(!filtered_out.contains("rejects garbage"), "{filtered_out}");

    let by_line = nieve(&["test", "examples/test/parser_test.nv:21"]);
    assert!(by_line.status.success(), "{by_line:?}");
    let by_line_out = String::from_utf8_lossy(&by_line.stdout);
    assert!(by_line_out.contains("parses_a_port"), "{by_line_out}");
    assert!(!by_line_out.contains("rejects garbage"), "{by_line_out}");

    let expected_fail = nieve(&["test", "examples/test/assertions.nv", "-t", "assert_fails"]);
    assert!(
        expected_fail.status.success(),
        "fails: true should pass when the body fails: {expected_fail:?}"
    );

    let equality = nieve(&["test", "examples/test/equality.nv"]);
    assert!(equality.status.success(), "{equality:?}");
    let equality_out = String::from_utf8_lossy(&equality.stdout);
    assert!(equality_out.contains("✓ integers_match"), "{equality_out}");
    assert!(
        equality_out.contains("✓ strings_differ_with_a_line_diff"),
        "{equality_out}"
    );

    let none = nieve(&["test", "examples/test", "-t", "no_such_test_name"]);
    assert_eq!(none.status.code(), Some(1), "{none:?}");
}

#[test]
fn lint_reports_bundled_rules_and_json() {
    let clean = nieve(&[
        "lint",
        "examples/lint/valid/used_names.nv",
        "--format",
        "json",
    ]);
    assert!(clean.status.success(), "{clean:?}");
    assert_eq!(clean.stdout, b"[]\n", "{clean:?}");

    let unused = nieve(&[
        "lint",
        "examples/lint/invalid/unused_import.nv",
        "--format",
        "json",
        "--only",
        "unused_import",
    ]);
    assert!(unused.status.success(), "{unused:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&unused.stdout).unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "nv::lint::unused_import"),
        "{diagnostics:?}"
    );

    let long = nieve(&[
        "lint",
        "examples/lint/invalid/long_function.nv",
        "--format",
        "json",
        "--only",
        "long_function",
    ]);
    assert!(long.status.success(), "{long:?}");
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&long.stdout).unwrap();
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic["code"] == "nv::lint::long_function"),
        "{diagnostics:?}"
    );

    for (file, code) in [
        (
            "examples/lint/invalid/unused_binding.nv",
            "nv::lint::unused_binding",
        ),
        (
            "examples/lint/invalid/unused_parameter.nv",
            "nv::lint::unused_parameter",
        ),
        (
            "examples/lint/invalid/allow_without_effect.nv",
            "nv::lint::allow_without_effect",
        ),
    ] {
        let output = nieve(&["lint", file, "--format", "json"]);
        assert!(
            output.status.success() || output.status.code() == Some(1),
            "{file}: {output:?}"
        );
        let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{file}: {}", String::from_utf8_lossy(&output.stdout)));
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic["code"] == code),
            "{file}: expected {code} in {diagnostics:?}"
        );
    }
}

#[test]
fn expected_errors_are_checked_but_not_executable() {
    let example = "examples/semantics/valid/diagnostic_expect.nv";
    assert!(nieve(&["check", example]).status.success());
    let run = nieve(&["run", example]);
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stdout).contains("nv::semantic::unknown_function"));
}

#[test]
fn lsp_resolves_bundled_contract_arguments() {
    let file = "copos/nv/src/control.nv";
    let source = std::fs::read_to_string(file).unwrap();
    let (row, line) = source
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("negated(value)"))
        .unwrap();
    for (token, signature) in [
        ("Returned", "Outcome::Returned(Bool)"),
        ("negated", "fn negated("),
    ] {
        let position = format!("{}:{}", row + 1, line.find(token).unwrap() + 1);
        let probe = |command| {
            let output = nieve(&["lsp", command, file, &position]);
            assert!(output.status.success(), "{output:?}");
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        };
        let hover = probe("hover");
        assert!(
            hover["contents"]["value"]
                .as_str()
                .unwrap()
                .contains(signature),
            "{hover}"
        );
        let definition = probe("definition");
        assert!(
            definition["uri"]
                .as_str()
                .unwrap()
                .ends_with("/lang/contract.nv"),
            "{definition}"
        );
        let start = &definition["range"]["start"];
        let contract = include_str!("../copos/nv/src/lang/contract.nv");
        let declaration = contract
            .lines()
            .nth(start["line"].as_u64().unwrap() as usize)
            .unwrap();
        assert!(declaration[start["character"].as_u64().unwrap() as usize..].starts_with(token));
    }
}

#[test]
fn docs_coverage_counts_families_and_reports_source_locations() {
    let output = nieve(&["docs", "coverage", "--format", "json"]);
    assert!(output.status.success(), "{output:?}");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let missing = report["missing"].as_array().unwrap();
    assert!(missing.windows(2).all(|w| w[0].as_str() < w[1].as_str()));
    assert!(!missing.iter().any(|id| id == "nv::control::try"));
    assert!(report["checked_examples"].as_u64().unwrap() >= 2);
    for entry in report["unchecked"].as_array().unwrap() {
        let (path, line) = entry.as_str().unwrap().rsplit_once(':').unwrap();
        assert!(path.starts_with("copos/"), "{path}");
        let source = std::fs::read_to_string(path).unwrap();
        assert!(
            source
                .lines()
                .nth(line.parse::<usize>().unwrap() - 1)
                .unwrap()
                .contains("nieve")
        );
    }
}

#[test]
fn docs_lookup_resolves_local_and_bundled_callables() {
    let lookup = |file, name| {
        let output = nieve(&["docs", "lookup", file, name, "--format", "json"]);
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()["declarations"].clone()
    };
    let local = lookup("copos/nv/docs/reference/try/src/main.nv", "read");
    assert_eq!(local[0]["signature"], "fn read() -> String throws String");
    let bundled = lookup("examples/syntax/valid/try_result.nv", "throw");
    assert!(bundled.as_array().unwrap().len() >= 2);
    assert_eq!(bundled[0]["path"], "nv/src/control.nv");
    let missing = nieve(&[
        "docs",
        "lookup",
        "copos/nv/docs/reference/try/src/main.nv",
        "missing_callable",
    ]);
    assert!(!missing.status.success());
}

#[test]
fn focused_reference_topics_resolve_offline() {
    for (name, id) in [
        ("option", "nv::outcome::Option"),
        ("result", "nv::outcome::Result"),
        ("unwrap_or", "nv::outcome::Option::unwrap_or"),
        ("not", "nv::control::not"),
        ("try_report", "nv::control::try_report"),
        ("contract", "nv::syntax::contract"),
        ("lazy", "nv::syntax::deferred"),
    ] {
        let output = nieve(&["docs", "ref", name, "--format", "json"]);
        assert!(output.status.success(), "{output:?}");
        let page: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(page["topic"]["id"], id);
    }
    let output = nieve(&["docs", "coverage", "--format", "json"]);
    let coverage: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(coverage["unresolved"], serde_json::json!([]));
}

#[test]
fn docs_read_a_local_copos_reference_offline() {
    let root = std::env::temp_dir().join(format!("nieve-docs-{}", std::process::id()));
    let copo = root.join("copos/library");
    let dir = copo.join("docs/reference");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(copo.join("src")).unwrap();
    fs::write(root.join("workspace.nv"), "").unwrap();
    fs::write(copo.join("copo.nv"), "#![project::copo(atlas)]").unwrap();
    fs::write(copo.join("src/lib.nv"), "pub fn hello() -> Int { 1 }").unwrap();
    let page = indoc! {r#"
        ---
        id: atlas::start
        title: Start
        description: Get started
        aliases: [start]
        ---

        import { declaration, files } from 'nieve:docs'

        export const sources = files('atlas')

        <Signature value={declaration('hello')} />

        <CodeView title="Source" files={sources} />

        <Human>

        Walkthrough

        </Human>

        <Agent>

        Checklist

        </Agent>
    "#};
    fs::write(dir.join("start.mdx"), page).unwrap();
    fs::create_dir(dir.join("concepts")).unwrap();
    fs::write(dir.join("README.md"), "Authoring instructions").unwrap();
    fs::write(
        dir.join("concepts/hello.md"),
        indoc! {r#"
        ---
        id: atlas::hello
        aliases: [hello]
        title: Greeting
        description: A local Markdown topic.
        ---

        A shared greeting.
    "#},
    )
    .unwrap();
    let run = |args: &[&str]| {
        let mut command = vec![
            "docs",
            "--copo",
            copo.to_str().unwrap(),
            "--format",
            "markdown",
        ];
        command.extend_from_slice(args);
        let output = nieve(&command);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let list = run(&["list"]);
    assert!(list.contains("atlas::start") && !list.contains("nv::control::try"));
    assert!(list.contains("atlas::hello"));
    let shared = run(&["ref", "hello"]);
    assert!(shared.contains("A shared greeting."));
    assert_eq!(shared, run(&["ref", "atlas::hello", "--agent"]));
    let human = run(&["ref", "start"]);
    assert!(
        human.contains("hello()") && human.contains("Walkthrough") && !human.contains("Checklist"),
        "{human}"
    );
    let agent = run(&["ref", "atlas::start", "--agent"]);
    assert!(agent.contains("Checklist") && !agent.contains("Walkthrough"));
    assert!(!run(&["search", "Checklist"]).contains("atlas::start"));
    assert!(run(&["search", "Checklist", "--agent"]).contains("atlas::start"));
    fs::write(dir.join("start.mdx"), page.replace("atlas::", "nv::")).unwrap();
    let output = nieve(&["docs", "list", "--copo", copo.to_str().unwrap()]);
    fs::remove_dir_all(root).unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("atlas::"));
}

#[test]
fn docs_editor_topics_resolve_by_current_and_previous_ids() {
    for topic in ["hover", "code_action"] {
        let current = format!("cli::lsp::{topic}");
        let previous = format!("nv::lsp::{topic}");
        let read = |id: &str, flags: &[&str]| {
            let mut args = vec!["docs", "ref", id, "--format", "json"];
            args.extend_from_slice(flags);
            let output = nieve(&args);
            assert!(output.status.success(), "{output:?}");
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        };
        let page = read(&current, &[]);
        assert_eq!(page["topic"]["id"], current);
        assert_eq!(page, read(&previous, &["--agent"]));
        let local = read(&current, &["--copo", "copos/cli"]);
        assert_eq!(page["markdown"], local["markdown"]);
        assert_eq!(
            page["topic"]["path"],
            format!("copos/cli/docs/reference/lsp/{topic}.md")
        );
    }
}

#[test]
fn docs_navigation_combines_the_bundled_copos() {
    let embedded = nieve(&["docs", "nav", "--format", "json"]);
    let local = nieve(&["docs", "nav", "--copo", "copos/nv", "--format", "json"]);
    assert!(local.status.success(), "{local:?}");
    let embedded: serde_json::Value = serde_json::from_slice(&embedded.stdout).unwrap();
    let cli = nieve(&["docs", "nav", "--copo", "copos/cli", "--format", "json"]);
    assert!(cli.status.success(), "{cli:?}");
    let cli: serde_json::Value = serde_json::from_slice(&cli.stdout).unwrap();
    let nav: serde_json::Value = serde_json::from_slice(&local.stdout).unwrap();
    let mut combined = nav.clone();
    combined["trees"][0]["items"]
        .as_array_mut()
        .unwrap()
        .extend_from_slice(cli["trees"][0]["items"].as_array().unwrap());
    assert_eq!(embedded, combined);
    assert_eq!(nav["trees"][1]["items"][0]["id"], "nv::control::try");
    let text = nieve(&["docs", "nav"]);
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("Capture an error")
    );
}
