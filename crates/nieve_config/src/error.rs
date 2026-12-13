use std::{fmt, ops::Range, path::PathBuf};

/// A configuration diagnostic with an optional byte span in the source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub path: PathBuf,
    pub span: Option<Range<usize>>,
    pub code: &'static str,
    pub message: String,
}

impl ConfigError {
    pub fn new(
        path: impl Into<PathBuf>,
        span: Option<Range<usize>>,
        code: &'static str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            span,
            code,
            message: message.into(),
        }
    }

    pub fn parse(path: impl Into<PathBuf>, span: Range<usize>, message: impl Into<String>) -> Self {
        Self::new(path, Some(span), "nv::config::parse", message)
    }

    pub fn unknown_key(
        path: impl Into<PathBuf>,
        span: Range<usize>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(path, Some(span), "nv::config::unknown_key", message)
    }

    pub fn type_error(
        path: impl Into<PathBuf>,
        span: Option<Range<usize>>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(path, span, "nv::config::type_error", message)
    }

    pub fn io(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::new(path, None, "nv::config::io", message)
    }

    pub fn duplicate(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::new(path, None, "nv::config::duplicate", message)
    }

    /// An unknown lint rule name in `lint.rules` or an override.
    pub fn unknown_rule(
        path: impl Into<PathBuf>,
        span: Range<usize>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(path, Some(span), "nv::config::unknown_rule", message)
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)?;
        if let Some(span) = &self.span {
            write!(f, " ({}..{})", span.start, span.end)?;
        }
        write!(f, " [{}]", self.path.display())
    }
}

impl std::error::Error for ConfigError {}
