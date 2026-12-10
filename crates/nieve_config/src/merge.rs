use serde::Serialize;
use serde_json::Value;

use crate::model::Configuration;

/// Deep-merge `overlay` into `base`: objects merge key-by-key, arrays and scalars replace.
pub fn deep_merge_value(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            for (key, overlay_value) in overlay_map {
                match base_map.get_mut(&key) {
                    Some(existing) => deep_merge_value(existing, overlay_value),
                    None => {
                        base_map.insert(key, overlay_value);
                    }
                }
            }
        }
        (base_slot, overlay_value) => {
            *base_slot = overlay_value;
        }
    }
}

pub(crate) fn section_to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub(crate) fn value_to_configuration(value: Value) -> Result<Configuration, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

/// Merge `overlay` configuration value onto `base`, returning the typed result.
pub fn merge_configurations(base: &Configuration, overlay: &Configuration) -> Configuration {
    let mut base_value = section_to_value(base);
    deep_merge_value(&mut base_value, section_to_value(overlay));
    value_to_configuration(base_value).unwrap_or_else(|_| overlay.clone())
}
