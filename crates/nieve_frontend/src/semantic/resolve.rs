use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::Diagnostic;
use crate::syntax::ast::{Argument, Block, Expr, Function, ParameterLabel, SourceFile, Text};

use super::builtins::{check_type, is_builtin_type};
use super::model::{
    Declaration, DeclarationId, FunctionInfo, Name, Parameter, Reference, SemanticModel,
    SymbolKind,
};

pub(crate) fn analyze<'a>(file: &SourceFile<'a>, source: &'a str) -> SemanticModel<'a> {
    let mut model = SemanticModel {
        declarations: Vec::new(),
        references: Vec::new(),
        diagnostics: Vec::new(),
    };

    let mut by_name: HashMap<&'a str, Vec<usize>> = HashMap::new();
    for (index, function) in file.functions.iter().enumerate() {
        if let Some(name) = &function.name {
            by_name.entry(name.text).or_default().push(index);
        }
    }

    let mut unique = HashMap::new();
    for (name, indices) in &by_name {
        if let [index] = indices.as_slice() {
            unique.insert(*name, *index);
        } else {
            for index in &indices[1..] {
                if let Some(name) = &file.functions[*index].name {
                    model.diagnostics.push(Diagnostic {
                        code: "nv::semantic::duplicate_declaration",
                        message: format!("function `{}` is declared more than once", name.text),
                        span: name.span.clone(),
                    });
                }
            }
        }
    }
    let known: HashSet<&'a str> = by_name.keys().copied().collect();

    let functions: Vec<_> = file
        .functions
        .iter()
        .enumerate()
        .map(|(index, function)| build_function(index, function, source, &mut model))
        .collect();

    for (index, function) in file.functions.iter().enumerate() {
        if let Some(body) = &function.body {
            model.resolve_block(body, &functions[index], &functions, &unique, &known);
        }
    }

    model
        .diagnostics
        .sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    model
}

fn build_function<'a>(
    index: usize,
    function: &Function<'a>,
    source: &'a str,
    model: &mut SemanticModel<'a>,
) -> FunctionInfo<'a> {
    let signature = header(function, source);
    if let Some(name) = &function.name {
        model.declarations.push(Declaration {
            id: DeclarationId::Function(index),
            span: name.span.clone(),
            signature,
            kind: SymbolKind::Function,
        });
    }

    let mut parameters = Vec::new();
    for (parameter_index, parameter) in function.parameters.iter().enumerate() {
        let binding = parameter.binding.as_ref().map(name);
        let binding_id = binding.as_ref().map(|_| DeclarationId::Parameter {
            function: index,
            parameter: parameter_index,
        });
        if let (Some(binding), Some(id)) = (&binding, binding_id) {
            model.declarations.push(Declaration {
                id,
                span: binding.span.clone(),
                signature: parameter_signature(parameter, source),
                kind: SymbolKind::Parameter,
            });
        }

        let (label, label_id) = match &parameter.external_label {
            ParameterLabel::Named(label) => {
                let label = name(label);
                let id = DeclarationId::Label {
                    function: index,
                    parameter: parameter_index,
                };
                model.declarations.push(Declaration {
                    id,
                    span: label.span.clone(),
                    signature: parameter_signature(parameter, source),
                    kind: SymbolKind::ArgumentLabel,
                });
                (Some(label.text), Some(id))
            }
            ParameterLabel::Implicit => (binding.as_ref().map(|binding| binding.text), binding_id),
            ParameterLabel::Positional(_) => (None, None),
        };

        if let Some(ty) = &parameter.ty {
            check_type(&mut model.diagnostics, ty);
        }

        parameters.push(Parameter {
            binding,
            binding_id,
            label,
            label_id,
            ty: parameter.ty.as_ref().map(|ty| ty.text),
            signature: parameter_signature(parameter, source),
        });
    }

    let mut seen = HashSet::new();
    for parameter in &parameters {
        if let Some(binding) = &parameter.binding
            && !seen.insert(binding.text)
        {
            model.diagnostics.push(Diagnostic {
                code: "nv::semantic::duplicate_binding",
                message: format!("parameter `{}` is declared more than once", binding.text),
                span: binding.span.clone(),
            });
        }
    }

    let mut counts: HashMap<&'a str, usize> = HashMap::new();
    for parameter in &parameters {
        if let Some(binding) = &parameter.binding {
            *counts.entry(binding.text).or_default() += 1;
        }
    }
    let mut bindings: HashMap<&'a str, Option<usize>> = HashMap::new();
    for (parameter, info) in parameters.iter().enumerate() {
        if let Some(binding) = &info.binding {
            bindings.insert(
                binding.text,
                (counts[binding.text] == 1).then_some(parameter),
            );
        }
    }

    let return_type = function.return_type.as_ref().map(|ty| ty.text);
    if let Some(ty) = &function.return_type {
        check_type(&mut model.diagnostics, ty);
    }

    FunctionInfo {
        parameters,
        bindings,
        return_type,
        signature,
    }
}

