use std::path::{Path, PathBuf};

use crate::{
    error::ConfigError,
    merge::{deep_merge_value, value_to_configuration},
    model::Configuration,
    parse::parse_file_value,
};

const CONFIG_JSONC: &str = "nieve.jsonc";
const CONFIG_JSON: &str = "nieve.json";
const WORKSPACE_FILE: &str = "workspace.nv";

/// A loaded configuration with the nearest file path and any non-fatal warnings.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    /// Nearest config file that contributed to this load, if any.
    pub path: Option<PathBuf>,
    pub config: Configuration,
    pub warnings: Vec<ConfigError>,
}

/// Walk from `start` to the workspace / marked root, merge parents and optional user defaults.
pub fn load_from(start: &Path) -> Result<LoadedConfig, Vec<ConfigError>> {
    let mut warnings = Vec::new();
    let chain = discover_chain(start, &mut warnings)?;
    let nearest = chain.first().cloned();

    let mut merged = serde_json::Value::Object(serde_json::Map::new());

    if let Some(user_path) = user_config_path()
        && user_path.is_file()
    {
        let user_value = load_with_extends(&user_path)?;
        deep_merge_value(&mut merged, user_value);
    }

    for path in chain.iter().rev() {
        let value = load_with_extends(path)?;
        deep_merge_value(&mut merged, value);
    }

    let config = value_to_configuration(merged).map_err(|message| {
        vec![ConfigError::type_error(
            nearest.clone().unwrap_or_else(|| start.to_path_buf()),
            None,
            message,
        )]
    })?;

    Ok(LoadedConfig {
        path: nearest,
        config,
        warnings,
    })
}

fn discover_chain(
    start: &Path,
    warnings: &mut Vec<ConfigError>,
) -> Result<Vec<PathBuf>, Vec<ConfigError>> {
    let mut dir = if start.is_file() {
        start
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        start.to_path_buf()
    };

    let mut chain = Vec::new();
    loop {
        let jsonc = dir.join(CONFIG_JSONC);
        let json = dir.join(CONFIG_JSON);
        let chosen = match (jsonc.is_file(), json.is_file()) {
            (true, true) => {
                warnings.push(ConfigError::duplicate(
                    &json,
                    format!("both {CONFIG_JSONC} and {CONFIG_JSON} exist; using {CONFIG_JSONC}"),
                ));
                Some(jsonc)
            }
            (true, false) => Some(jsonc),
            (false, true) => Some(json),
            (false, false) => None,
        };

        let stop = dir.join(WORKSPACE_FILE).is_file();
        if let Some(path) = chosen {
            let (config, _) = parse_file_value(&path)?;
            let is_root = config.root == Some(true);
            chain.push(path);
            if is_root || stop {
                break;
            }
        } else if stop {
            break;
        }

        let Some(parent) = dir.parent() else {
            break;
        };
        if parent == dir {
            break;
        }
        dir = parent.to_path_buf();
    }

    Ok(chain)
}

fn load_with_extends(path: &Path) -> Result<serde_json::Value, Vec<ConfigError>> {
    let (config, mut value) = parse_file_value(path)?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    // Resolve host directories relative to the file declaring them, before merging configs.
    if let Some(hosts) = value
        .get_mut("hosts")
        .and_then(serde_json::Value::as_object_mut)
    {
        for (name, directory) in &config.hosts {
            hosts.insert(
                name.clone(),
                serde_json::Value::String(base_dir.join(directory).to_string_lossy().into_owned()),
            );
        }
    }
    let extends = config.extends.clone();
    if extends.is_empty() {
        return Ok(strip_structural_keys(value));
    }

    let mut merged = serde_json::Value::Object(serde_json::Map::new());
    for entry in extends {
        if entry.starts_with("nieve:") {
            return Err(vec![ConfigError::type_error(
                path,
                None,
                format!("config preset `{entry}` is not implemented yet"),
            )]);
        }
        let ext_path = base_dir.join(&entry);
        if !ext_path.is_file() {
            return Err(vec![ConfigError::io(
                &ext_path,
                format!("extends path does not exist: {entry}"),
            )]);
        }
        let ext_value = load_with_extends(&ext_path)?;
        deep_merge_value(&mut merged, ext_value);
    }

    if let Some(object) = value.as_object_mut() {
        object.remove("extends");
    }
    deep_merge_value(&mut merged, strip_structural_keys(value));
    Ok(merged)
}

fn strip_structural_keys(mut value: serde_json::Value) -> serde_json::Value {
    if let Some(object) = value.as_object_mut() {
        object.remove("$schema");
        object.remove("root");
        object.remove("extends");
    }
    value
}

fn user_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("nieve").join(CONFIG_JSONC));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/nieve").join(CONFIG_JSONC))
}
