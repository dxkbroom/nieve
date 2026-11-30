use std::{path::Path, sync::Arc};

use miette::{LabeledSpan, MietteDiagnostic, NamedSource, Report};
use nieve_frontend::Diagnostic;

pub(super) fn print_text(file: &Path, source: String, diagnostics: &[Diagnostic]) {
    let source = NamedSource::new(file.to_string_lossy(), Arc::new(source));
    for diagnostic in diagnostics {
        let message = MietteDiagnostic::new(&diagnostic.message)
            .with_code(diagnostic.code)
            .with_label(LabeledSpan::new_primary_with_span(
                None,
                diagnostic.span.clone(),
            ));
        let report = Report::new(message).with_source_code(source.clone());
        print!("{report:?}");
    }
}

pub(super) fn print_json(file: &Path, diagnostics: &[Diagnostic]) {
    let file = file.to_string_lossy();
    let report: Vec<_> = diagnostics
        .iter()
        .map(|diagnostic| {
            serde_json::json!({
                "file": file,
                "code": diagnostic.code,
                "severity": "error",
                "message": diagnostic.message,
                "span": { "start": diagnostic.span.start, "end": diagnostic.span.end },
            })
        })
        .collect();
    println!("{}", serde_json::Value::Array(report));
}
