use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

pub(super) struct UnusedBinding;

impl Rule for UnusedBinding {
    fn name(&self) -> &'static str {
        "unused_binding"
    }

    fn code(&self) -> Code {
        Code::LintUnusedBinding
    }

    fn tier(&self) -> Tier {
        Tier::File
    }

    fn category(&self) -> Category {
        Category::Correctness
    }

    fn default_level(&self) -> RuleLevel {
        RuleLevel::Warn
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Safe
    }

    fn run(&self, ctx: &LintContext<'_>) -> Vec<Diagnostic> {
        ctx.model
            .unused_bindings()
            .into_iter()
            .map(|(span, name)| {
                self.code()
                    .diagnostic(format!("binding `{name}` is never used"), span)
            })
            .collect()
    }
}
