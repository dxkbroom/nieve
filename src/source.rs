use std::path::Path;

pub(crate) fn parse_file(path: &Path) -> Result<(String, nieve_frontend::ParsedSource), String> {
    let source =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let parsed =
        nieve_frontend::parse(&source).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok((source, parsed))
}
