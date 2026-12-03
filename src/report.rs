pub(crate) mod ast;
pub(crate) mod documentation;
mod highlight;

use std::{io::IsTerminal, path::Path, sync::Arc};

use miette::{LabeledSpan, MietteDiagnostic, MietteHandlerOpts, NamedSource, ReportHandler};
use nieve_analysis::{Diagnostic, ParsedSource};

pub(crate) fn print_text(
    file: &Path,
    source: String,
    parsed: &ParsedSource,
    diagnostics: &[Diagnostic],
) {
    if diagnostics.is_empty() {
        return;
    }
    let options = MietteHandlerOpts::new();
    let handler = if std::io::stdout().is_terminal() {
        options.with_syntax_highlighting(highlight::NieveHighlighter(parsed.highlights(&source)))
    } else {
        options.color(false)
    }
    .build();
    let source = NamedSource::new(file.to_string_lossy(), Arc::new(source));
    for diagnostic in diagnostics {
        let message = MietteDiagnostic::new(&diagnostic.message)
            .with_code(diagnostic.code)
            .with_severity(if diagnostic.is_warning() {
                miette::Severity::Warning
            } else {
                miette::Severity::Error
            })
            .with_label(LabeledSpan::new_primary_with_span(
                None,
                diagnostic.span.clone(),
            ));
        let report = miette::Report::new(message).with_source_code(source.clone());
        print!(
            "{}",
            std::fmt::from_fn(|f| handler.debug(report.as_ref(), f))
        );
    }
}

pub(crate) fn print_json<'a>(reports: impl IntoIterator<Item = (&'a Path, &'a [Diagnostic])>) {
    let report: Vec<_> = reports
        .into_iter()
        .flat_map(|(file, diagnostics)| {
            let file = file.to_string_lossy();
            diagnostics.iter().map(move |diagnostic| {
                serde_json::json!({
                    "file": file,
                    "code": diagnostic.code,
                    "severity": if diagnostic.is_warning() { "warning" } else { "error" },
                    "message": diagnostic.message,
                    "span": { "start": diagnostic.span.start, "end": diagnostic.span.end },
                })
            })
        })
        .collect();
    println!("{}", serde_json::Value::Array(report));
}
