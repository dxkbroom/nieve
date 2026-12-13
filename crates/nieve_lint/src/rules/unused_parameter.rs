use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

pub(super) struct UnusedParameter;

impl Rule for UnusedParameter {
    fn name(&self) -> &'static str {
        "unused_parameter"
    }

    fn code(&self) -> Code {
        Code::LintUnusedParameter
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
        FixKind::None
    }

    fn run(&self, ctx: &LintContext<'_>) -> Vec<Diagnostic> {
        ctx.model
            .unused_parameters()
            .into_iter()
            .map(|(span, name)| {
                self.code()
                    .diagnostic(format!("parameter `{name}` is never used"), span)
            })
            .collect()
    }
}
