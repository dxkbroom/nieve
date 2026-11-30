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
    let cases: &[(&[&str], &str)] = &[
        (&["tree", "main.nv"], "tree file=\"main.nv\"\n"),
        (&["ast", "draft file.nv"], "ast file=\"draft file.nv\"\n"),
        (
            &["check", "main.nv"],
            "check file=\"main.nv\" format=text\n",
        ),
        (
            &["check", "main.nv", "--format", "json"],
            "check file=\"main.nv\" format=json\n",
        ),
        (&["lsp"], "lsp\n"),
    ];

    for (args, expected) in cases {
        let output = nieve(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(output.stdout, expected.as_bytes(), "{args:?}");
        assert!(output.stderr.is_empty(), "{args:?}: {output:?}");
    }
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
