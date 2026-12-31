use std::{
    collections::BTreeSet,
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Parser, Tag, TagEnd};
#[path = "src/markdown.rs"]
mod markdown;

fn main() {
    let root = Path::new("../../copos/nv/docs/reference");
    // Editing a checked library example should not rebuild the syntax and analysis crates.
    let syntax = root.join("syntax");
    println!("cargo:rerun-if-changed={}", syntax.display());
    let files = markdown::sources(&syntax).expect("read syntax reference directory");
    let mut names = BTreeSet::new();
    let mut output = String::from("pub const TOPICS: &[Topic] = &[\n");
    for file in files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
    {
        let source = fs::read_to_string(&file).expect("read reference page");
        let source = source.replace("\r\n", "\n");
        let (metadata, markdown) =
            markdown::parse(&source).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let id = &metadata.id;
        assert!(
            id.starts_with("nv::") && names.insert(id.clone()),
            "invalid or duplicate topic ID {id}"
        );
        assert!(
            !metadata.title.trim().is_empty() && !metadata.description.trim().is_empty(),
            "empty title or description for {id}"
        );
        for alias in &metadata.aliases {
            assert!(
                !alias.is_empty() && names.insert(alias.clone()),
                "invalid or duplicate topic alias {alias}"
            );
        }
        let example = example(markdown).unwrap_or_default();
        assert!(
            id != "nv::syntax::function" || !example.is_empty(),
            "function reference needs a Nieve code block under Example"
        );
        writeln!(output, "Topic {{ id: {id:?}, aliases: &{:?}, title: {:?}, summary: {:?}, markdown: {markdown:?}, example: {example:?}, path: {:?}, agent: None }},",
            metadata.aliases, metadata.title, metadata.description, file.strip_prefix(root).unwrap().to_str().unwrap()).unwrap();
    }
    assert!(
        names.contains("nv::syntax::function"),
        "missing function hover"
    );
    output.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("reference.rs"),
        output,
    )
    .unwrap();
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