impl<'a> SemanticModel<'a> {
    fn resolve_block(
        &mut self,
        block: &Block<'a>,
        function: &FunctionInfo<'a>,
        functions: &[FunctionInfo<'a>],
        unique: &HashMap<&'a str, usize>,
        known: &HashSet<&'a str>,
    ) {
        let Some(tail) = &block.tail else {
            return;
        };
        let actual = self.resolve_expression(tail, function, functions, unique, known);
        let Some(expected) = function.return_type else {
            return;
        };
        let Some(actual) = actual else {
            return;
        };
        if is_builtin_type(actual) && is_builtin_type(expected) && actual != expected {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::return_type",
                message: format!("expected `{expected}`, found `{actual}`"),
                span: expression_span(tail),
            });
        }
    }

    fn resolve_expression(
        &mut self,
        expression: &Expr<'a>,
        function: &FunctionInfo<'a>,
        functions: &[FunctionInfo<'a>],
        unique: &HashMap<&'a str, usize>,
        known: &HashSet<&'a str>,
    ) -> Option<&'a str> {
        match expression {
            Expr::Integer(_) => Some("Int"),
            Expr::Name(name) => {
                if let Some(parameter) = function.bindings.get(name.text) {
                    let Some(parameter) = parameter else {
                        return None;
                    };
                    let parameter = &function.parameters[*parameter];
                    if let Some(id) = parameter.binding_id {
                        self.references.push(Reference {
                            span: name.span.clone(),
                            target: id,
                            signature: parameter.signature,
                            kind: SymbolKind::Parameter,
                        });
                    }
                    return parameter.ty;
                }
                if let Some(&index) = unique.get(name.text) {
                    let target = &functions[index];
                    self.references.push(Reference {
                        span: name.span.clone(),
                        target: DeclarationId::Function(index),
                        signature: target.signature,
                        kind: SymbolKind::Function,
                    });
                    return None;
                }
                if !known.contains(name.text) {
                    self.diagnostics.push(Diagnostic {
                        code: "nv::semantic::unknown_name",
                        message: format!("unknown name `{}`", name.text),
                        span: name.span.clone(),
                    });
                }
                None
            }
            Expr::Call {
                span,
                callee,
                arguments,
            } => {
                let target = callee.as_ref().and_then(|callee| {
                    self.resolve_callee(callee, function, functions, unique, known)
                });
                if let Some(index) = target {
                    self.check_arguments(span, arguments, &functions[index]);
                }
                for argument in arguments {
                    if let Some(value) = &argument.value {
                        self.resolve_expression(value, function, functions, unique, known);
                    }
                }
                target.and_then(|index| functions[index].return_type)
            }
        }
    }

    fn resolve_callee(
        &mut self,
        callee: &Text<'a>,
        function: &FunctionInfo<'a>,
        functions: &[FunctionInfo<'a>],
        unique: &HashMap<&'a str, usize>,
        known: &HashSet<&'a str>,
    ) -> Option<usize> {
        if function.bindings.contains_key(callee.text) {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::not_callable",
                message: format!("`{}` is a parameter, not a function", callee.text),
                span: callee.span.clone(),
            });
            return None;
        }
        if let Some(&index) = unique.get(callee.text) {
            self.references.push(Reference {
                span: callee.span.clone(),
                target: DeclarationId::Function(index),
                signature: functions[index].signature,
                kind: SymbolKind::Function,
            });
            return Some(index);
        }
        if !known.contains(callee.text) {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::unknown_function",
                message: format!("unknown function `{}`", callee.text),
                span: callee.span.clone(),
            });
        }
        None
    }

    fn check_arguments(
        &mut self,
        call_span: &Range<usize>,
        arguments: &[Argument<'a>],
        target: &FunctionInfo<'a>,
    ) {
        if arguments.len() != target.parameters.len() {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::argument_count",
                message: argument_count_message(target.parameters.len(), arguments.len()),
                span: call_span.clone(),
            });
        }

        for (index, argument) in arguments.iter().enumerate() {
            let Some(parameter) = target.parameters.get(index) else {
                break;
            };
            match (
                parameter.label,
                argument.label.as_ref().map(|label| label.text),
            ) {
                (Some(expected), Some(actual)) if expected == actual => {
                    if let (Some(id), Some(label)) = (parameter.label_id, &argument.label) {
                        self.references.push(Reference {
                            span: label.span.clone(),
                            target: id,
                            signature: parameter.signature,
                            kind: SymbolKind::ArgumentLabel,
                        });
                    }
                }
                (Some(expected), Some(actual)) => {
                    self.diagnostics.push(Diagnostic {
                        code: "nv::semantic::argument_label",
                        message: format!(
                            "expected label `{expected}` for argument {}, found `{actual}`",
                            index + 1
                        ),
                        span: argument
                            .label
                            .as_ref()
                            .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                    });
                }
                (Some(expected), None) => {
                    self.diagnostics.push(Diagnostic {
                        code: "nv::semantic::argument_label",
                        message: format!("expected label `{expected}` for argument {}", index + 1),
                        span: argument.span.clone(),
                    });
                }
                (None, Some(_)) => {
                    self.diagnostics.push(Diagnostic {
                        code: "nv::semantic::argument_label",
                        message: format!("argument {} is positional", index + 1),
                        span: argument
                            .label
                            .as_ref()
                            .map_or_else(|| argument.span.clone(), |label| label.span.clone()),
                    });
                }
                (None, None) => {}
            }
        }
    }
}

