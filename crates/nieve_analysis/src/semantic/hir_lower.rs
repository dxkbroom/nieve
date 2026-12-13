//! Lower a checked body to owned [`nieve_ir::HirFunction`].

use std::ops::Range;

use nieve_base::Name;
use nieve_ir::hir::{HirExpr, HirExprKind, HirFunction, HirLiteral, HirParam, HirStmt};
use smol_str::SmolStr;

use super::expression_span;
use super::model::{FunctionInfo, SemanticModel};
use crate::ast::{self, BindingKind, Expr, JumpKind, Statement};

/// Build HIR from a resolved body and its declaration metadata.
pub(crate) fn lower_function(
    name: Name,
    signature: String,
    info: &FunctionInfo,
    block: &ast::Block,
    model: &SemanticModel,
) -> HirFunction {
    let parameters = info
        .parameters
        .iter()
        .map(|parameter| HirParam {
            name: parameter.binding.as_ref().map(|binding| binding.text),
            label: parameter.label,
            mutable: parameter.mutable,
        })
        .collect();
    let body = lower_block(block, model);
    HirFunction {
        name,
        signature,
        parameters,
        body,
    }
}

fn lower_block(block: &ast::Block, model: &SemanticModel) -> HirExpr {
    let statements = block
        .statements
        .iter()
        .map(|statement| lower_stmt(statement, model))
        .collect();
    let tail = block
        .tail
        .as_ref()
        .map(|expression| Box::new(lower_expr(expression, model)));
    HirExpr {
        span: block.span.clone(),
        kind: HirExprKind::Block { statements, tail },
    }
}

fn lower_stmt(statement: &Statement, model: &SemanticModel) -> HirStmt {
    match statement {
        Statement::Binding(binding) if binding.pattern.is_none() => {
            match (binding.name.as_ref(), binding.value.as_ref()) {
                (Some(name), Some(value)) => HirStmt::Bind {
                    name: name.text,
                    mutable: binding.kind == BindingKind::Var,
                    value: lower_expr(value, model),
                },
                _ => HirStmt::Unsupported(SmolStr::new_static("incomplete binding")),
            }
        }
        Statement::Assignment {
            target: Some(Expr::Name(name)),
            value: Some(value),
            ..
        } => HirStmt::Assign {
            name: name.text,
            value: lower_expr(value, model),
        },
        Statement::Expression {
            value: Some(value), ..
        } => HirStmt::Evaluate(lower_expr(value, model)),
        Statement::For(loop_) if loop_.label.is_none() => match (&loop_.pattern, &loop_.iterable) {
            (
                Some(ast::Pattern {
                    kind: ast::PatternKind::Bind(name),
                    alias: None,
                    ..
                }),
                Some(iterable),
            ) => HirStmt::For {
                name: name.text,
                iterable: lower_expr(iterable, model),
                body: lower_block(&loop_.body, model),
            },
            _ => HirStmt::Unsupported(SmolStr::new_static("for pattern")),
        },
        _ => HirStmt::Unsupported(SmolStr::new_static("statement")),
    }
}

fn lower_expr(expression: &Expr, model: &SemanticModel) -> HirExpr {
    let span = expression_span(expression);
    let kind = match expression {
        Expr::Unit(_) => HirExprKind::Literal(HirLiteral::Unit),
        Expr::Boolean(literal) => {
            HirExprKind::Literal(HirLiteral::Bool(literal.text.as_str() == "true"))
        }
        Expr::Integer(literal) => HirExprKind::Literal(HirLiteral::Int(literal.text.clone())),
        Expr::Float(literal) => HirExprKind::Literal(HirLiteral::Float(literal.text.clone())),
        Expr::String(literal) => HirExprKind::Literal(HirLiteral::String(literal.text.clone())),
        Expr::Name(name) => HirExprKind::Local(name.text),
        Expr::Block(block) => return lower_block(block, model),
        Expr::If {
            condition,
            pattern: None,
            then_branch,
            else_branch,
            ..
        } => HirExprKind::If {
            condition: Box::new(lower_expr(condition, model)),
            then_branch: Box::new(lower_block(then_branch, model)),
            else_branch: else_branch
                .as_deref()
                .map(|block| Box::new(lower_block(block, model))),
        },
        Expr::Call {
            callee: Some(callee),
            arguments,
            ..
        } => {
            let mut args = Vec::new();
            let (callee_span, callee_name) = match callee.as_ref() {
                Expr::Name(name) => (name.span.clone(), Some(name.text)),
                Expr::Field { name, base, .. } => {
                    if model
                        .calls
                        .iter()
                        .any(|call| call.span == name.span && call.implicit_receiver)
                    {
                        args.push(lower_expr(base, model));
                    }
                    (name.span.clone(), Some(name.text))
                }
                other => (expression_span(other), None),
            };
            for argument in arguments {
                if let Some(value) = &argument.value
                    && !matches!(value, Expr::DefaultArgument(_))
                {
                    args.push(lower_expr(value, model));
                }
            }
            let (target, effects) = call_info(model, &callee_span, callee_name);
            HirExprKind::Call {
                target,
                arguments: args,
                effects,
            }
        }
        Expr::Field { base, name, .. } => HirExprKind::Field {
            base: Box::new(lower_expr(base, model)),
            name: name.text,
        },
        Expr::Jump {
            kind: JumpKind::Return,
            value,
            ..
        } => match value {
            Some(value) => return lower_expr(value, model),
            None => HirExprKind::Literal(HirLiteral::Unit),
        },
        Expr::Pipeline { left, stage, .. } => match stage.as_ref() {
            Expr::Call {
                callee,
                arguments,
                type_arguments,
                span: call_span,
            } => {
                let mut rewritten_args = vec![ast::Argument {
                    span: expression_span(left),
                    label: None,
                    value: Some((**left).clone()),
                }];
                rewritten_args.extend(arguments.iter().cloned());
                return lower_expr(
                    &Expr::Call {
                        span: call_span.clone(),
                        callee: callee.clone(),
                        type_arguments: type_arguments.clone(),
                        arguments: rewritten_args,
                    },
                    model,
                );
            }
            _ => HirExprKind::Unsupported(SmolStr::new_static("pipeline stage")),
        },
        _ => HirExprKind::Unsupported(SmolStr::new_static("expression")),
    };
    HirExpr { span, kind }
}

fn call_info(
    model: &SemanticModel,
    callee_span: &Range<usize>,
    callee_name: Option<Name>,
) -> (String, Vec<String>) {
    // Prefer `ResolvedCall` when present (generics, defaults, constructors…).
    // Ordinary same-file calls often omit that table; fall back to the reference
    // signature, then to the callee's written name (still a resolved identity in
    // the checker, just not mirrored into `calls`).
    let signature = model
        .calls
        .iter()
        .find(|call| &call.span == callee_span)
        .map(|call| call.signature.clone())
        .or_else(|| {
            model.references.iter().find_map(|reference| {
                (&reference.span == callee_span).then(|| {
                    model
                        .symbol_for(reference.target, reference.kind)
                        .map(|symbol| symbol.signature.into_owned())
                })?
            })
        })
        .or_else(|| callee_name.map(|name| format!("fn {}", name.as_str())));
    let Some(signature) = signature else {
        return ("<unresolved>".into(), Vec::new());
    };
    let mut effects = Vec::new();
    if signature.contains("suspend") {
        effects.push("suspend".into());
    }
    if let Some(index) = signature.find("throws ") {
        let rest = &signature[index..];
        let end = rest.find([' ', ',', ')']).unwrap_or(rest.len());
        effects.push(rest[..end].to_owned());
    }
    (signature, effects)
}
