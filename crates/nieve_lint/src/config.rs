use std::path::{Path, PathBuf};

use nieve_config::{ConfigError, Configuration, SpanIndex, parse_value_with_spans};

use crate::registry::Registry;
use crate::rule::Tier;

/// CLI filters applied on top of configuration.
#[derive(Clone, Debug, Default)]
pub struct LintOptions {
    pub only: Vec<String>,
    pub skip: Vec<String>,
    pub tier: Option<Tier>,
}

impl LintOptions {
    pub fn allows(&self, group: &str, name: &str) -> bool {
        let key = format!("{group}::{name}");
        let short = name.to_owned();
        if !self.only.is_empty() {
            let matched = self
                .only
                .iter()
                .any(|filter| filter == &key || filter == &short || filter == group);
            if !matched {
                return false;
            }
        }
        !self
            .skip
            .iter()
            .any(|filter| filter == &key || filter == &short)
    }
}

/// Reject unknown rule names in `lint.rules` (and overrides) with key spans.
pub fn validate_lint_config(
    path: &Path,
    text: &str,
    config: &Configuration,
    registry: &Registry,
) -> Result<(), Vec<ConfigError>> {
    let (_, spans) = parse_value_with_spans(path, text)?;
    let mut errors = Vec::new();
    if let Some(lint) = &config.lint {
        collect_unknown_rules(
            path,
            &spans,
            "lint.rules",
            lint.rules.as_ref(),
            registry,
            &mut errors,
        );
    }
    for (index, entry) in config.overrides.iter().enumerate() {
        if let Some(lint) = &entry.lint {
            collect_unknown_rules(
                path,
                &spans,
                &format!("overrides.{index}.lint.rules"),
                lint.rules.as_ref(),
                registry,
                &mut errors,
            );
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn collect_unknown_rules(
    path: &Path,
    spans: &SpanIndex,
    prefix: &str,
    groups: Option<&nieve_config::RuleGroups>,
    registry: &Registry,
    errors: &mut Vec<ConfigError>,
) {
    let Some(groups) = groups else {
        return;
    };
    for (group, rules) in &groups.groups {
        for name in rules.keys() {
            if registry.contains(group, name) {
                continue;
            }
            let key_path = format!("{prefix}.{group}.{name}");
            let span = spans
                .key(&key_path)
                .or_else(|| spans.value(&key_path))
                .unwrap_or(0..0);
            errors.push(ConfigError::unknown_rule(
                PathBuf::from(path),
                span,
                format!("unknown lint rule `{group}::{name}`"),
            ));
        }
    }
}
