use std::path::{Path, PathBuf};

use nieve_analysis::{Diagnostic, FileId, ModuleAnalysis, db::PackageData, db::SourceFile};
use nieve_base::Severity;
use nieve_config::Configuration;
use nieve_session::Snapshot;
use nieve_syntax::ParsedSource;

use crate::config::LintOptions;
use crate::context::LintContext;
use crate::registry::Registry;
use crate::rule::{Rule, RuleLevel, Tier};

/// Inputs for linting one analyzed file.
pub struct RunFile<'a> {
    pub registry: &'a Registry,
    pub config: &'a Configuration,
    pub options: &'a LintOptions,
    pub analysis: &'a ModuleAnalysis,
    pub snapshot: &'a Snapshot,
    pub package: PackageData,
    pub source: SourceFile,
    pub path: &'a Path,
    pub checker_diagnostics: Vec<Diagnostic>,
}

/// One file's checker diagnostics plus lint rule findings.
pub struct LintFileReport {
    pub path: PathBuf,
    pub text: std::sync::Arc<str>,
    pub parsed: ParsedSource,
    pub diagnostics: Vec<Diagnostic>,
}

/// Aggregate lint run result.
pub struct LintReport {
    pub files: Vec<LintFileReport>,
}

impl LintReport {
    pub fn has_errors(&self) -> bool {
        self.files.iter().any(|file| {
            file.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity == Severity::Error)
        })
    }
}

/// Run enabled rules for one analysis file and merge with checker diagnostics.
pub fn run_file(input: RunFile<'_>) -> Result<LintFileReport, String> {
    let RunFile {
        registry,
        config,
        options,
        analysis,
        snapshot,
        package,
        source,
        path,
        checker_diagnostics,
    } = input;
    let file = FileId::new(
        snapshot
            .package_inputs(package)
            .map_err(|_| "analysis was cancelled".to_owned())?
            .iter()
            .position(|&input| input == source)
            .ok_or_else(|| format!("{}: file is not part of the analysis", path.display()))?,
    );
    let text = snapshot.text(source);
    let parsed = snapshot.parse(source).clone();
    let ast = snapshot
        .ast(source)
        .map_err(|_| "analysis was cancelled".to_owned())?;
    let model = analysis
        .file_model(file)
        .ok_or_else(|| format!("{}: missing semantic model", path.display()))?;
    let before_lints = snapshot
        .diagnostics_before_lints(package, source)
        .map_err(|_| "analysis was cancelled".to_owned())?
        .unwrap_or_default();

    let relative = path.to_string_lossy().replace('\\', "/");
    let file_config = config.merged_for(Path::new(&relative));

    let mut rule_diagnostics = Vec::new();
    for rule in registry.filter_tier(options.tier) {
        if !options.allows(rule.group(), rule.name()) {
            continue;
        }
        let (mut level, options_value, _fix) = registry.effective(rule, &file_config);
        // `--only` selects a rule for inspection even when config leaves it off.
        if level == RuleLevel::Off && !options.only.is_empty() {
            level = RuleLevel::Warn;
        }
        if level == RuleLevel::Off || rule.tier() == Tier::Project {
            continue;
        }
        let ctx = LintContext {
            analysis,
            file,
            path,
            text: text.as_ref(),
            parsed: &parsed,
            ast,
            model,
            diagnostics_before_lints: &before_lints,
            options: options_value.as_ref(),
        };
        for mut diagnostic in rule.run(&ctx) {
            let Some(severity) = level.to_severity() else {
                continue;
            };
            diagnostic.severity = severity;
            rule_diagnostics.push(diagnostic);
        }
    }

    let rule_diagnostics = analysis.apply_lint_levels(rule_diagnostics, &parsed, text.as_ref());
    let mut diagnostics = checker_diagnostics;
    diagnostics.extend(rule_diagnostics);
    diagnostics.sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));

    Ok(LintFileReport {
        path: path.to_owned(),
        text,
        parsed,
        diagnostics,
    })
}

/// Convenience used by unit tests: run one rule against a prepared context.
pub fn run(rule: &dyn Rule, ctx: &LintContext<'_>, level: RuleLevel) -> Vec<Diagnostic> {
    if level == RuleLevel::Off {
        return Vec::new();
    }
    rule.run(ctx)
        .into_iter()
        .filter_map(|mut diagnostic| {
            diagnostic.severity = level.to_severity()?;
            Some(diagnostic)
        })
        .collect()
}
