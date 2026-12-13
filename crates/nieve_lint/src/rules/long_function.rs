use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

pub(super) struct LongFunction;

const DEFAULT_MAX_STATEMENTS: u64 = 50;

impl Rule for LongFunction {
    fn name(&self) -> &'static str {
        "long_function"
    }

    fn code(&self) -> Code {
        Code::LintLongFunction
    }

    fn tier(&self) -> Tier {
        Tier::File
    }

    fn category(&self) -> Category {
        Category::Pedantic
    }

    fn default_level(&self) -> RuleLevel {
        // Pedantic: off until enabled in config or via `--only`.
        RuleLevel::Off
    }

    fn recommended(&self) -> bool {
        false
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::None
    }

    fn run(&self, ctx: &LintContext<'_>) -> Vec<Diagnostic> {
        let max = ctx
            .options
            .and_then(|value| value.get("max_statements"))
            .and_then(|value| value.as_u64())
            .unwrap_or(DEFAULT_MAX_STATEMENTS);
        let mut findings = Vec::new();
        for function in &ctx.ast.functions {
            let Some(body) = &function.body else {
                continue;
            };
            let count = body.statements.len() as u64;
            if count <= max {
                continue;
            }
            let span = function
                .name
                .as_ref()
                .map(|name| name.span.clone())
                .unwrap_or_else(|| function.span.clone());
            let name = function
                .name
                .as_ref()
                .map(|name| name.text.to_string())
                .unwrap_or_else(|| "<anonymous>".to_owned());
            findings.push(self.code().diagnostic(
                format!("function `{name}` has {count} statements (max is {max})"),
                span,
            ));
        }
        for implementation in &ctx.ast.inherent_impls {
            for function in &implementation.functions {
                push_long(self.code(), function, max, &mut findings);
            }
        }
        for implementation in &ctx.ast.impls {
            for function in &implementation.functions {
                push_long(self.code(), function, max, &mut findings);
            }
        }
        for trait_decl in &ctx.ast.traits {
            for function in &trait_decl.methods {
                push_long(self.code(), function, max, &mut findings);
            }
        }
        findings
    }
}

fn push_long(
    code: Code,
    function: &nieve_analysis::ast::Function,
    max: u64,
    findings: &mut Vec<Diagnostic>,
) {
    let Some(body) = &function.body else {
        return;
    };
    let count = body.statements.len() as u64;
    if count <= max {
        return;
    }
    let span = function
        .name
        .as_ref()
        .map(|name| name.span.clone())
        .unwrap_or_else(|| function.span.clone());
    let name = function
        .name
        .as_ref()
        .map(|name| name.text.to_string())
        .unwrap_or_else(|| "<anonymous>".to_owned());
    findings.push(code.diagnostic(
        format!("function `{name}` has {count} statements (max is {max})"),
        span,
    ));
}
