mod table;

use pulldown_cmark::{BlockQuoteKind, Event, Options, Parser, Tag, TagEnd};

use crate::{Line, Role, code};
use table::Table;

/// Format shared reference Markdown for a viewer with a fixed display width.
pub fn render(markdown: &str, width: usize) -> Result<Vec<Line>, String> {
    let options = Options::ENABLE_GFM
        | Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_TASKLISTS;
    let mut renderer = Renderer {
        width: width.max(20),
        ..Renderer::default()
    };
    for event in Parser::new_ext(markdown, options) {
        renderer.event(event)?;
    }
    renderer.flush();
    while renderer
        .lines
        .last()
        .is_some_and(|line| line.text.is_empty())
    {
        renderer.lines.pop();
    }
    Ok(renderer.lines)
}

#[derive(Default)]
struct Renderer {
    width: usize,
    lines: Vec<Line>,
    inline: Line,
    styles: Vec<(Role, Option<String>)>,
    code: Option<(String, String)>,
    table: Option<Table>,
    quotes: usize,
    lists: Vec<Option<u64>>,
    marker: Option<String>,
}

impl Renderer {
    fn event(&mut self, event: Event<'_>) -> Result<(), String> {
        match event {
            Event::Start(tag) => self.start(tag)?,
            Event::End(tag) => self.end(tag)?,
            Event::Text(text) => {
                if let Some((_, code)) = &mut self.code {
                    code.push_str(&text);
                } else {
                    self.text(&text, None);
                }
            }
            Event::Code(text) => self.text(&text, Some(Role::InlineCode)),
            Event::SoftBreak => self.text(" ", None),
            Event::HardBreak => self.flush(),
            Event::Rule => {
                self.flush();
                self.lines
                    .push(Line::styled("────────────────────", Role::Guide));
                self.blank();
            }
            Event::Html(_) | Event::InlineHtml(_) => {
                return Err(
                    "raw HTML and MDX components are not supported in shared reference pages"
                        .into(),
                );
            }
            Event::FootnoteReference(_) | Event::TaskListMarker(_) => {
                return Err(
                    "footnotes and task lists are not supported in shared reference pages".into(),
                );
            }
            _ => {}
        }
        Ok(())
    }

    fn start(&mut self, tag: Tag<'_>) -> Result<(), String> {
        match tag {
            Tag::Heading { .. } => self.styles.push((Role::Heading, None)),
            Tag::Strong => self.styles.push((Role::Strong, None)),
            Tag::Emphasis => self.styles.push((Role::Emphasis, None)),
            Tag::Strikethrough => self.styles.push((Role::Strike, None)),
            Tag::Link { dest_url, .. } => {
                self.styles.push((Role::Link, Some(dest_url.into_string())))
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let info = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => info.into_string(),
                    pulldown_cmark::CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((info, String::new()));
            }
            Tag::BlockQuote(kind) => {
                self.flush();
                self.begin_quote(kind);
            }
            Tag::List(start) => {
                self.flush();
                self.lists.push(start);
            }
            Tag::Item => {
                self.flush();
                self.marker = Some(if let Some(Some(next)) = self.lists.last_mut() {
                    let marker = format!("{next}. ");
                    *next = next.saturating_add(1);
                    marker
                } else {
                    "• ".into()
                });
            }
            Tag::Table(alignment) => self.table = Some(Table::new(alignment)),
            Tag::Image { .. } | Tag::FootnoteDefinition(_) => {
                return Err(
                    "images and footnotes are not supported in shared reference pages".into(),
                );
            }
            _ => {}
        }
        Ok(())
    }

    fn end(&mut self, tag: TagEnd) -> Result<(), String> {
        match tag {
            TagEnd::Heading(_) => {
                self.flush();
                self.styles.pop();
                self.blank();
            }
            TagEnd::Paragraph => {
                self.flush();
                if self.lists.is_empty() {
                    self.blank();
                }
            }
            TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link => {
                self.styles.pop();
            }
            TagEnd::CodeBlock => {
                let (info, source) = self.code.take().expect("matching code block start");
                for line in code::format(&info, &source)? {
                    let mut prefixed = Line::styled(&self.prefix(), Role::Guide);
                    prefixed.append(line);
                    self.lines.push(prefixed);
                }
                self.blank();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                if self.lines.last().is_some_and(|line| line.text.is_empty()) {
                    self.lines.pop();
                }
                self.quotes -= 1;
                let prefix = self.prefix();
                self.lines
                    .push(Line::styled(&format!("{prefix}  ╰─"), Role::Guide));
                self.blank();
            }
            TagEnd::Item => {
                self.flush();
                self.marker = None;
            }
            TagEnd::List(_) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.blank();
                }
            }
            TagEnd::TableCell => self
                .table
                .as_mut()
                .unwrap()
                .cell(std::mem::take(&mut self.inline)),
            TagEnd::TableHead | TagEnd::TableRow => self.table.as_mut().unwrap().end_row(),
            TagEnd::Table => {
                self.lines
                    .extend(self.table.take().unwrap().format(self.width));
                self.blank();
            }
            _ => {}
        }
        Ok(())
    }

    fn begin_quote(&mut self, kind: Option<BlockQuoteKind>) {
        let label = match kind {
            Some(BlockQuoteKind::Note) => "Note",
            Some(BlockQuoteKind::Tip) => "Tip",
            Some(BlockQuoteKind::Important) => "Important",
            Some(BlockQuoteKind::Warning) => "Warning",
            Some(BlockQuoteKind::Caution) => "Caution",
            None => "Quote",
        };
        let prefix = self.prefix();
        self.lines.push(Line::styled(
            &format!("{prefix}  ╭─ {label}"),
            Role::Callout,
        ));
        self.quotes += 1;
    }

    fn text(&mut self, text: &str, role: Option<Role>) {
        let link = self
            .styles
            .iter()
            .rev()
            .find_map(|(_, link)| link.as_deref());
        let role = role.or(self.styles.last().map(|(role, _)| *role));
        self.inline.push(text, role, link);
    }

    fn prefix(&mut self) -> String {
        let mut prefix = "  │ ".repeat(self.quotes);
        if let Some(marker) = self.marker.take() {
            prefix.push_str(&"  ".repeat(self.lists.len().saturating_sub(1)));
            prefix.push_str(&marker);
        } else {
            prefix.push_str(&"  ".repeat(self.lists.len()));
        }
        prefix
    }

    fn flush(&mut self) {
        if self.inline.text.is_empty() {
            return;
        }
        let first = self.prefix();
        let rest = self.prefix();
        let usable = self
            .width
            .saturating_sub(first.chars().count().max(rest.chars().count()));
        let inline = std::mem::take(&mut self.inline);
        for (index, line) in inline.wrapped(usable).into_iter().enumerate() {
            let mut prefixed = Line::styled(if index == 0 { &first } else { &rest }, Role::Guide);
            prefixed.append(line);
            self.lines.push(prefixed);
        }
    }

    fn blank(&mut self) {
        if self.lines.last().is_some_and(|line| !line.text.is_empty()) {
            self.lines.push(Line::default());
        }
    }
}
