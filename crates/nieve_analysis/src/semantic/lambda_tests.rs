use crate::Code;
use indoc::indoc;

fn codes(source: &str) -> Vec<Code> {
    crate::test_support::diagnostics(source)
        .into_iter()
        .map(|diagnostic| Code::of(&diagnostic).expect("a declared code"))
        .collect()
}

#[test]
fn implicit_and_explicit_lambdas_inhabit_function_types() {
    assert!(
        codes(indoc! {r#"
            function times(_ left: Int, _ right: Int) -> Int { left }
            function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
                action(value)
            }
            function run() -> Int {
                let double: function(_ x: Int) -> Int = { times($0, 2) };
                apply({ times($0, $0) }, 3);
                apply({ a -> times(a, 2) }, 4)
            }
        "#})
        .is_empty()
    );
}

#[test]
fn nested_implicit_parameters_shadow_and_named_outers_remain() {
    assert!(
        codes(indoc! {r#"
            function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
                action(value)
            }
            function run() -> Int {
                apply({ outer -> apply({ $0 }, outer) }, 1)
            }
        "#})
        .is_empty()
    );
}

#[test]
fn mixed_parameters_arity_and_missing_context_are_errors() {
    assert_eq!(
        codes(indoc! {r#"
            function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
                action(value)
            }
            function run() -> Int { apply({ a -> $0 }, 1) }
        "#}),
        [Code::MixedLambdaParameters, Code::ImplicitParameter]
    );
    assert!(
        codes(indoc! {r#"
        function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
            action(value)
        }
        function run() -> Int { apply({ $1 }, 1) }
    "#})
        .contains(&Code::LambdaArity)
    );
    assert_eq!(
        codes("function run() -> Int { { $0 } }"),
        [Code::UntypedLambda]
    );
}

#[test]
fn trailing_lambda_on_a_method_uses_the_last_parameter() {
    assert!(
        codes(indoc! {r#"
            struct User { active: Bool }
            impl User {
                function kept(self, _ keep: function(_ user: User) -> Bool) -> Bool {
                    keep(self)
                }
            }
            function run(user: User) -> Bool { user.kept { $0.active } }
        "#})
        .is_empty()
    );
    assert!(
        codes(indoc! {r#"
            function show(_ value: Int) -> Int { value }
            function run() -> Int { show { $0 } }
        "#})
        .contains(&Code::UntypedLambda)
    );
}
