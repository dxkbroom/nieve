use nieve_docgen::{Audience, Page};
use std::borrow::Cow;
use std::io::{self, IsTerminal};

use nieve_analysis::documentation;
pub(crate) use nieve_analysis::documentation::Topic;
use nieve_markdown::{Line, Role};
use owo_colors::Style;
use serde_json::{Value, json};

include!(concat!(env!("OUT_DIR"), "/mdx.rs"));

struct Entry<'a> {
    id: &'a str,
    title: &'a str,
    summary: &'a str,
    aliases: Vec<&'a str>,
    path: &'a str,
    markdown: Cow<'a, str>,
}

fn topics(local: Option<&[Page]>, agent: bool) -> Vec<Entry<'_>> {
    if let Some(pages) = local {
        let audience = if agent {
            Audience::Agent
        } else {
            Audience::Human
        };
        return pages
            .iter()
            .map(|page| Entry {
                id: &page.metadata.id,
                title: &page.metadata.title,
                summary: &page.metadata.description,
                aliases: page.metadata.aliases.iter().map(String::as_str).collect(),
                path: &page.path,
                markdown: page.markdown(audience).into(),
            })
            .collect();
    }
    documentation::TOPICS
        .iter()
        .chain(MDX_TOPICS)
        .map(|topic| Entry {
            id: topic.id,
            title: topic.title,
            summary: topic.summary,
            aliases: topic.aliases.to_vec(),
            path: topic.path,
            markdown: topic.content(agent).into(),
        })
        .collect()
}

#[derive(Clone, Copy, usage_rs::ValueEnum)]
pub(crate) enum Format {
    Terminal,
    Markdown,
    Json,
}

pub(crate) fn list(format: Format, local: Option<&[Page]>) -> Result<(), String> {
    index(format, topics(local, false), None)
}

pub(crate) fn search(
    format: Format,
    query: &[String],
    agent: bool,
    local: Option<&[Page]>,
) -> Result<(), String> {
    let words: Vec<_> = query
        .iter()
        .flat_map(|part| part.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        return Err("search requires at least one word".to_owned());
    }
    let mut matches: Vec<_> = topics(local, agent)
        .into_iter()
        .filter_map(|topic| {
            let title =
                format!("{} {} {}", topic.id, topic.title, topic.aliases.join(" ")).to_lowercase();
            let body = format!("{} {}", topic.summary, topic.markdown).to_lowercase();
            words
                .iter()
                .all(|word| title.contains(word) || body.contains(word))
                .then(|| {
                    let relevance = words.iter().filter(|word| title.contains(*word)).count();
                    (std::cmp::Reverse(relevance), topic)
                })
        })
        .collect();
    matches.sort_by_key(|(relevance, topic)| (*relevance, topic.id));
    index(
        format,
        matches.into_iter().map(|(_, topic)| topic),
        Some(query.join(" ")),
    )
}

pub(crate) fn print(
    name: &str,
    format: Format,
    agent: bool,
    local: Option<&[Page]>,
) -> Result<(), String> {
    let topic = topics(local, agent)
        .into_iter()
        .find(|topic| topic.id == name || topic.aliases.contains(&name))
        .ok_or_else(|| format!("unknown reference topic {name}"))?;
    let markdown = format!(
        "# {}\n\n{}\n\n{}",
        topic.title,
        topic.summary,
        topic.markdown.trim_start()
    );
    match format {
        Format::Markdown => print!("{markdown}"),
        Format::Terminal => print_terminal(&nieve_markdown::render(&markdown, terminal_width())?),
        Format::Json => println!(
            "{}",
            json!({
                "kind": "page",
                "topic": metadata(&topic),
                "markdown": markdown,
                "lines": nieve_markdown::render(&markdown, 88)?,
            })
        ),
    }
    Ok(())
}

fn index<'a>(
    format: Format,
    topics: impl IntoIterator<Item = Entry<'a>>,
    query: Option<String>,
) -> Result<(), String> {
    let topics: Vec<_> = topics.into_iter().collect();
    if matches!(format, Format::Json) {
        println!(
            "{}",
            json!({
                "kind": "index", "query": query, "topics": topics.iter().map(metadata).collect::<Vec<_>>(),
            })
        );
        return Ok(());
    }

    let title = if query.is_some() {
        "Search results"
    } else {
        "Nieve reference"
    };
    let mut markdown = format!("# {title}\n\n");
    if topics.is_empty() {
        markdown.push_str("No topics matched.\n");
    }
    for topic in topics {
        use std::fmt::Write;
        writeln!(markdown, "- `{}` — {}", topic.id, topic.title).unwrap();
    }
    match format {
        Format::Markdown => print!("{markdown}"),
        Format::Terminal => print_terminal(&nieve_markdown::render(&markdown, terminal_width())?),
        Format::Json => unreachable!(),
    }
    Ok(())
}

