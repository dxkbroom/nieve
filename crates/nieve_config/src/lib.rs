//! Load and validate `nieve.jsonc` / `nieve.json` project configuration.
//!
//! The file configures tools (lint, format, check, test, run, shell, lsp). Package identity stays
//! in `package.nv`. Sections that no tool reads yet are still parsed and validated.

mod discover;
mod error;
mod merge;
mod model;
mod parse;
mod schema;

pub use discover::{LoadedConfig, load_from};
pub use error::ConfigError;
pub use merge::{deep_merge_value, merge_configurations};
pub use model::*;
pub use parse::{SpanIndex, parse_file, parse_str, parse_value_with_spans};
pub use schema::config_schema;

/// Deep-merge `overlay` onto `base` (alias of [`merge_configurations`]).
pub fn merge_configuration(base: &Configuration, overlay: &Configuration) -> Configuration {
    merge_configurations(base, overlay)
}

/// Apply matching overrides for a relative path string.
pub fn apply_overrides(config: &Configuration, relative_path: &str) -> Configuration {
    config.merged_for(std::path::Path::new(relative_path))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use indoc::indoc;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn parses_comments_and_trailing_commas() {
        let text = indoc! {r#"
            {
              // comment
              "root": true,
              "format": { "line_width": 100, },
              "lint": {
                "plugins": ["lint/"],
                "rules": {
                  "recommended": true,
                  "nv": {
                    "public_requires_explicit": "off",
                  },
                },
              },
            }
        "#};
        let config = parse_str(std::path::Path::new("nieve.jsonc"), text).unwrap();
        assert_eq!(config.root, Some(true));
        assert_eq!(config.format.unwrap().line_width, Some(100));
        let lint = config.lint.unwrap();
        assert_eq!(lint.plugins, vec!["lint/".to_owned()]);
        let rules = lint.rules.unwrap();
        assert_eq!(rules.recommended, Some(true));
        let nv = rules.groups.get("nv").unwrap();
        assert!(matches!(
            nv.get("public_requires_explicit"),
            Some(RuleConfiguration::Level(RuleLevel::Off))
        ));
    }

    #[test]
    fn unknown_key_reports_span() {
        let text = r#"{ "not_a_section": true }"#;
        let errors = parse_str(std::path::Path::new("nieve.jsonc"), text).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "nv::config::unknown_key");
        let span = errors[0].span.clone().expect("span");
        assert!(span.start < span.end);
        assert!(text[span].contains("not_a_section"));
    }

    #[test]
    fn rejects_single_quoted_strings() {
        let text = "{ 'root': true }";
        let errors = parse_str(std::path::Path::new("nieve.jsonc"), text).unwrap_err();
        assert_eq!(errors[0].code, "nv::config::parse");
    }

    #[test]
    fn jsonc_wins_over_json_with_warning() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("nieve.jsonc"),
            r#"{ "root": true, "format": { "line_width": 80 } }"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("nieve.json"),
            r#"{ "root": true, "format": { "line_width": 120 } }"#,
        )
        .unwrap();
        let loaded = load_from(dir.path()).unwrap();
        assert_eq!(loaded.config.format.unwrap().line_width, Some(80));
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.code == "nv::config::duplicate")
        );
    }

    #[test]
    fn merges_parent_until_root() {
        let dir = tempdir().unwrap();
        let child = dir.path().join("pkg");
        fs::create_dir_all(&child).unwrap();
        fs::write(
            dir.path().join("nieve.jsonc"),
            r#"{ "format": { "line_width": 100 }, "lint": { "plugins": ["parent/"] } }"#,
        )
        .unwrap();
        fs::write(
            child.join("nieve.jsonc"),
            r#"{ "root": true, "format": { "indent_width": 2 }, "lint": { "plugins": ["child/"] } }"#,
        )
        .unwrap();
        let loaded = load_from(&child).unwrap();
        let format = loaded.config.format.unwrap();
        assert_eq!(format.indent_width, Some(2));
        assert_eq!(format.line_width, None);
        assert_eq!(
            loaded.config.lint.unwrap().plugins,
            vec!["child/".to_owned()]
        );
    }

    #[test]
    fn merges_parent_when_not_root() {
        let dir = tempdir().unwrap();
        let child = dir.path().join("pkg");
        fs::create_dir_all(&child).unwrap();
        fs::write(dir.path().join("workspace.nv"), "// workspace\n").unwrap();
        fs::write(
            dir.path().join("nieve.jsonc"),
            r#"{ "format": { "line_width": 100 }, "lint": { "plugins": ["parent/"] } }"#,
        )
        .unwrap();
        fs::write(
            child.join("nieve.jsonc"),
            r#"{ "format": { "indent_width": 2 }, "lint": { "plugins": ["child/"] } }"#,
        )
        .unwrap();
        let loaded = load_from(&child).unwrap();
        let format = loaded.config.format.unwrap();
        assert_eq!(format.line_width, Some(100));
        assert_eq!(format.indent_width, Some(2));
        assert_eq!(
            loaded.config.lint.unwrap().plugins,
            vec!["child/".to_owned()]
        );
    }

    #[test]
    fn applies_overrides_in_order() {
        let text = indoc! {r#"
            {
              "lint": { "rules": { "nv": { "long_function": "warn" } } },
              "overrides": [
                {
                  "include": ["test/**"],
                  "lint": { "rules": { "nv": { "long_function": "off" } } }
                }
              ]
            }
        "#};
        let config = parse_str(std::path::Path::new("nieve.jsonc"), text).unwrap();
        let for_src = apply_overrides(&config, "src/main.nv");
        let for_test = apply_overrides(&config, "test/foo.nv");
        assert!(matches!(
            for_src
                .lint
                .as_ref()
                .unwrap()
                .rules
                .as_ref()
                .unwrap()
                .groups
                .get("nv")
                .unwrap()
                .get("long_function"),
            Some(RuleConfiguration::Level(RuleLevel::Warn))
        ));
        assert!(matches!(
            for_test
                .lint
                .as_ref()
                .unwrap()
                .rules
                .as_ref()
                .unwrap()
                .groups
                .get("nv")
                .unwrap()
                .get("long_function"),
            Some(RuleConfiguration::Level(RuleLevel::Off))
        ));
    }

    #[test]
    fn schema_includes_lint_plugins() {
        let schema = config_schema();
        let text = serde_json::to_string(&schema).unwrap();
        assert!(text.contains("\"plugins\""));
        assert!(text.contains("$schema"));
    }
}
