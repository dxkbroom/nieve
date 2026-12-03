use miette::{
    SpanContents,
    highlighters::{Highlighter, HighlighterState},
};
use nieve_analysis::{Highlight, HighlightKind};
use owo_colors::{Style, Styled};

pub(super) struct NieveHighlighter(pub Vec<Highlight>);

impl Highlighter for NieveHighlighter {
    fn start_highlighter_state<'a>(
        &'a self,
        source: &dyn SpanContents<'_>,
    ) -> Box<dyn HighlighterState + 'a> {
        let offsets = source
            .data()
            .split_inclusive(|byte| *byte == b'\n')
            .scan(source.span().offset(), |offset, line| {
                let start = *offset;
                *offset += line.len();
                Some(start)
            })
            .collect::<Vec<_>>();
        Box::new(Snippet {
            highlights: &self.0,
            offsets: offsets.into_iter(),
        })
    }
}

struct Snippet<'a> {
    highlights: &'a [Highlight],
    offsets: std::vec::IntoIter<usize>,
}

impl HighlighterState for Snippet<'_> {
    fn highlight_line<'a>(&mut self, line: &'a str) -> Vec<Styled<&'a str>> {
        let plain = Style::new();
        let Some(offset) = self.offsets.next() else {
            return vec![plain.style(line)];
        };
        let end = offset + line.len();
        let mut cursor = 0;
        let mut styled = Vec::new();
        for highlight in self.highlights.iter().take_while(|h| h.span.start < end) {
            let start = highlight.span.start.saturating_sub(offset).max(cursor);
            let stop = highlight.span.end.min(end).saturating_sub(offset);
            if start >= stop {
                continue;
            }
            if start > cursor {
                styled.push(plain.style(&line[cursor..start]));
            }
            styled.push(style(highlight.kind).style(&line[start..stop]));
            cursor = stop;
        }
        if cursor < line.len() {
            styled.push(plain.style(&line[cursor..]));
        }
        styled
    }
}

fn style(kind: HighlightKind) -> Style {
    match kind {
        HighlightKind::Keyword => Style::new().magenta(),
        HighlightKind::Comment => Style::new().dimmed(),
        HighlightKind::Number => Style::new().yellow(),
        HighlightKind::String => Style::new().green(),
        HighlightKind::Type => Style::new().cyan(),
        HighlightKind::Function => Style::new().blue(),
        HighlightKind::Parameter => Style::new().green(),
    }
}