fn header<'a>(function: &Function<'a>, source: &'a str) -> &'a str {
    let end = function
        .body
        .as_ref()
        .map_or(function.span.end, |body| body.span.start);
    source
        .get(function.span.start..end)
        .unwrap_or_default()
        .trim_end()
}

fn parameter_signature<'a>(
    parameter: &crate::syntax::ast::Parameter<'a>,
    source: &'a str,
) -> &'a str {
    source
        .get(parameter.span.clone())
        .unwrap_or_default()
        .trim_end()
}

fn name<'a>(text: &Text<'a>) -> Name<'a> {
    Name {
        text: text.text,
        span: text.span.clone(),
    }
}

fn argument_count_message(expected: usize, found: usize) -> String {
    let noun = if expected == 1 {
        "argument"
    } else {
        "arguments"
    };
    format!("expected {expected} {noun}, found {found}")
}

fn expression_span(expression: &Expr<'_>) -> Range<usize> {
    match expression {
        Expr::Name(name) => name.span.clone(),
        Expr::Integer(value) => value.span.clone(),
        Expr::Call { span, .. } => span.clone(),
    }
}

#[cfg(test)]
mod tests {
    use crate::{Diagnostic, parse};

    fn analyze(source: &str) -> Vec<Diagnostic> {
        parse(source).unwrap().diagnostics(source)
    }

    #[test]
    fn resolves_functions_parameters_and_external_labels() {
        let source = "function target(label value: Int) -> Int { value }
function main() -> Int { target(label: 1) }";
        let parsed = parse(source).unwrap();
        assert!(parsed.diagnostics(source).is_empty());

        let target_declaration = source.find("target").unwrap();
        let target_call = source.rfind("target").unwrap();
        assert_eq!(
            parsed.references_at(source, target_call, true),
            vec![
                target_declaration..target_declaration + 6,
                target_call..target_call + 6
            ]
        );

        let binding = source.find("value").unwrap();
        let body = source.rfind("value").unwrap();
        assert_eq!(
            parsed.references_at(source, body, true),
            vec![binding..binding + 5, body..body + 5]
        );

        let label = source.find("label").unwrap();
        let call_label = source.rfind("label").unwrap();
        assert_eq!(
            parsed.references_at(source, call_label, true),
            vec![label..label + 5, call_label..call_label + 5]
        );
    }

    #[test]
    fn reports_name_and_call_errors() {
        let diagnostics = analyze("function main() -> Int { missing() }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::unknown_function");
        assert_eq!(diagnostics[0].message, "unknown function `missing`");

        let diagnostics = analyze("function main() -> Int { missing }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::unknown_name");
    }

    #[test]
    fn reports_argument_shape_errors() {
        let diagnostics = analyze(
            "function one(_ value: Int) -> Int { value }
             function main() -> Int { one() }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::argument_count");
        assert_eq!(diagnostics[0].message, "expected 1 argument, found 0");

        let diagnostics = analyze(
            "function one(value amount: Int) -> Int { amount }
             function main() -> Int { one(other: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::argument_label");

        let diagnostics = analyze(
            "function one(_ amount: Int) -> Int { amount }
             function main() -> Int { one(value: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::argument_label");
    }

    #[test]
    fn reports_declaration_and_type_errors() {
        let diagnostics = analyze(
            "function duplicate() -> Int { 1 }
             function duplicate() -> Int { 2 }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::duplicate_declaration");

        let diagnostics = analyze("function main(_ value: Missing) -> Int { value }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::unknown_type");

        let diagnostics = analyze("function main() -> Text { 42 }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::return_type");
    }
}
