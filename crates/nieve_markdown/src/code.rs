use nieve_frontend::{Highlight, HighlightKind};

use crate::{Line, Role};

pub(super) fn format(info: &str, code: &str) -> Result<Vec<Line>, String> {
    let mut parts = info.splitn(2, char::is_whitespace);
    let language = parts.next().unwrap_or_default();
    let title = match parts.next().map(str::trim) {
        Some(meta) if !meta.is_empty() => meta
            .strip_prefix("title=\"")
            .and_then(|title| title.strip_suffix('"'))
            .filter(|title| !title.contains('"'))
            .ok_or("code fences support only title=\"…\"")?,
        _ => language,
    };
    let highlights = if language == "nieve" {
        highlights(code)?
    } else {
        Vec::new()
    };
    let mut output = vec![Line::styled(&format!("  ┌ {title}"), Role::CodeTitle)];
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        let source = line.trim_end_matches('\n');
        let mut rendered = Line::styled("  │ ", Role::Guide);
        let mut consumed = 0;
        for highlight in highlights
            .iter()
            .take_while(|item| item.span.start < offset + source.len())
        {
            let start = highlight.span.start.saturating_sub(offset).max(consumed);
            let end = highlight.span.end.saturating_sub(offset).min(source.len());
            if start >= end {
                continue;
            }
            rendered.push(&source[consumed..start], Some(Role::Code), None);
            rendered.push(&source[start..end], Some(role(highlight.kind)), None);
            consumed = end;
        }
        rendered.push(&source[consumed..], Some(Role::Code), None);
        output.push(rendered);
        offset += line.len();
    }
    output.push(Line::styled("  └", Role::Guide));
    Ok(output)
}

fn highlights(code: &str) -> Result<Vec<Highlight>, String> {
    let parsed = nieve_frontend::parse(code)?;
    if !parsed.ast(code).functions.is_empty() {
        return Ok(parsed.highlights(code));
    }
    // A reference fence can contain an expression rather than a whole source file.
    let prefix = "function example() -> Int {\n";
    let wrapped = format!("{prefix}{code}\n}}");
    Ok(nieve_frontend::parse(&wrapped)?
        .highlights(&wrapped)
        .into_iter()
        .filter_map(|item| {
            let start = item.span.start.checked_sub(prefix.len())?;
            let end = item.span.end.checked_sub(prefix.len())?;
            (end <= code.len()).then_some(Highlight {
                span: start..end,
                kind: item.kind,
            })
        })
        .collect())
}

fn role(kind: HighlightKind) -> Role {
    match kind {
        HighlightKind::Keyword => Role::Keyword,
        HighlightKind::Comment => Role::Comment,
        HighlightKind::Number => Role::Number,
        HighlightKind::Type => Role::Type,
        HighlightKind::Function => Role::Function,
        HighlightKind::Parameter => Role::Parameter,
    }
}
