use nieve_analysis::{Code, Diagnostic};

use crate::context::LintContext;
use crate::rule::{Category, FixKind, Rule, RuleLevel, Tier};

/// Declared and off by default. Requirements syntax is not in the model yet (`req/03`), so this
/// rule records no findings until that lands.
pub(super) struct PublicRequiresExplicit;

impl Rule for PublicRequiresExplicit {
    fn name(&self) -> &'static str {
        "public_requires_explicit"
    }

    fn code(&self) -> Code {
        Code::LintPublicRequiresExplicit
    }

    fn tier(&self) -> Tier {
        Tier::File
    }

    fn category(&self) -> Category {
        Category::Pedantic
    }

    fn default_level(&self) -> RuleLevel {
        RuleLevel::Off
    }

    fn recommended(&self) -> bool {
        false
    }

    fn fix_kind(&self) -> FixKind {
        FixKind::Unsafe
    }

    fn run(&self, _ctx: &LintContext<'_>) -> Vec<Diagnostic> {
        // No `requires` clause in the AST or semantic model until req/03.
        Vec::new()
    }
}
