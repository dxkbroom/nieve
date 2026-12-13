use std::{collections::HashMap, ops::Range, path::Path};

use jsonc_parser::{
    CollectOptions, CommentCollectionStrategy, ParseOptions, common::Ranged, parse_to_ast,
};

use crate::{error::ConfigError, model::Configuration};

/// JSONC options: comments and trailing commas only (no JSON5 extras).
pub(crate) fn jsonc_options() -> ParseOptions {
    ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    }
}

/// Parse and validate a configuration document from `text`.
pub fn parse_str(path: &Path, text: &str) -> Result<Configuration, Vec<ConfigError>> {
    let (value, spans) = parse_value_with_spans(path, text)?;
    deserialize_configuration(path, value, &spans)
}

/// Key and value byte spans for paths in a parsed configuration document.
pub struct SpanIndex {
    keys: HashMap<String, Range<usize>>,
    values: HashMap<String, Range<usize>>,
}

impl SpanIndex {
    fn new() -> Self {
        Self {
            keys: HashMap::new(),
            values: HashMap::new(),
        }
    }

    /// Span of the object key at `path` (dot-separated), if present.
    pub fn key(&self, path: &str) -> Option<Range<usize>> {
        self.keys.get(path).cloned()
    }

    /// Span of the value at `path` (dot-separated), if present.
    pub fn value(&self, path: &str) -> Option<Range<usize>> {
        self.values.get(path).cloned()
    }

    fn lookup_field(&self, field: &str) -> Option<Range<usize>> {
        self.key(field).or_else(|| {
            let suffix = format!(".{field}");
            self.keys
                .iter()
                .find(|(path, _)| path.as_str() == field || path.ends_with(&suffix))
                .map(|(_, span)| span.clone())
        })
    }
}

/// Parse JSONC `text` into a value and a span index for its keys and values.
pub fn parse_value_with_spans(
    path: &Path,
    text: &str,
) -> Result<(serde_json::Value, SpanIndex), Vec<ConfigError>> {
    let collect = CollectOptions {
        comments: CommentCollectionStrategy::Off,
        tokens: false,
    };
    let parsed = parse_to_ast(text, &collect, &jsonc_options()).map_err(|error| {
        let range = error.range();
        vec![ConfigError::parse(
            path,
            range.start..range.end,
            error.to_string(),
        )]
    })?;

    let Some(ast) = parsed.value else {
        return Err(vec![ConfigError::parse(
            path,
            0..0,
            "configuration file is empty",
        )]);
    };

    let mut spans = SpanIndex::new();
    collect_spans("", &ast, &mut spans);
    let value: serde_json::Value = ast.into();
    if !value.is_object() {
        let span = spans.value("").or(Some(0..text.len()));
        return Err(vec![ConfigError::type_error(
            path,
            span,
            "configuration root must be a JSON object",
        )]);
    }
    Ok((value, spans))
}

fn collect_spans(path: &str, value: &jsonc_parser::ast::Value<'_>, spans: &mut SpanIndex) {
    let range = value.range();
    spans.values.insert(path.to_owned(), range.start..range.end);
    match value {
        jsonc_parser::ast::Value::Object(object) => {
            for prop in &object.properties {
                let name = prop.name.as_str();
                let child = if path.is_empty() {
                    name.to_owned()
                } else {
                    format!("{path}.{name}")
                };
                let name_range = prop.name.range();
                spans
                    .keys
                    .insert(child.clone(), name_range.start..name_range.end);
                collect_spans(&child, &prop.value, spans);
            }
        }
        jsonc_parser::ast::Value::Array(array) => {
            for (index, element) in array.elements.iter().enumerate() {
                let child = if path.is_empty() {
                    index.to_string()
                } else {
                    format!("{path}.{index}")
                };
                collect_spans(&child, element, spans);
            }
        }
        _ => {}
    }
}

pub(crate) fn deserialize_configuration(
    path: &Path,
    value: serde_json::Value,
    spans: &SpanIndex,
) -> Result<Configuration, Vec<ConfigError>> {
    match serde_json::from_value::<Configuration>(value) {
        Ok(config) => Ok(config),
        Err(error) => {
            let message = error.to_string();
            let span = unknown_field_name(&message)
                .and_then(|field| spans.lookup_field(field))
                .or_else(|| spans.value(""));
            if message.contains("unknown field") {
                Err(vec![ConfigError::unknown_key(
                    path,
                    span.unwrap_or(0..0),
                    message,
                )])
            } else {
                Err(vec![ConfigError::type_error(path, span, message)])
            }
        }
    }
}

fn unknown_field_name(message: &str) -> Option<&str> {
    let rest = message.strip_prefix("unknown field `")?;
    let end = rest.find('`')?;
    Some(&rest[..end])
}

/// Parse a JSON value from a config file for merging, validating the typed shape.
pub(crate) fn parse_file_value(
    path: &Path,
) -> Result<(Configuration, serde_json::Value), Vec<ConfigError>> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        vec![ConfigError::io(
            path,
            format!("could not read {}: {error}", path.display()),
        )]
    })?;
    let (value, spans) = parse_value_with_spans(path, &text)?;
    let config = deserialize_configuration(path, value.clone(), &spans)?;
    Ok((config, value))
}

/// Read and validate a configuration file from disk.
pub fn parse_file(path: &Path) -> Result<Configuration, Vec<ConfigError>> {
    parse_file_value(path).map(|(config, _)| config)
}
