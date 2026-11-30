use std::fmt::{self, Display};
use std::ops::Range;

use nieve_frontend::ast::{Expr, ParameterLabel, SourceFile, Text};

pub(crate) fn display<'a>(ast: &'a SourceFile<'_>) -> impl Display + 'a {
    fmt::from_fn(move |f| {
        writeln!(f, "SourceFile")?;
        for function in &ast.functions {
            writeln!(
                f,
                "  Function {} {}",
                text(function.name.as_ref()),
                span(&function.span)
            )?;
            for param in &function.parameters {
                let label = match &param.external_label {
                    ParameterLabel::Implicit => param.binding.as_ref(),
                    ParameterLabel::Named(label) => Some(label),
                    ParameterLabel::Positional(_) => None,
                };
                let label = label.map_or("_", |label| label.text);
                writeln!(
                    f,
                    "    Parameter label={label} binding={} type={} {}",
                    text(param.binding.as_ref()),
                    text(param.ty.as_ref()),
                    span(&param.span)
                )?;
            }
            writeln!(f, "    ReturnType {}", text(function.return_type.as_ref()))?;
            if let Some(body) = &function.body {
                writeln!(f, "    Block {}", span(&body.span))?;
                expression(f, body.tail.as_ref(), 3)?;
            } else {
                writeln!(f, "    Block <missing>")?;
            }
        }
        Ok(())
    })
}

fn expression(f: &mut fmt::Formatter<'_>, expr: Option<&Expr<'_>>, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    match expr {
        Some(Expr::Name(name)) => writeln!(f, "{:indent$}Name {}", "", text(Some(name))),
        Some(Expr::Integer(value)) => writeln!(f, "{:indent$}Integer {}", "", text(Some(value))),
        Some(Expr::Call {
            span: range,
            callee,
            arguments,
        }) => {
            writeln!(
                f,
                "{:indent$}Call {} {}",
                "",
                text(callee.as_ref()),
                span(range)
            )?;
            let indent = indent + 2;
            for arg in arguments {
                writeln!(
                    f,
                    "{:indent$}Argument label={} {}",
                    "",
                    arg.label.as_ref().map_or("_", |label| label.text),
                    span(&arg.span)
                )?;
                expression(f, arg.value.as_ref(), depth + 2)?;
            }
            Ok(())
        }
        None => writeln!(f, "{:indent$}<missing expression>", ""),
    }
}

fn text<'a>(value: Option<&'a Text<'_>>) -> impl Display + 'a {
    fmt::from_fn(move |f| match value {
        Some(value) => write!(f, "{} {}", value.text, span(&value.span)),
        None => f.write_str("<missing>"),
    })
}

fn span(range: &Range<usize>) -> impl Display + '_ {
    fmt::from_fn(|f| write!(f, "[{}..{}]", range.start, range.end))
}
