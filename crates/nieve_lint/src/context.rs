use nieve_analysis::{Diagnostic, ModuleAnalysis, SemanticModel, ast::SourceFile};
use nieve_base::FileId;
use nieve_syntax::ParsedSource;

/// Per-file inputs a rule reads.
pub struct LintContext<'a> {
    pub analysis: &'a ModuleAnalysis,
    pub file: FileId,
    pub path: &'a std::path::Path,
    pub text: &'a str,
    pub parsed: &'a ParsedSource,
    pub ast: &'a SourceFile,
    pub model: &'a SemanticModel,
    /// Checker diagnostics before in-source lint attributes.
    pub diagnostics_before_lints: &'a [Diagnostic],
    /// Options object from `nieve.jsonc` for this rule, if any.
    pub options: Option<&'a serde_json::Value>,
}
