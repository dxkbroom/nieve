use std::{collections::HashMap, ops::Range};

use crate::{
    ModuleAnalysis, ParsedSource,
    ast::{Binding, BindingKind, Block, Expr, Function, SourceFile, Statement, TypeName},
};

/// An edit that writes or omits a `let` binding's type annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingFix {
    pub title: String,
    pub edits: Vec<(Range<usize>, String)>,
}

impl ModuleAnalysis {
    /// Explicit ↔ inferred type edits for `let` bindings overlapping `selection`.
    pub fn binding_fixes(
        &self,
        files: &[(&ParsedSource, &str)],
        file: crate::FileId,
        selection: Range<usize>,
    ) -> Vec<BindingFix> {
        let Some((parsed, source)) = files.get(file.index()).copied() else {
            return Vec::new();
        };
        let ast = parsed.ast(source);
        let hints: HashMap<usize, String> = self.binding_type_hints(file).collect();
        let mut fixes = Vec::new();
        for binding in let_bindings(&ast) {
            if !overlaps(&selection, &binding.span) {
                continue;
            }
            let Some(name) = binding.name.as_ref() else {
                continue;
            };
            if let Some(ty) = binding.ty.as_ref() {
                let Some(span) = type_annotation_span(source, name.span.end, ty) else {
                    continue;
                };
                let annotation = source.get(ty.span.clone()).unwrap_or("…");
                fixes.push(BindingFix {
                    title: format!("Omit type {annotation}"),
                    edits: vec![(span, String::new())],
                });
                continue;
            }
            let Some(ty) = hints.get(&name.span.end) else {
                continue;
            };
            fixes.push(BindingFix {
                title: format!("Add type {ty}"),
                edits: vec![(name.span.end..name.span.end, format!(": {ty}"))],
            });
        }
        fixes
    }
}

fn let_bindings(ast: &SourceFile) -> Vec<&Binding> {
    let mut bindings = Vec::new();
    for function in callables(ast) {
        if let Some(body) = &function.body {
            collect_block(body, &mut bindings);
        }
    }
    for item in &ast.collection_impls {
        if let Some(body) = &item.constructor.body {
            collect_block(body, &mut bindings);
        }
    }
    bindings
}

fn callables(ast: &SourceFile) -> Vec<&Function> {
    let mut functions: Vec<_> = ast.functions.iter().collect();
    for item in &ast.inherent_impls {
        functions.extend(item.functions.iter());
    }
    for item in &ast.operation_impls {
        functions.extend(item.functions.iter());
    }
    for item in &ast.trait_impls {
        functions.extend(item.functions.iter());
    }
    functions
}

fn collect_block<'a>(block: &'a Block, bindings: &mut Vec<&'a Binding>) {
    for statement in &block.statements {
        match statement {
            Statement::Binding(binding) => {
                if binding.kind == BindingKind::Let {
                    bindings.push(binding);
                }
                if let Some(value) = &binding.value {
                    collect_expr(value, bindings);
                }
                if let Some(branch) = &binding.else_branch {
                    collect_block(branch, bindings);
                }
            }
            Statement::While(loop_) => {
                if let Some(condition) = &loop_.condition {
                    collect_expr(condition, bindings);
                }
                collect_block(&loop_.body, bindings);
            }
            Statement::For(loop_) => {
                if let Some(iterable) = &loop_.iterable {
                    collect_expr(iterable, bindings);
                }
                collect_block(&loop_.body, bindings);
            }
            Statement::Defer(defer) => collect_block(&defer.body, bindings),
            Statement::Assignment { target, value, .. } => {
                if let Some(target) = target {
                    collect_expr(target, bindings);
                }
                if let Some(value) = value {
                    collect_expr(value, bindings);
                }
            }
            Statement::Expression { value, .. } => {
                if let Some(value) = value {
                    collect_expr(value, bindings);
                }
            }
        }
    }
    if let Some(tail) = &block.tail {
        collect_expr(tail, bindings);
    }
}

