use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::Diagnostic;
use crate::syntax::ast::{Argument, Block, Expr, Function, ParameterLabel, SourceFile, Text};

use super::builtins::{check_type, is_builtin_type};
use super::model::{
    Declaration, DeclarationId, FunctionInfo, Name, Parameter, Reference, SemanticModel,
    SymbolKind,
};

type Families<'a> = HashMap<&'a str, Vec<usize>>;
type CallShape<'a> = Vec<(Option<&'a str>, Option<&'a str>)>;

struct CallSite<'call, 'a> {
    callee: &'call Text<'a>,
    span: &'call Range<usize>,
    arguments: &'call [Argument<'a>],
    argument_types: &'call [Option<&'a str>],
}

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

    let functions: Vec<_> = file
        .functions
        .iter()
        .enumerate()
        .map(|(index, function)| build_function(index, function, source, &mut model))
        .collect();

    let families = build_families(&by_name, &functions, file, &mut model.diagnostics);

    for (index, function) in file.functions.iter().enumerate() {
        if let Some(body) = &function.body {
            model.resolve_block(body, &functions[index], &functions, &families, &by_name);
        }
    }

    model
        .diagnostics
        .sort_by_key(|diagnostic| (diagnostic.span.start, diagnostic.span.end));
    model
}

fn build_families<'a>(
    by_name: &HashMap<&'a str, Vec<usize>>,
    functions: &[FunctionInfo<'a>],
    file: &SourceFile<'a>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Families<'a> {
    let mut families = Families::new();
    for (name, indices) in by_name {
        let mut shapes: HashMap<CallShape<'a>, usize> = HashMap::new();
        let mut members = Vec::new();
        for &index in indices {
            match shapes.entry(call_shape(&functions[index])) {
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert(index);
                    members.push(index);
                }
                std::collections::hash_map::Entry::Occupied(_) => {
                    if let Some(name) = &file.functions[index].name {
                        diagnostics.push(Diagnostic {
                            code: "nv::semantic::duplicate_declaration",
                            message: format!(
                                "function `{}` has the same call signature as a previous declaration",
                                name.text
                            ),
                            span: name.span.clone(),
                        });
                    }
                }
            }
        }
        families.insert(*name, members);
    }
    families
}

