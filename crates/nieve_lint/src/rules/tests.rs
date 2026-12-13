//! Keep lint codes named in test code for the analysis coverage inventory.

#[test]
fn bundled_rule_codes_are_named() {
    use nieve_analysis::Code;

    let codes = [
        Code::LintUnusedImport,
        Code::LintUnusedBinding,
        Code::LintUnusedParameter,
        Code::LintAllowWithoutEffect,
        Code::LintLongFunction,
        Code::LintPublicRequiresExplicit,
    ];
    for code in codes {
        assert!(code.as_str().starts_with("nv::lint::"), "{code:?}");
    }
    assert_eq!(crate::bundled_registry().rules().len(), 6);
}
