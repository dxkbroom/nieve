use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Heading,
    Strong,
    Emphasis,
    Strike,
    Link,
    Guide,
    Callout,
    CodeTitle,
    LineNumber,
    Code,
    InlineCode,
    Keyword,
    Comment,
    Number,
    String,
    Type,
    Function,
    Parameter,
}

#[derive(Clone, Debug, Serialize)]
pub struct Span {
    /// Start and end are UTF-8 byte offsets into the rendered line.
    pub start: usize,
    pub end: usize,
    pub role: Role,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Line {
    pub text: String,
    pub spans: Vec<Span>,
}

impl Line {
    pub(super) fn styled(text: &str, role: Role) -> Self {
        let mut line = Self::default();
        line.push(text, Some(role), None);
        line
    }

    pub(super) fn push(&mut self, text: &str, role: Option<Role>, link: Option<&str>) {
        let start = self.text.len();
        self.text.push_str(text);
        if !text.is_empty()
            && let Some(role) = role
        {
            self.spans.push(Span {
                start,
                end: self.text.len(),
                role,
                link: link.map(str::to_owned),
            });
        }
    }

    pub(super) fn append(&mut self, other: Self) {
        let offset = self.text.len();
        self.text.push_str(&other.text);
        self.spans.extend(other.spans.into_iter().map(|span| Span {
            start: span.start + offset,
            end: span.end + offset,
            ..span
        }));
    }

    pub(super) fn wrapped(&self, width: usize) -> Vec<Self> {
        let options = textwrap::Options::new(width.max(1))
            .break_words(false)
            .word_separator(textwrap::WordSeparator::AsciiSpace)
            .word_splitter(textwrap::WordSplitter::NoHyphenation);
        let mut offset = 0;
        textwrap::wrap(&self.text, options)
            .into_iter()
            .map(|text| {
                let start = offset + self.text[offset..].find(text.as_ref()).unwrap_or_default();
                offset = start + text.len();
                let spans = self
                    .spans
                    .iter()
                    .filter_map(|span| {
                        let lo = span.start.max(start);
                        let hi = span.end.min(offset);
                        (lo < hi).then(|| Span {
                            start: lo - start,
                            end: hi - start,
                            ..span.clone()
                        })
                    })
                    .collect();
                Self {
                    text: text.into_owned(),
                    spans,
                }
            })
            .collect()
    }
}