fn metadata(topic: &Entry<'_>) -> Value {
    json!({"id": topic.id, "title": topic.title, "description": topic.summary, "aliases": topic.aliases, "path": topic.path})
}

fn terminal_width() -> usize {
    terminal_size::terminal_size_of(io::stdout()).map_or(88, |(terminal_size::Width(width), _)| {
        usize::from(width).clamp(30, 116)
    })
}

fn print_terminal(lines: &[Line]) {
    let color = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    for line in lines {
        if !color {
            println!("{}", line.text);
            continue;
        }
        let mut cursor = 0;
        for span in &line.spans {
            print!(
                "{}{}",
                &line.text[cursor..span.start],
                style(span.role).style(&line.text[span.start..span.end])
            );
            cursor = span.end;
        }
        println!("{}", &line.text[cursor..]);
    }
}

fn style(role: Role) -> Style {
    match role {
        Role::Heading => Style::new().bold().bright_cyan(),
        Role::Strong => Style::new().bold(),
        Role::Emphasis => Style::new().italic(),
        Role::Strike => Style::new().strikethrough(),
        Role::Link => Style::new().blue().underline(),
        Role::Guide | Role::Comment | Role::LineNumber => Style::new().dimmed(),
        Role::Callout => Style::new().bold().cyan(),
        Role::CodeTitle => Style::new().bold().blue(),
        Role::Code => Style::new().bright_white(),
        Role::InlineCode => Style::new().bold().yellow(),
        Role::Keyword => Style::new().magenta(),
        Role::Number => Style::new().yellow(),
        Role::String => Style::new().green(),
        Role::Type => Style::new().cyan(),
        Role::Function => Style::new().blue(),
        Role::Parameter => Style::new().green(),
    }
}

pub(crate) fn coverage(format: Format) -> Result<(), String> {
    use std::fmt::Write;
    let data = include_str!(concat!(env!("OUT_DIR"), "/coverage.json"));
    if matches!(format, Format::Json) {
        println!("{data}");
        return Ok(());
    }
    let report: Value = serde_json::from_str(data).map_err(|e| e.to_string())?;
    let mut markdown = format!(
        "# Reference coverage\n\n{} topics. {} public function and inherent method families in nv. {} checked example blocks.\n",
        report["topics"], report["callable_families"], report["checked_examples"]
    );
    for (key, title) in [
        ("unresolved", "Unresolved Related topics"),
        ("unchecked", "Nieve fences outside checked components"),
        ("missing", "Callable families without a dedicated topic"),
    ] {
        let entries = report[key].as_array().unwrap();
        writeln!(markdown, "\n## {title} ({})\n", entries.len()).unwrap();
        for entry in entries {
            writeln!(markdown, "- `{}`", entry.as_str().unwrap()).unwrap();
        }
    }
    output(format, &markdown, &report)
}

pub(crate) fn output(format: Format, markdown: &str, data: &Value) -> Result<(), String> {
    match format {
        Format::Terminal => print_terminal(&nieve_markdown::render(markdown, terminal_width())?),
        Format::Markdown => print!("{markdown}"),
        Format::Json => println!("{data}"),
    }
    Ok(())
}

pub(crate) fn navigation(nav: &nieve_docgen::Navigation, format: Format) -> Result<(), String> {
    use nieve_docgen::Item;
    use std::fmt::Write;
    fn list_items(out: &mut String, items: &[Item], depth: usize) {
        let indent = "    ".repeat(depth);
        for item in items {
            match item {
                Item::Group { title, items, .. } => {
                    writeln!(out, "{indent}- **{title}**").unwrap();
                    list_items(out, items, depth + 1);
                }
                Item::Reference { id, label } => {
                    writeln!(out, "{indent}- {} — `{id}`", label.as_deref().unwrap_or(id)).unwrap()
                }
                Item::Rest => unreachable!("rest expanded during navigation compilation"),
            }
        }
    }
    if matches!(format, Format::Json) {
        println!("{}", json!(nav));
        return Ok(());
    }
    let mut markdown = String::new();
    for tree in &nav.trees {
        writeln!(markdown, "# {}\n", tree.title).unwrap();
        list_items(&mut markdown, &tree.items, 0);
        markdown.push('\n');
    }
    if matches!(format, Format::Markdown) {
        print!("{markdown}");
    } else {
        print_terminal(&nieve_markdown::render(&markdown, terminal_width())?);
    }
    Ok(())
}
