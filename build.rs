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
    let source = PathBuf::from("docs/mdx");
    let sys = PathBuf::from("src/cli/run/sys");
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
    fs::write(out.join("mdx.rs"), code)?;
    fs::write(out.join("mdx.json"), serde_json::to_vec(&pages)?)?;
    Ok(())
}