fn call_shape<'a>(function: &FunctionInfo<'a>) -> CallShape<'a> {
    function
        .parameters
        .iter()
        .map(|parameter| (parameter.label, parameter.ty))
        .collect()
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
        families: &Families<'a>,
        by_name: &HashMap<&'a str, Vec<usize>>,
    ) {
        let Some(tail) = &block.tail else {
            return;
        };
        let actual = self.resolve_expression(tail, function, functions, families, by_name);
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
        families: &Families<'a>,
        by_name: &HashMap<&'a str, Vec<usize>>,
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
                // Bare function names only bind a single-declaration family.
                if let Some(indices) = by_name.get(name.text)
                    && let [index] = indices.as_slice()
                {
                    let target = &functions[*index];
                    self.references.push(Reference {
                        span: name.span.clone(),
                        target: DeclarationId::Function(*index),
                        signature: target.signature,
                        kind: SymbolKind::Function,
                    });
                    return None;
                }
                if !by_name.contains_key(name.text) {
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
                let argument_types: Vec<_> = arguments
                    .iter()
                    .map(|argument| {
                        argument.value.as_ref().and_then(|value| {
                            self.resolve_expression(value, function, functions, families, by_name)
                        })
                    })
                    .collect();
                let target = callee.as_ref().and_then(|callee| {
                    self.select_overload(
                        CallSite {
                            callee,
                            span,
                            arguments,
                            argument_types: &argument_types,
                        },
                        function,
                        functions,
                        families,
                    )
                });
                target.and_then(|index| functions[index].return_type)
            }
        }
    }

    fn select_overload(
        &mut self,
        call: CallSite<'_, 'a>,
        function: &FunctionInfo<'a>,
        functions: &[FunctionInfo<'a>],
        families: &Families<'a>,
    ) -> Option<usize> {
        let CallSite {
            callee,
            span: call_span,
            arguments,
            argument_types,
        } = call;
        if function.bindings.contains_key(callee.text) {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::not_callable",
                message: format!("`{}` is a parameter, not a function", callee.text),
                span: callee.span.clone(),
            });
            return None;
        }
        let Some(family) = families.get(callee.text) else {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::unknown_function",
                message: format!("unknown function `{}`", callee.text),
                span: callee.span.clone(),
            });
            return None;
        };

        let by_arity: Vec<_> = family
            .iter()
            .copied()
            .filter(|&index| functions[index].parameters.len() == arguments.len())
            .collect();
        if by_arity.is_empty() {
            if let [index] = family.as_slice() {
                self.diagnostics.push(Diagnostic {
                    code: "nv::semantic::argument_count",
                    message: argument_count_message(
                        functions[*index].parameters.len(),
                        arguments.len(),
                    ),
                    span: call_span.clone(),
                });
            } else {
                self.diagnostics.push(Diagnostic {
                    code: "nv::semantic::no_match",
                    message: format!("no overload of `{}` matches this call", callee.text),
                    span: callee.span.clone(),
                });
            }
            return None;
        }

        let by_labels: Vec<_> = by_arity
            .iter()
            .copied()
            .filter(|&index| labels_match(arguments, &functions[index]))
            .collect();
        if by_labels.is_empty() {
            if let [index] = by_arity.as_slice() {
                self.check_arguments(arguments, &functions[*index]);
            } else {
                self.diagnostics.push(Diagnostic {
                    code: "nv::semantic::no_match",
                    message: format!("no overload of `{}` matches this call", callee.text),
                    span: callee.span.clone(),
                });
            }
            return None;
        }

        let by_types: Vec<_> = by_labels
            .iter()
            .copied()
            .filter(|&index| types_match(argument_types, &functions[index]))
            .collect();
        if by_types.is_empty() {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::no_match",
                message: format!("no overload of `{}` matches this call", callee.text),
                span: callee.span.clone(),
            });
            return None;
        }
        if by_types.len() > 1 {
            self.diagnostics.push(Diagnostic {
                code: "nv::semantic::ambiguous_call",
                message: format!(
                    "call to `{}` is ambiguous between {} overloads",
                    callee.text,
                    by_types.len()
                ),
                span: callee.span.clone(),
            });
            return None;
        }

        let index = by_types[0];
        self.references.push(Reference {
            span: callee.span.clone(),
            target: DeclarationId::Function(index),
            signature: functions[index].signature,
            kind: SymbolKind::Function,
        });
        self.bind_argument_labels(arguments, &functions[index]);
        Some(index)
    }

    fn check_arguments(&mut self, arguments: &[Argument<'a>], target: &FunctionInfo<'a>) {
        for (index, argument) in arguments.iter().enumerate() {
            let Some(parameter) = target.parameters.get(index) else {
                break;
            };
            match (
                parameter.label,
                argument.label.as_ref().map(|label| label.text),
            ) {
                (Some(expected), Some(actual)) if expected == actual => {}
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

    fn bind_argument_labels(&mut self, arguments: &[Argument<'a>], target: &FunctionInfo<'a>) {
        for (index, argument) in arguments.iter().enumerate() {
            let Some(parameter) = target.parameters.get(index) else {
                break;
            };
            if parameter.label.is_some()
                && let (Some(id), Some(label)) = (parameter.label_id, &argument.label)
            {
                self.references.push(Reference {
                    span: label.span.clone(),
                    target: id,
                    signature: parameter.signature,
                    kind: SymbolKind::ArgumentLabel,
                });
            }
        }
    }
}

fn labels_match(arguments: &[Argument<'_>], target: &FunctionInfo<'_>) -> bool {
    if arguments.len() != target.parameters.len() {
        return false;
    }
    arguments.iter().zip(&target.parameters).all(|(argument, parameter)| {
        parameter.label == argument.label.as_ref().map(|label| label.text)
    })
}

fn types_match(argument_types: &[Option<&str>], target: &FunctionInfo<'_>) -> bool {
    argument_types
        .iter()
        .zip(&target.parameters)
        .all(|(actual, parameter)| match (actual, parameter.ty) {
            (Some(actual), Some(expected))
                if is_builtin_type(actual) && is_builtin_type(expected) =>
            {
                *actual == expected
            }
            _ => true,
        })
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
    fn selects_overloads_by_labels_and_types() {
        let source = "\
function choose(left: Int) -> Int { left }
function choose(right: Int) -> Int { right }
function wrap(_ value: Int) -> Int { value }
function wrap(_ value: Bool) -> Bool { value }
function main() -> Int { choose(left: 1) }
function typed() -> Int { wrap(1) }";
        let parsed = parse(source).unwrap();
        assert!(parsed.diagnostics(source).is_empty(), "{:?}", parsed.diagnostics(source));

        let left_decl = source.find("choose").unwrap();
        let left_call = source.find("choose(left: 1)").unwrap();
        assert_eq!(
            parsed.references_at(source, left_call, true),
            vec![left_decl..left_decl + 6, left_call..left_call + 6]
        );

        let symbol = parsed.symbol_at(source, left_call).unwrap();
        assert_eq!(symbol.definition, left_decl..left_decl + 6);
        assert!(symbol.signature.contains("left:"));
        assert!(!symbol.signature.contains("right:"));

        let wrap_int = source.find("function wrap").unwrap() + "function ".len();
        let wrap_call = source.find("wrap(1)").unwrap();
        assert_eq!(
            parsed.references_at(source, wrap_call, true),
            vec![wrap_int..wrap_int + 4, wrap_call..wrap_call + 4]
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
    fn reports_overload_selection_errors() {
        let diagnostics = analyze(
            "function take(value: Int) -> Int { value }
             function take(value: Bool) -> Bool { value }
             function main() -> Int { take(other: 1) }",
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "nv::semantic::no_match");

        let diagnostics = analyze(
            "function take(_ value: Int) -> Int { value }
             function take(_ value: Bool) -> Bool { value }
             function main() -> Int { take(missing) }",
        );
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "nv::semantic::ambiguous_call"),
            "{diagnostics:?}"
        );
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "nv::semantic::unknown_name"),
            "{diagnostics:?}"
        );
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
