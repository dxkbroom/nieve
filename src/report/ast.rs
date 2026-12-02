use std::fmt::{self, Display};
use std::ops::Range;

use nieve_frontend::ast::{Block, Expr, ParameterLabel, SourceFile, Statement, Text};

pub(crate) fn display<'a>(ast: &'a SourceFile<'_>) -> impl Display + 'a {
    fmt::from_fn(move |f| {
        writeln!(f, "SourceFile")?;
        for import in &ast.imports {
            let path = import
                .path
                .iter()
                .map(|part| part.text)
                .collect::<Vec<_>>()
                .join("::");
            let members = import
                .members
                .iter()
                .map(|member| member.text)
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(f, "  Import {path} [{members}] {}", span(&import.span))?;
        }
        for function in &ast.functions {
            writeln!(
                f,
                "  {}Function {} {}",
                if function.public { "Public " } else { "" },
                text(function.name.as_ref()),
                span(&function.span)
            )?;
            for parameter in &function.type_parameters {
                writeln!(f, "    TypeParameter {}", text(Some(parameter)))?;
            }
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
                block(f, body, 2)?;
            } else {
                writeln!(f, "    Block <missing>")?;
            }
        }
        Ok(())
    })
}

fn block(f: &mut fmt::Formatter<'_>, block: &Block<'_>, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    writeln!(f, "{:indent$}Block {}", "", span(&block.span))?;
    let indent = indent + 2;
    for statement in &block.statements {
        let value = match statement {
            Statement::Let {
                span: range,
                binding,
                ty,
                value,
            } => {
                writeln!(
                    f,
                    "{:indent$}Let {} {}",
                    "",
                    text(binding.as_ref()),
                    span(range)
                )?;
                if let Some(ty) = ty {
                    writeln!(f, "{:indent$}  Type {}", "", text(Some(ty)))?;
                }
                value
            }
            Statement::Expression { span: range, value } => {
                writeln!(f, "{:indent$}ExpressionStatement {}", "", span(range))?;
                value
            }
        };
        expression(f, value.as_ref(), depth + 2)?;
    }
    if let Some(tail) = &block.tail {
        expression(f, Some(tail), depth + 1)?;
    }
    Ok(())
}

fn expression(f: &mut fmt::Formatter<'_>, expr: Option<&Expr<'_>>, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    match expr {
        Some(Expr::Name(name)) => writeln!(f, "{:indent$}Name {}", "", text(Some(name))),
        Some(Expr::Integer(value)) => writeln!(f, "{:indent$}Integer {}", "", text(Some(value))),
        Some(Expr::Block(value)) => block(f, value, depth),
        Some(Expr::Call {
            span: range,
            callee,
            arguments,
            type_arguments,
        }) => {
            writeln!(
                f,
                "{:indent$}Call {} {}",
                "",
                text(callee.as_ref()),
                span(range)
            )?;
            let indent = indent + 2;
            for ty in type_arguments.iter().flatten() {
                writeln!(f, "{:indent$}TypeArgument {}", "", text(Some(ty)))?;
            }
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
