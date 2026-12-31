//! MDX needs analysis, which itself uses the Markdown reference for hovers.
//! Compile the additional pages here, above both crates in the dependency graph.
use nieve_docgen::{Audience, Page};
use nieve_session::HostPackageSource;
use std::{env, fmt::Write, fs, path::PathBuf};

fn render(page: &Page, audience: Audience) -> String {
    page.blocks
        .iter()
        .filter(|block| block.audience == Audience::Shared || block.audience == audience)
        .map(|block| block.markdown.as_str())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let source = PathBuf::from("copos/nv/docs/reference");
    let sys = PathBuf::from("copos/sys");
    for dir in [&source, &sys] {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    let mut paths = fs::read_dir(source)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();
    let mut pages = Vec::new();
    let mut names = nieve_docs::TOPIC_NAMES.to_vec();
    let mut code = String::from("const MDX_TOPICS: &[Topic] = &[\n");
    for path in paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mdx"))
    {
        let text = fs::read_to_string(path)?.replace("\r\n", "\n");
        pages.push(nieve_docgen::compile(
            &path.file_name().unwrap().to_string_lossy(),
            &text,
            &path.with_extension(""),
            vec![HostPackageSource::read_directory(&sys.canonicalize()?)?],
        )?);
    }
    for page in &pages {
        let meta = &page.metadata;
        assert!(
            meta.id.starts_with("nv::")
                && !meta.title.trim().is_empty()
                && !meta.description.trim().is_empty(),
            "invalid metadata in {}",
            page.path
        );
        for name in std::iter::once(&meta.id).chain(&meta.aliases) {
            assert!(
                !matches!(name.as_str(), "" | "list" | "search" | "show")
                    && !names.contains(&name.as_str()),
                "invalid or duplicate topic {name} in {}",
                page.path
            );
            names.push(name);
        }
        writeln!(
            code,
            "Topic {{ id: {:?}, aliases: &{:?}, title: {:?}, summary: {:?}, markdown: {:?}, agent: Some({:?}), example: \"\", path: {:?} }},",
            meta.id,
            meta.aliases,
            meta.title,
            meta.description,
            render(page, Audience::Human),
            render(page, Audience::Agent),
            format!("std/{}", page.path)
        )?;
    }
    writeln!(code, "];\npub const TOPIC_NAMES: &[&str] = &{names:?};")?;
    let report = coverage(&pages, &names)?;
    fs::write(out.join("coverage.json"), serde_json::to_vec(&report)?)?;
    fs::write(out.join("mdx.rs"), code)?;
    fs::write(out.join("mdx.json"), serde_json::to_vec(&pages)?)?;
    Ok(())
}

// Count callable families once per qualified name, regardless of overloads or aliases.
fn coverage(pages: &[Page], names: &[&str]) -> Result<serde_json::Value, String> {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
    use std::collections::BTreeSet;
    let mut families = BTreeSet::new();
    for &(module, source) in nieve_core_lib::SOURCES {
        let ast = nieve_syntax::parse(source)?.ast(source);
        let mut collect = |prefix: &str, functions: &[nieve_syntax::ast::Function]| {
            for function in functions.iter().filter(|f| f.public) {
                if let Some(name) = &function.name {
                    families.insert(format!("nv::{module}::{prefix}{}", name.text));
                }
            }
        };
        collect("", &ast.functions);
        for implementation in &ast.inherent_impls {
            if let Some((ty, _)) = implementation.target.named() {
                collect(&format!("{}::", ty.text), &implementation.functions);
            }
        }
    }
    let mut unchecked = Vec::new();
    let mut inspect = |path: &str, markdown: &str, line: usize| {
        for (event, range) in Parser::new(markdown).into_offset_iter() {
            if let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang))) = event
                && lang.split_whitespace().next() == Some("nieve")
            {
                unchecked.push(format!(
                    "{path}:{}",
                    line + markdown[..range.start].matches('\n').count()
                ));
            }
        }
    };
    let mut ids = BTreeSet::new();
    for topic in nieve_docs::TOPICS {
        ids.insert(topic.id);
        let source = fs::read_to_string(PathBuf::from("docs/reference").join(topic.path))
            .map_err(|e| e.to_string())?;
        inspect(topic.path, &source, 1);
    }
    let mut unresolved = Vec::new();
    let mut checked = 0;
    for page in pages {
        ids.insert(&page.metadata.id);
        for block in &page.blocks {
            if block.prose {
                inspect(&page.path, &block.markdown, block.line);
            }
            checked += usize::from(block.checked);
            for name in &block.related {
                if !names.contains(&name.as_str()) {
                    unresolved.push(format!("{}:{} → {name}", page.path, block.line));
                }
            }
        }
    }
    Ok(serde_json::json!({
        "kind":"coverage", "topics":ids.len(), "callable_families":families.len(),
        "missing":families.iter().filter(|name| !ids.contains(name.as_str())).collect::<Vec<_>>(),
        "checked_examples":checked, "unchecked":unchecked, "unresolved":unresolved
    }))
}
