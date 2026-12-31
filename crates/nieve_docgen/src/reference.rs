use crate::{Audience, Page, compile};
use nieve_session::{HostPackageSource, Session};
use std::{collections::BTreeSet, fs, path::Path};

impl Page {
    pub fn markdown(&self, audience: Audience) -> String {
        self.blocks
            .iter()
            .filter(|block| block.audience == Audience::Shared || block.audience == audience)
            .map(|block| block.markdown.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// Compile a copo's authored reference. A sibling example copo can supply a page's query scope.
pub fn reference(root: &Path) -> Result<Vec<Page>, String> {
    let mut session = Session::new();
    let package = session.load_package(root).map_err(|e| e.to_string())?;
    let owner = session.copo_name(package);
    let prefix = format!("{owner}::");
    let hosts = HostPackageSource::read_configured(root)?;
    let dir = root.join("docs/reference");
    let mut paths = fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    paths.sort();
    let mut names = BTreeSet::new();
    let mut pages = Vec::new();
    for path in paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mdx"))
    {
        let example = path.with_extension("");
        let scope = if example.join("copo.nv").is_file() {
            &example
        } else {
            root
        };
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let page = compile(
            &path.file_name().unwrap().to_string_lossy(),
            &text.replace("\r\n", "\n"),
            scope,
            hosts.clone(),
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;
        let meta = &page.metadata;
        if !meta
            .id
            .strip_prefix(&prefix)
            .is_some_and(|s| s.split("::").all(|part| !part.trim().is_empty()))
            || meta.title.trim().is_empty()
            || meta.description.trim().is_empty()
        {
            return Err(format!(
                "{}: expected a {prefix} topic ID, title and description",
                path.display()
            ));
        }
        for name in std::iter::once(&meta.id).chain(&meta.aliases) {
            if name.trim().is_empty()
                || (name.contains("::") && !name.starts_with(&prefix))
                || !names.insert(name.clone())
            {
                return Err(format!(
                    "{}: invalid or duplicate topic {name}",
                    path.display()
                ));
            }
        }
        pages.push(page);
    }
    Ok(pages)
}
