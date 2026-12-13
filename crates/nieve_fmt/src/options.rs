//! Formatter options. Defaults match the house style; `nieve.jsonc` wiring is later.

/// Indent with spaces or a tab character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    Space,
    Tab,
}

/// Line ending written into formatted output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

/// When to emit trailing commas in broken lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrailingCommas {
    Multiline,
    Never,
}

/// Whether to sort `#![scope::import]` annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportOrder {
    Sorted,
    Preserve,
}

/// Printer and lowering options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatOptions {
    pub line_width: u32,
    pub indent_width: u32,
    pub indent_style: IndentStyle,
    pub line_ending: LineEnding,
    pub trailing_commas: TrailingCommas,
    pub import_order: ImportOrder,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            line_width: 100,
            indent_width: 4,
            indent_style: IndentStyle::Space,
            line_ending: LineEnding::Lf,
            trailing_commas: TrailingCommas::Multiline,
            import_order: ImportOrder::Sorted,
        }
    }
}

impl FormatOptions {
    pub fn indent_string(&self) -> String {
        match self.indent_style {
            IndentStyle::Space => " ".repeat(self.indent_width as usize),
            IndentStyle::Tab => "\t".to_owned(),
        }
    }

    pub fn newline(&self) -> &'static str {
        match self.line_ending {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
        }
    }
}
