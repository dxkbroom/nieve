use std::{
    collections::BTreeSet,
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frontmatter {
    id: String,
    aliases: Vec<String>,
    title: String,
    description: String,
}

fn main() {
    let root = Path::new("../../docs/reference");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    markdown_files(root, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "reference catalog contains no Markdown files"
    );
    let mut names = BTreeSet::new();
    let mut accepted = Vec::new();
    let mut output = String::from("pub const TOPICS: &[Topic] = &[\n");
    for file in files {
        let source = fs::read_to_string(&file).expect("read reference page");
        let source = source.replace("\r\n", "\n");
        let (metadata, markdown) = source
            .strip_prefix("---\n")
            .and_then(|source| source.split_once("\n---\n"))
            .unwrap_or_else(|| panic!("missing frontmatter in {}", file.display()));
        let metadata: Frontmatter = serde_yaml_ng::from_str(metadata)
            .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let id = &metadata.id;
        assert!(
            id.starts_with("nv::") && names.insert(id.clone()),
            "invalid or duplicate topic ID {id}"
        );
        assert!(
            !metadata.title.trim().is_empty() && !metadata.description.trim().is_empty(),
            "empty title or description for {id}"
        );
        accepted.push(id.clone());
        for alias in &metadata.aliases {
            assert!(
                !alias.is_empty()
                    && !matches!(alias.as_str(), "list" | "search" | "show")
                    && names.insert(alias.clone()),
                "invalid or duplicate topic alias {alias}"
            );
            accepted.push(alias.clone());
        }
        let example = example(markdown).unwrap_or_default();
        assert!(
            id != "nv::syntax::function" || !example.is_empty(),
            "function reference needs a Nieve code block under Example"
        );
        writeln!(output, "Topic {{ id: {id:?}, aliases: &{:?}, title: {:?}, summary: {:?}, markdown: {markdown:?}, example: {example:?}, path: {:?}, agent: None }},",
            metadata.aliases, metadata.title, metadata.description, file.strip_prefix(root).unwrap().to_str().unwrap()).unwrap();
    }
    writeln!(
        output,
        "];\npub const TOPIC_NAMES: &[&str] = &{accepted:?};"
    )
    .unwrap();
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reference.rs"),
        output,
    )
    .unwrap();
}

fn markdown_files(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("read reference directory") {
        let entry = entry.expect("read reference directory entry");
        let kind = entry.file_type().expect("read reference entry type");
        if kind.is_dir() {
            markdown_files(&entry.path(), files);
        } else if kind.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "md")
        {
            files.push(entry.path());
        }
    }
}

fn example(markdown: &str) -> Option<String> {
    let mut events = Parser::new(markdown);
    while let Some(event) = events.next() {
        if event
            == Event::Start(Tag::Heading {
                level: HeadingLevel::H2,
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
            })
            && matches!(events.next(), Some(Event::Text(text)) if text.as_ref() == "Example")
        {
            while let Some(event) = events.next() {
                if matches!(event, Event::Start(Tag::Heading { .. })) {
                    break;
                }
                if let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event
                    && info.split_whitespace().next() == Some("nieve")
                {
                    let code = events
                        .by_ref()
                        .take_while(|event| *event != Event::End(TagEnd::CodeBlock))
                        .filter_map(|event| match event {
                            Event::Text(text) => Some(text.into_string()),
                            _ => None,
                        })
                        .collect::<String>();
                    return Some(code.trim_end().to_owned());
                }
            }
        }
    }
    None
}
