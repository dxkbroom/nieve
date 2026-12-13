use nieve_analysis::{Code, Diagnostic};
use nieve_config::{FixKind as ConfigFixKind, RuleLevel as ConfigRuleLevel};

use crate::context::LintContext;

/// When a rule is allowed to run relative to the checker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tier {
    Syntax,
    File,
    Project,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Syntax => "syntax",
            Self::File => "file",
            Self::Project => "project",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "syntax" => Some(Self::Syntax),
            "file" => Some(Self::File),
            "project" => Some(Self::Project),
            _ => None,
        }
    }
}

/// Oxc-style category tag for a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Correctness,
    Suspicious,
    Pedantic,
    Perf,
    Style,
    Restriction,
    Nursery,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Correctness => "correctness",
            Self::Suspicious => "suspicious",
            Self::Pedantic => "pedantic",
            Self::Perf => "perf",
            Self::Style => "style",
            Self::Restriction => "restriction",
            Self::Nursery => "nursery",
        }
    }
}

/// How far a rule's fixes may go under `--write` (carried now; applied in lint/03).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FixKind {
    None,
    Safe,
    Unsafe,
}

impl From<ConfigFixKind> for FixKind {
    fn from(value: ConfigFixKind) -> Self {
        match value {
            ConfigFixKind::None => Self::None,
            ConfigFixKind::Safe => Self::Safe,
            ConfigFixKind::Unsafe => Self::Unsafe,
        }
    }
}

/// Effective diagnostic level for a rule after config and attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuleLevel {
    Off,
    Info,
    Warn,
    Error,
}

impl From<ConfigRuleLevel> for RuleLevel {
    fn from(value: ConfigRuleLevel) -> Self {
        match value {
            ConfigRuleLevel::Off => Self::Off,
            ConfigRuleLevel::Info => Self::Info,
            ConfigRuleLevel::Warn => Self::Warn,
            ConfigRuleLevel::Error => Self::Error,
        }
    }
}

impl RuleLevel {
    pub fn to_severity(self) -> Option<nieve_base::Severity> {
        match self {
            Self::Off => None,
            Self::Info | Self::Warn => Some(nieve_base::Severity::Warning),
            Self::Error => Some(nieve_base::Severity::Error),
        }
    }
}

/// A bundled lint rule.
pub trait Rule: Send + Sync {
    /// Config group (`nv` for bundled rules).
    fn group(&self) -> &'static str {
        "nv"
    }

    /// Short rule name as used in `lint.rules.nv.<name>`.
    fn name(&self) -> &'static str;

    /// Declared diagnostic code.
    fn code(&self) -> Code;

    fn tier(&self) -> Tier;

    fn category(&self) -> Category;

    fn default_level(&self) -> RuleLevel;

    fn fix_kind(&self) -> FixKind {
        FixKind::None
    }

    /// Whether `recommended: true` enables this rule at its default level.
    fn recommended(&self) -> bool {
        !matches!(self.default_level(), RuleLevel::Off)
            && !matches!(self.category(), Category::Pedantic | Category::Restriction)
    }

    fn run(&self, ctx: &LintContext<'_>) -> Vec<Diagnostic>;
}
