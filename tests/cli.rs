use std::process::{Command, Output};

fn nieve(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nieve"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("run nieve")
}

#[test]
fn tree_and_ast_show_source_structure() {
    let file = "examples/syntax/valid/function_syntax.nv";
    let tree = nieve(&["tree", file]);
    assert!(tree.status.success(), "{tree:?}");
    let tree = String::from_utf8_lossy(&tree.stdout);
    assert!(
        tree.contains("    name: identifier \"identity\" [1:10"),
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

    let recovered = nieve(&["ast", "examples/syntax/invalid/missing_return_type.nv"]);
    assert!(recovered.status.success(), "{recovered:?}");
    assert!(String::from_utf8_lossy(&recovered.stdout).contains("ReturnType <missing>"));
}

#[test]
fn syntax_examples_report_errors_and_keep_the_parse_tree() {
    let valid = "examples/syntax/valid/function_syntax.nv";
    let clean = nieve(&["check", valid, "--format", "json"]);
    assert!(clean.status.success(), "{clean:?}");
    assert_eq!(clean.stdout, b"[]\n");

    let cases = [
        (
            "missing_closing_paren.nv",
            "nv::syntax::missing_token",
            "expected `)`",
        ),
        (
            "unexpected_token.nv",
            "nv::syntax::unexpected_input",
            "unexpected input",
        ),
        (
            "missing_return_type.nv",
            "nv::syntax::missing_token",
            "expected `identifier`",
        ),
    ];
    for (name, code, message) in cases {
        let file = format!("examples/syntax/invalid/{name}");
        let output = nieve(&["check", &file]);
        assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
        assert!(output.stderr.is_empty(), "{file}: {output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains(code), "{text}");
        assert!(text.contains(message), "{text}");
        assert!(text.contains(&file), "{text}");
        assert!(!text.contains('\x1b'), "{text}");

        let output = nieve(&["check", &file, "--format", "json"]);
        assert_eq!(output.status.code(), Some(1), "{file}: {output:?}");
        let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(diagnostics.len(), 1, "{file}");
        assert_eq!(diagnostics[0]["code"], code);
        assert_eq!(diagnostics[0]["message"], message);
    }

    let missing_paren = "examples/syntax/invalid/missing_closing_paren.nv";
    let tree = nieve(&["tree", missing_paren]);
    assert!(tree.status.success(), "{tree:?}");
    let text = String::from_utf8_lossy(&tree.stdout);
    assert!(text.contains("call_expression"), "{text}");
    assert!(text.contains("MISSING"), "{text}");
}

#[test]
fn lsp_probes_query_a_stdio_server() {
    let file = "examples/syntax/valid/function_syntax.nv";
    let hover = nieve(&["lsp", "hover", file, "6:5"]);
    assert!(hover.status.success(), "{hover:?}");
    let hover: serde_json::Value = serde_json::from_slice(&hover.stdout).unwrap();
    assert_eq!(
        hover["contents"]["value"],
        "function identity(value input: Int) -> Int"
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
        serde_json::json!({ "line": 0, "character": 8 })
    );

    let definition = nieve(&["lsp", "definition", file, "6:5"]);
    assert!(definition.status.success(), "{definition:?}");
    let definition: serde_json::Value = serde_json::from_slice(&definition.stdout).unwrap();
    assert_eq!(
        definition["range"]["start"],
        serde_json::json!({ "line": 0, "character": 9 })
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
            "start": { "line": 0, "character": 18 },
            "end": { "line": 0, "character": 23 }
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
        serde_json::json!({ "line": 0, "character": 9 })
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
        "function identity(value input: Int) -> Int"
    );
    assert_eq!(signature["activeParameter"], 0);

    let outside = nieve(&["lsp", "hover", file, "999:1"]);
    assert_eq!(outside.status.code(), Some(2), "{outside:?}");
    assert!(String::from_utf8_lossy(&outside.stderr).contains("LINE:COLUMN"));
}

#[test]
fn check_reports_semantic_diagnostics() {
    for valid in [
        "examples/semantics/valid/identity.nv",
        "examples/semantics/valid/overloads.nv",
        "examples/semantics/valid/local_bindings.nv",
    ] {
        let clean = nieve(&["check", valid, "--format", "json"]);
        assert!(clean.status.success(), "{valid}: {clean:?}");
        assert_eq!(clean.stdout, b"[]\n", "{valid}");
    }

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
    for command in ["tree", "ast", "check", "docs", "lsp"] {
        assert!(help.contains(command), "{command} missing from {help}");
    }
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
        "nieve docs nv::syntax::",
    ]);
    assert!(completion.status.success(), "{completion:?}");
    let completions = String::from_utf8(completion.stdout).unwrap();
    let listing = String::from_utf8(index.stdout).unwrap();
    for (alias, example) in [
        ("function", "function identity(value input: Int) -> Int"),
        ("parameter", "_ fallback: Int"),
        ("call", "choose(first: 1, second: identity(value: 42), 0)"),
    ] {
        let topic = format!("nv::syntax::{alias}");
        assert!(
            listing.contains(&topic) && completions.contains(&topic),
            "{topic}"
        );
        let page = nieve(&["docs", &topic]);
        let short = nieve(&["docs", alias]);
        assert!(page.status.success() && short.status.success());
        assert_eq!(page.stdout, short.stdout);
        assert!(String::from_utf8_lossy(&page.stdout).contains(example));
    }
    assert_eq!(nieve(&["docs", "unknown"]).status.code(), Some(2));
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
        let output = nieve(&["docs", topic, "--format", "json"]);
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
    let output = nieve(&["docs", "function"]);
    assert!(output.status.success());
    let rendered = String::from_utf8(output.stdout).unwrap();
    assert!(rendered.contains("╭─ Note") && rendered.contains("┌ identity.nv"));
    assert!(!rendered.contains("```nieve") && !rendered.contains('\x1b'));

    let output = nieve(&["docs", "function", "--format", "markdown"]);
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
