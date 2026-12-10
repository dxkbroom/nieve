/// Print the JSON Schema for `nieve.jsonc` / `nieve.json`
#[derive(usage_rs::Args)]
#[usage(example(
    "nieve schema config",
    help = "Write the schema that editors resolve from $schema"
))]
pub(super) struct Config {}

impl Config {
    pub(super) fn run(self) -> Result<(), String> {
        let schema = nieve_config::config_schema();
        println!(
            "{}",
            serde_json::to_string_pretty(&schema).map_err(|error| error.to_string())?
        );
        Ok(())
    }
}
