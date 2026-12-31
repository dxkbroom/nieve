use crate::{Audience, Block, Metadata, Page, compile};
use nieve_docs::markdown;
use nieve_session::{HostPackageSource, Session};
use std::{collections::BTreeSet, fs, path::Path};

impl Page {
    fn shared(path: String, metadata: Metadata, markdown: String, line: usize) -> Self {
        Self {
            path,
            metadata,
            blocks: vec![Block {
                related: vec![],
                checked: false,
                prose: true,
                line,
                audience: Audience::Shared,
                markdown,
                viewer: None,
            }],
        }
    }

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
    let paths = markdown::sources(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names = BTreeSet::new();
    let mut pages = Vec::new();
    for path in paths {
        let relative = path
            .strip_prefix(&dir)
            .unwrap()
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .replace("\r\n", "\n");
        let page = if path.extension().is_some_and(|e| e == "md") {
            let (meta, body) =
                markdown::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            let line = 1 + text[..text.len() - body.len()].matches('\n').count();
            Page::shared(relative, meta, body.to_owned(), line)
        } else {
            let example = path.with_extension("");
            let scope = if example.join("copo.nv").is_file() {
                &example
            } else {
                root
            };
            compile(&relative, &text, scope, hosts.clone())
                .map_err(|e| format!("{}: {e}", path.display()))?
        };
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
            if name.trim().is_empty() || !names.insert(name.clone()) {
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
