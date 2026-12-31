//! MDX needs analysis, which itself uses the Markdown reference for hovers.
//! Compile the combined CLI and website catalog here, above both crates.
use nieve_docgen::{Audience, Page};

use std::{env, fmt::Write, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=copos");
    let nv = std::path::Path::new("copos/nv");
    let cli = std::path::Path::new("copos/cli");
    let mut pages = nieve_docgen::reference(nv)?;
    let mut navigation = nieve_docgen::navigation(nv, &pages)?;
    let cli_pages = nieve_docgen::reference(cli)?;
    for tree in nieve_docgen::navigation(cli, &cli_pages)?.trees {
        if let Some(existing) = navigation.trees.iter_mut().find(|t| t.id == tree.id) {
            existing.items.extend(tree.items);
        } else {
            navigation.trees.push(tree);
        }
    }
    pages.extend(cli_pages);
    fs::write(
        out.join("navigation.json"),
        serde_json::to_vec(&navigation)?,
    )?;
    let mut names = Vec::new();
    let mut code = String::from("const TOPICS: &[Topic] = &[\n");
    for page in &pages {
        let meta = &page.metadata;
        for name in std::iter::once(&meta.id).chain(&meta.aliases) {
            assert!(
                !names.contains(&name.as_str()),
                "invalid or duplicate topic {name} in {}",
                page.path
            );
            names.push(name);
        }
        let markdown = page.markdown(Audience::Human);
        let agent = page.markdown(Audience::Agent);
        let agent = (agent != markdown).then_some(agent);
        writeln!(
            code,
            "Topic {{ id: {:?}, aliases: &{:?}, title: {:?}, summary: {:?}, markdown: {markdown:?}, agent: {agent:?}, example: \"\", path: {:?} }},",
            meta.id,
            meta.aliases,
            meta.title,
            meta.description,
            bundled_path(page),
        )?;
    }
    writeln!(code, "];\npub const TOPIC_NAMES: &[&str] = &{names:?};")?;
    let report = coverage(&pages, &names)?;
    fs::write(out.join("coverage.json"), serde_json::to_vec(&report)?)?;
    fs::write(out.join("reference.rs"), code)?;
    fs::write(out.join("reference.json"), serde_json::to_vec(&pages)?)?;
    Ok(())
}

// Keep the relative layout intact so offline readers can follow cross-copo links.
fn bundled_path(page: &Page) -> String {
    let (owner, _) = page.metadata.id.split_once("::").unwrap();
    format!("copos/{owner}/docs/reference/{}", page.path)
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
    let mut unresolved = Vec::new();
    let mut checked = 0;
    for page in pages {
        let location = bundled_path(page);
        ids.insert(page.metadata.id.as_str());
        for block in &page.blocks {
            if block.prose {
                inspect(&location, &block.markdown, block.line);
            }
            checked += usize::from(block.checked);
            for name in &block.related {
                if !names.contains(&name.as_str()) {
                    unresolved.push(format!("{location}:{} → {name}", block.line));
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
