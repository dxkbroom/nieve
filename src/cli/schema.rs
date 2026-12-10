mod config;

/// Print generated JSON Schemas for tooling configuration
#[derive(usage_rs::Args)]
#[usage(example("nieve schema config", help = "Print the JSON Schema for nieve.jsonc"))]
pub(super) struct Schema {
    #[usage(subcommand)]
    command: Commands,
}

#[derive(usage_rs::Subcommands)]
enum Commands {
    Config(config::Config),
}

impl Schema {
    pub(super) fn run(self) -> Result<(), String> {
        match self.command {
            Commands::Config(command) => command.run(),
        }
    }
}
