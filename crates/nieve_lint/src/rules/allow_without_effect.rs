use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

pub(super) struct AllowWithoutEffect;

impl Rule for AllowWithoutEffect {
    fn name(&self) -> &'static str {
        "allow_without_effect"
    }

    fn code(&self) -> Code {
        Code::LintAllowWithoutEffect
    }

    fn tier(&self) -> Tier {
        Tier::File
    }

    fn category(&self) -> Category {
        Category::Suspicious
    }

    fn default_level(&self) -> RuleLevel {
        RuleLevel::Warn
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Safe
    }

    fn run(&self, ctx: &LintContext<'_>) -> Vec<Diagnostic> {
        ctx.analysis
            .allows_without_effect(ctx.diagnostics_before_lints, ctx.parsed, ctx.text)
            .into_iter()
            .map(|span| {
                self.code().diagnostic(
                    "`#[lint::allow]` does not silence any diagnostic in its scope",
                    span,
                )
            })
            .collect()
    }
}
