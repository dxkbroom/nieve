use schemars::schema_for;
use serde_json::Value;

use crate::model::Configuration;

/// JSON Schema for `nieve.jsonc` / `nieve.json`.
pub fn config_schema() -> Value {
    let schema = schema_for!(Configuration);
    let mut value = serde_json::to_value(schema).expect("configuration schema serializes");
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "$schema".to_owned(),
            Value::String("https://json-schema.org/draft/2020-12/schema".to_owned()),
        );
        object
            .entry("$id".to_owned())
            .or_insert_with(|| Value::String("nieve.schema.json".to_owned()));
        object
            .entry("title".to_owned())
            .or_insert_with(|| Value::String("nieve.jsonc".to_owned()));
        object.entry("description".to_owned()).or_insert_with(|| {
            Value::String(
                "Nieve project configuration for lint, format, check, test, run, shell, and lsp."
                    .to_owned(),
            )
        });
    }
    value
}
