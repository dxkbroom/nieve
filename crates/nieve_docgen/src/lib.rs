//! Compile MDX into portable, audience-tagged reference blocks.
//! Each page evaluates against one read-only snapshot of its example package.
mod config;
pub use config::{Item, Navigation, Tree, navigation};
mod queries;
mod reference;
pub use reference::reference;
mod source;

use nieve_session::HostPackageSource;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub id: String,
    pub title: String,
    pub description: String,
    pub aliases: Vec<String>,
}

#[derive(Serialize)]
pub struct Page {
    pub metadata: Metadata,
    pub path: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    Shared,
    Human,
    Agent,
}

#[derive(Serialize)]
pub struct Block {
    #[serde(skip)]
    pub related: Vec<String>,
    #[serde(skip)]
    pub checked: bool,
    #[serde(skip)]
    pub prose: bool,
    pub line: usize,
    pub audience: Audience,
    pub markdown: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewer: Option<Viewer>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Viewer {
    pub title: String,
    pub files: Vec<Source>,
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub height: Option<usize>,
    #[serde(default)]
    pub highlights: Vec<usize>,
    #[serde(default)]
    pub diagnostics: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub name: String,
    pub code: String,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "component", deny_unknown_fields)]
enum Component {
    Signature { value: Declaration },
    CodeView(Viewer),
    Related { topics: Vec<String> },
    File { name: String },
}
#[derive(Deserialize)]
struct Declaration {
    signature: String,
    source: String,
    #[serde(rename = "name")]
    _name: String,
}

fn fence(code: &str) -> String {
    let mut ticks = String::from("```");
    while code.contains(&ticks) {
        ticks.push('`')
    }
    format!("{ticks}nieve\n{}\n{ticks}", code.trim_end())
}

impl Source {
    fn markdown(&self) -> String {
        let mut text = format!("### {}\n\n{}", self.name, fence(&self.code));
        for message in &self.diagnostics {
            text.push_str("\n\n");
            text.push_str(message);
        }
        text
    }
}

impl Component {
    fn render(
        self,
        inline: Option<(usize, String)>,
        path: &str,
    ) -> Result<(String, Option<Viewer>), String> {
        match self {
            Self::Signature { value } => Ok((
                format!("{}\n\n`{}`", fence(&value.signature), value.source),
                None,
            )),
            Self::Related { topics } => Ok((
                format!(
                    "Related: {}",
                    topics
                        .iter()
                        .map(|t| format!("`{t}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None,
            )),
            Self::CodeView(viewer) => {
                if viewer.files.is_empty()
                    || viewer
                        .active
                        .as_ref()
                        .is_some_and(|active| !viewer.files.iter().any(|f| &f.name == active))
                {
                    return Err(
                        "CodeView needs files and an active path present in the project".into(),
                    );
                }
                let text = viewer
                    .files
                    .iter()
                    .map(Source::markdown)
                    .collect::<Vec<_>>()
                    .join("\n\n");
                Ok((text, Some(viewer)))
            }
            Self::File { name } => {
                let (first, code) = inline.ok_or("File needs a Nieve code fence")?;
                let report = queries::check_inline(&code)?;
                let format_issue = |offset, id: &str, message: &str| {
                    let (row, column) = source::position(&code, offset);
                    format!("{path}:{}:{column} `{id}` {message}", first + row - 1)
                };
                if let Some(issue) = report.reported.first() {
                    return Err(format_issue(issue.span.start, issue.code, &issue.message));
                }
                let diagnostics = report
                    .expected
                    .iter()
                    .map(|d| format_issue(d.span.start, d.code, &d.message))
                    .collect();
                Ok((
                    Source {
                        name,
                        code,
                        diagnostics,
                    }
                    .markdown(),
                    None,
                ))
            }
        }
    }
}

/// Resolve imports relative to the supplied package's main module.
pub fn compile(
    path: &str,
    source: &str,
    root: &Path,
    hosts: Vec<HostPackageSource>,
) -> Result<Page, String> {
    let runtime = queries::runtime(root, hosts)?;
    source::compile(path, source, &runtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use indoc::indoc;

    const DOCUMENT: &str = indoc! {r#"
        ---
        id: nv::test
        title: Test
        description: Test scope
        aliases: [test]
        ---
        import { declaration, files } from 'nieve:docs'

        export const sources = files('basic')

        <Human>

        ## Human view

        </Human>

        <Agent>

        Use the agent view.

        </Agent>

        <Signature value={declaration('listener_port')} />

        <CodeView files={sources} title="Example" active="src/main.nv" highlights={[1,3]} />

        <Related topics={sources.map(file => file.name)} />

        <File name="test.nv">

        ```nieve
        #[diagnostic::expect(nv::semantic::unknown_function)]
        fn wrong() -> Unit { missing(); }
        ```

        </File>
    "#};

    #[test]
    fn evaluates_typed_blocks_and_reports_source_locations() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/packages/basic");
        let runtime = queries::runtime(&root, vec![]).unwrap();
        let page = source::compile("test.mdx", DOCUMENT, &runtime).unwrap();
        assert!(page.blocks[0].audience == Audience::Human);
        assert!(page.blocks[1].audience == Audience::Agent);
        assert!(page.blocks[2].markdown.contains("fn listener_port()"));
        assert_eq!(page.blocks[3].viewer.as_ref().unwrap().highlights, [1, 3]);
        assert!(page.blocks[4].markdown.contains("copo.nv"));
        assert!(
            page.blocks[5].markdown.contains("test.mdx:33:22"),
            "{}",
            page.blocks[5].markdown
        );
        for (text, expected) in [
            (
                DOCUMENT.replace("missing();", ""),
                "nv::annotation::unmet_expectation",
            ),
            (
                DOCUMENT.replace("missing();", "missing(); other();"),
                "nv::semantic::unknown_function",
            ),
            (
                DOCUMENT.replace("<File ", r#"<File expect="unused" "#),
                "unknown field `expect`",
            ),
        ] {
            let error = source::compile("test.mdx", &text, &runtime).err().unwrap();
            assert!(error.contains(expected), "{error}");
        }
        let bad = DOCUMENT.replace("listener_port", "unknown_name");
        let error = source::compile("test.mdx", &bad, &runtime).err().unwrap();
        assert!(error.starts_with("test.mdx:23:19:"), "{error}");
    }
}
