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
        pages.push(page);
    }
    if session.is_bundled_copo(package) {
        pages.push(diagnostics());
    }
    let mut names = BTreeSet::new();
    for page in &pages {
        let path = dir.join(&page.path);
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
    }
    Ok(pages)
}

/// Publish exactly the codes, default levels and documentation compiled into this checker.
fn diagnostics() -> Page {
    use nieve_analysis::{Code, Level};
    use std::fmt::Write;
    let mut body = String::from(
        "The checker reports each problem under a code `nv::<domain>::<name>`. The bundled \
         module `nv::lang::diagnostics::<domain>` declares each code and its default level.\n\n\
         A code at level `error` reports a language error. The other levels are lints that \
         `lint::allow`, `lint::warn` and `lint::deny` can change.\n",
    );
    let mut domain = "";
    for &code in Code::ALL {
        if domain != code.domain() {
            domain = code.domain();
            writeln!(body, "\n## `nv::{domain}`\n").unwrap();
        }
        let level = match code.level() {
            Level::Allow => "allow",
            Level::Warn => "warn",
            Level::Deny => "deny",
            Level::Error => "error",
        };
        let description = code
            .documentation()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(body, "- `{}` ({level}): {description}", code.as_str()).unwrap();
    }
    Page::shared(
        "diagnostics.md".into(),
        Metadata {
            id: "nv::diagnostics".into(),
            aliases: vec!["diagnostics".into(), "diagnostic codes".into()],
            title: "Diagnostic codes".into(),
            description: "Every code the checker reports, with its default level.".into(),
        },
        body,
        1,
    )
}

#[test]
fn diagnostics_reference_lists_every_declared_code_once() {
    let page = diagnostics();
    let body = page.markdown(Audience::Human);
    let mut entries = body.lines().filter(|s| s.starts_with("- `nv::"));
    for &code in nieve_analysis::Code::ALL {
        assert!(
            entries
                .next()
                .unwrap()
                .starts_with(&format!("- `{}` (", code.as_str()))
        );
    }
    assert_eq!(entries.next(), None);
}
