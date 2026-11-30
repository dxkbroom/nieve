use std::process::{Command, Output};

fn nieve(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nieve"))
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("run nieve")
}

#[test]
fn playground_commands_echo_parsed_arguments() {
    let cases: &[(&[&str], &str)] = &[(&["ast", "draft file.nv"], "ast file=\"draft file.nv\"\n")];

    for (args, expected) in cases {
        let output = nieve(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(output.stdout, expected.as_bytes(), "{args:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
    }
}

#[test]
fn syntax_examples_report_errors_and_keep_the_parse_tree() {
    let valid = "examples/syntax/valid/labeled_call.nv";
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
    let file = "examples/syntax/valid/labeled_call.nv";
    let hover = nieve(&["lsp", "hover", file, "6:5"]);
    assert!(hover.status.success(), "{hover:?}");
    let hover: serde_json::Value = serde_json::from_slice(&hover.stdout).unwrap();
    assert_eq!(
        hover["contents"]["value"],
        "function identity(value input: Int) -> Int"
    );

    let definition = nieve(&["lsp", "definition", file, "6:5"]);
    assert!(definition.status.success(), "{definition:?}");
    let definition: serde_json::Value = serde_json::from_slice(&definition.stdout).unwrap();
    assert_eq!(
        definition["range"]["start"],
        serde_json::json!({ "line": 0, "character": 9 })
    );

    let outside = nieve(&["lsp", "hover", file, "999:1"]);
    assert_eq!(outside.status.code(), Some(2), "{outside:?}");
    assert!(String::from_utf8_lossy(&outside.stderr).contains("LINE:COLUMN"));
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
    for command in ["tree", "ast", "check", "lsp"] {
        assert!(help.contains(command), "{command} missing from {help}");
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
