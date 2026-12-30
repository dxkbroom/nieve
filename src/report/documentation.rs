use std::io::{self, IsTerminal};

use nieve_analysis::documentation;
pub(crate) use nieve_analysis::documentation::Topic;
use nieve_markdown::{Line, Role};
use owo_colors::Style;
use serde_json::{Value, json};

include!(concat!(env!("OUT_DIR"), "/mdx.rs"));

fn topics() -> impl Iterator<Item = &'static Topic> {
    documentation::TOPICS.iter().chain(MDX_TOPICS)
}

pub(crate) fn find(name: &str) -> Option<&'static Topic> {
    topics().find(|topic| topic.id == name || topic.aliases.contains(&name))
}

#[derive(Clone, Copy, usage_rs::ValueEnum)]
pub(crate) enum Format {
    Terminal,
    Markdown,
    Json,
}

pub(crate) fn list(format: Format) -> Result<(), String> {
    index(format, topics(), None)
}

pub(crate) fn search(format: Format, query: &[String], agent: bool) -> Result<(), String> {
    let words: Vec<_> = query
        .iter()
        .flat_map(|part| part.split_whitespace())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        return Err("search requires at least one word".to_owned());
    }
    let mut matches: Vec<_> = topics()
        .filter_map(|topic| {
            let title =
                format!("{} {} {}", topic.id, topic.title, topic.aliases.join(" ")).to_lowercase();
            let body = format!("{} {}", topic.summary, topic.content(agent)).to_lowercase();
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

pub(crate) fn print(topic: &Topic, format: Format, agent: bool) -> Result<(), String> {
    let markdown = format!(
        "# {}\n\n{}\n\n{}",
        topic.title,
        topic.summary,
        topic.content(agent).trim_start()
    );
    match format {
        Format::Markdown => print!("{markdown}"),
        Format::Terminal => print_terminal(&nieve_markdown::render(&markdown, terminal_width())?),
        Format::Json => println!(
            "{}",
            json!({
                "kind": "page",
                "topic": metadata(topic),
                "markdown": markdown,
                "lines": nieve_markdown::render(&markdown, 88)?,
            })
        ),
    }
    Ok(())
}

fn index<'a>(
    format: Format,
    topics: impl IntoIterator<Item = &'a Topic>,
    query: Option<String>,
) -> Result<(), String> {
    let topics: Vec<_> = topics.into_iter().collect();
    if matches!(format, Format::Json) {
        println!(
            "{}",
            json!({
                "kind": "index", "query": query, "topics": topics.iter().map(|topic| metadata(topic)).collect::<Vec<_>>(),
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

fn metadata(topic: &Topic) -> Value {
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
