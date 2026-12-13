use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

pub(super) struct UnusedImport;

impl Rule for UnusedImport {
    fn name(&self) -> &'static str {
        "unused_import"
    }

    fn code(&self) -> Code {
        Code::LintUnusedImport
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
            .unused_import_members()
            .into_iter()
            .map(|span| {
                self.code()
                    .diagnostic("imported name is never used in this file", span)
            })
            .collect()
    }
}
