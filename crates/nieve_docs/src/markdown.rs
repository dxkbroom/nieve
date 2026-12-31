//! The hover build and copo reader must discover the same plain Markdown pages.
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub id: String,
    pub title: String,
    pub description: String,
    pub aliases: Vec<String>,
}

pub fn sources(root: &Path) -> io::Result<Vec<PathBuf>> {
    fn visit(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() && !path.join("copo.nv").is_file() {
                visit(&path, files)?;
            } else if kind.is_file()
                && entry.file_name() != "README.md"
                && matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("md" | "mdx")
                )
            {
                files.push(path);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    visit(root, &mut files)?;
    files.sort();
    Ok(files)
}

/// The caller normalizes CRLF before parsing. The body borrows the source so
/// its first line can also be used in coverage reports.
pub fn parse(text: &str) -> Result<(Metadata, &str), String> {
    let (header, body) = text
        .trim_start_matches('\u{feff}')
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
        .ok_or("missing frontmatter")?;
    let metadata = serde_yaml_ng::from_str(header).map_err(|e| e.to_string())?;
    Ok((metadata, body))
}
