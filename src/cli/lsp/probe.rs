use std::path::PathBuf;

#[derive(usage_rs::Args)]
pub(super) struct Probe {
    /// Nieve source file to open from disk
    file: PathBuf,
    /// 1-based line and column in LINE:COLUMN form
    position: String,
}

impl Probe {
    pub(super) fn run(self, method: nieve_lsp::Query) -> Result<(), String> {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let response = nieve_lsp::query(&executable, method, &self.file, &self.position)
            .map_err(|error| format!("{}: {error}", self.file.display()))?;
        let output = serde_json::to_string_pretty(&response).map_err(|error| error.to_string())?;
        println!("{output}");
        Ok(())
    }
}