fn collect_expr<'a>(expr: &'a Expr, bindings: &mut Vec<&'a Binding>) {
    match expr {
        Expr::Block(block) | Expr::Lambda { body: block, .. } => collect_block(block, bindings),
        Expr::Pipeline { left, stage, .. } | Expr::Compose { left, stage, .. } => {
            collect_expr(left, bindings);
            collect_expr(stage, bindings);
        }
        Expr::Call {
            callee, arguments, ..
        }
        | Expr::PartialApply {
            callee, arguments, ..
        } => {
            if let Some(callee) = callee {
                collect_expr(callee, bindings);
            }
            for argument in arguments {
                if let Some(value) = &argument.value {
                    collect_expr(value, bindings);
                }
            }
        }
        Expr::Field { base, .. } | Expr::Borrow { target: base, .. } => {
            collect_expr(base, bindings)
        }
        Expr::Jump { value, .. } => {
            if let Some(value) = value {
                collect_expr(value, bindings);
            }
        }
        Expr::Match {
            scrutinee, arms, ..
        } => {
            collect_expr(scrutinee, bindings);
            for arm in arms {
                for expr in arm.guard.iter().chain(&arm.value) {
                    collect_expr(expr, bindings);
                }
            }
        }
        Expr::Construct { arguments, .. }
        | Expr::TypedLiteral { arguments, .. }
        | Expr::VariantShorthand {
            arguments: Some(arguments),
            ..
        } => {
            for argument in arguments {
                if let Some(value) = &argument.value {
                    collect_expr(value, bindings);
                }
            }
        }
        Expr::Collection { items, .. } => {
            for item in items {
                if let Some(key) = &item.key {
                    collect_expr(key, bindings);
                }
                collect_expr(&item.value, bindings);
            }
        }
        Expr::If {
            condition,
            then_branch,
            else_branch,
            ..
        } => {
            collect_expr(condition, bindings);
            collect_block(then_branch, bindings);
            if let Some(else_branch) = else_branch {
                collect_block(else_branch, bindings);
            }
        }
        Expr::Name(_)
        | Expr::DefaultArgument(_)
        | Expr::Integer(_)
        | Expr::Float(_)
        | Expr::String(_)
        | Expr::Markdown(_)
        | Expr::NumericLiteral { .. }
        | Expr::Unit(_)
        | Expr::Boolean(_)
        | Expr::Dollar { .. }
        | Expr::VariantShorthand {
            arguments: None, ..
        } => {}
    }
}

fn overlaps(selection: &Range<usize>, span: &Range<usize>) -> bool {
    selection.start <= span.end && span.start <= selection.end
}

/// The `: type` annotation after a binding name.
fn type_annotation_span(source: &str, name_end: usize, ty: &TypeName) -> Option<Range<usize>> {
    let between = source.get(name_end..ty.span.start)?;
    if !between.chars().all(|ch| ch.is_whitespace() || ch == ':') || !between.contains(':') {
        return None;
    }
    Some(name_end..ty.span.end)
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    fn titles(source: &str, needle: &str) -> Vec<String> {
        let offset = source.find(needle).unwrap();
        let analyzed = Analyzed::source(source);
        let sources = analyzed.sources();
        analyzed
            .analysis()
            .binding_fixes(&sources, crate::FileId::new(0), offset..offset)
            .into_iter()
            .map(|fix| fix.title)
            .collect()
    }

    fn apply(source: &str, needle: &str) -> String {
        let offset = source.find(needle).unwrap();
        let analyzed = Analyzed::source(source);
        let sources = analyzed.sources();
        let fixes =
            analyzed
                .analysis()
                .binding_fixes(&sources, crate::FileId::new(0), offset..offset);
        assert_eq!(fixes.len(), 1, "{fixes:?}");
        let mut updated = source.to_owned();
        for (range, text) in fixes[0].edits.iter().rev() {
            updated.replace_range(range.clone(), text);
        }
        updated
    }

    #[test]
    fn omits_an_explicit_let_type() {
        let source = indoc! {"
            function sample() -> Int {
                let count: Int = 1;
                count
            }
        "};
        assert_eq!(titles(source, "count:"), ["Omit type Int"]);
        assert_eq!(
            apply(source, "count:"),
            indoc! {"
                function sample() -> Int {
                    let count = 1;
                    count
                }
            "}
        );
    }

    #[test]
    fn adds_an_inferred_let_type() {
        let source = indoc! {"
            function sample() -> Int {
                let count = 1;
                count
            }
        "};
        assert_eq!(titles(source, "count"), ["Add type Int"]);
        assert_eq!(
            apply(source, "count"),
            indoc! {"
                function sample() -> Int {
                    let count: Int = 1;
                    count
                }
            "}
        );
    }

    #[test]
    fn omits_a_function_typed_let() {
        let source = indoc! {"
            function times(_ left: Int, _ right: Int) -> Int {
                left
            }

            function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
                action(value)
            }

            function sample() -> Int {
                let double: function(_ x: Int) -> Int = { times($0, 2) };
                apply(double, 3)
            }
        "};
        assert_eq!(
            titles(source, "double"),
            ["Omit type function(_ x: Int) -> Int"]
        );
        assert!(apply(source, "double").contains("let double = { times($0, 2) };"));
    }
}
