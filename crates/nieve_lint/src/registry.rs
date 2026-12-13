use std::collections::BTreeMap;

use nieve_config::{Configuration, LintConfig, RuleConfiguration, RuleOptions};

use crate::rule::{FixKind, Rule, RuleLevel, Tier};
use crate::rules;

/// All known bundled rules, keyed by `group::name`.
pub struct Registry {
    rules: Vec<&'static dyn Rule>,
    by_key: BTreeMap<String, usize>,
}

impl Registry {
    pub fn new(rules: Vec<&'static dyn Rule>) -> Self {
        let by_key = rules
            .iter()
            .enumerate()
            .map(|(index, rule)| (format!("{}::{}", rule.group(), rule.name()), index))
            .collect();
        Self { rules, by_key }
    }

    pub fn rules(&self) -> &[&'static dyn Rule] {
        &self.rules
    }

    pub fn get(&self, group: &str, name: &str) -> Option<&'static dyn Rule> {
        let key = format!("{group}::{name}");
        self.by_key.get(&key).map(|&index| self.rules[index])
    }

    pub fn contains(&self, group: &str, name: &str) -> bool {
        self.get(group, name).is_some()
    }

    /// Resolve the effective level and options for `rule` from config (without attributes).
    ///
    /// Precedence, strongest first after attributes: per-file overrides (already merged into
    /// `config`), then `rules`, then `categories`, then `recommended`, then the rule default.
    pub fn effective(
        &self,
        rule: &dyn Rule,
        config: &Configuration,
    ) -> (RuleLevel, Option<serde_json::Value>, FixKind) {
        let mut level = rule.default_level();
        let mut options = None;
        let mut fix = rule.fix_kind();
        let Some(lint) = config.lint.as_ref() else {
            return (level, options, fix);
        };

        if let Some(groups) = &lint.rules {
            match groups.recommended {
                Some(true) if rule.recommended() && level == RuleLevel::Off => {
                    level = RuleLevel::Warn;
                }
                Some(false) if rule.recommended() => {
                    level = RuleLevel::Off;
                }
                _ => {}
            }
        }

        if let Some(category_level) = lint.categories.get(rule.category().as_str()) {
            level = RuleLevel::from(*category_level);
        }

        if let Some((rule_level, rule_options, rule_fix)) =
            rule_setting(lint, rule.group(), rule.name())
        {
            level = rule_level;
            if let Some(value) = rule_options {
                options = Some(value);
            }
            if let Some(kind) = rule_fix {
                fix = kind;
            }
        }

        (level, options, fix)
    }

    pub fn filter_tier<'a>(
        &'a self,
        tier: Option<Tier>,
    ) -> impl Iterator<Item = &'static dyn Rule> + 'a {
        self.rules
            .iter()
            .copied()
            .filter(move |rule| tier.is_none_or(|wanted| rule.tier() == wanted))
    }
}

fn rule_setting(
    lint: &LintConfig,
    group: &str,
    name: &str,
) -> Option<(RuleLevel, Option<serde_json::Value>, Option<FixKind>)> {
    let groups = lint.rules.as_ref()?;
    let rules = groups.groups.get(group)?;
    let configuration = rules.get(name)?;
    Some(match configuration {
        RuleConfiguration::Level(level) => (RuleLevel::from(*level), None, None),
        RuleConfiguration::Options(RuleOptions {
            level,
            fix,
            options,
        }) => (
            RuleLevel::from(*level),
            options.clone(),
            fix.map(FixKind::from),
        ),
    })
}

/// The first batch of bundled Rust rules.
pub fn bundled_registry() -> Registry {
    Registry::new(rules::all())
}
