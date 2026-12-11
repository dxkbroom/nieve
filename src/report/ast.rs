use std::fmt::{self, Display};
use std::ops::Range;

use nieve_analysis::ast::{
    Argument, AssociatedArgument, Binding, BindingKind, Block, EffectSpec, EnumPayload, Expr,
    Function, Literal, ParameterLabel, Pattern, PatternKind, SourceFile, Statement, Text, TypeKind,
    TypeName,
};

pub(crate) fn display<'a>(ast: &'a SourceFile) -> impl Display + 'a {
    fmt::from_fn(move |f| {
        writeln!(f, "SourceFile")?;
        for item in &ast.inner_annotations {
            writeln!(
                f,
                "  InnerAnnotation {} {}",
                item.annotation.name.text,
                span(&item.span)
            )?;
            if let nieve_analysis::ast::AnnotationContent::Arguments(values) =
                &item.annotation.content
            {
                arguments(f, values, 2)?;
            }
        }
        for operation in &ast.operations {
            writeln!(f, "  Operation {}", operation.name.text)?;
        }
        for diagnostic in &ast.diagnostics {
            writeln!(
                f,
                "  Diagnostic {} {}",
                diagnostic.name.text,
                span(&diagnostic.span)
            )?;
        }
        for requirement in &ast.requirements {
            writeln!(
                f,
                "  Requirement {} type={} {}",
                requirement.name.text,
                type_name(Some(&requirement.ty)),
                span(&requirement.span)
            )?;
        }
        for implementation in &ast.inherent_impls {
            writeln!(
                f,
                "  InherentImpl {} {}",
                type_name(Some(&implementation.target)),
                span(&implementation.span)
            )?;
            for parameter in &implementation.type_parameters {
                writeln!(f, "    TypeParameter {}", text(Some(parameter)))?;
            }
            for function in &implementation.functions {
                callable(f, function, "Function", 2)?;
            }
        }
        for trait_ in &ast.traits {
            writeln!(f, "  Trait {} {}", trait_.name.text, span(&trait_.span))?;
            for parameter in &trait_.type_parameters {
                writeln!(f, "    TypeParameter {}", text(Some(parameter)))?;
            }
            for parent in &trait_.parents {
                writeln!(f, "    Parent {}", type_name(Some(parent)))?;
            }
            for (name, bound) in &trait_.associated_types {
                writeln!(
                    f,
                    "    AssociatedType {} bound={}",
                    name.text,
                    type_name(bound.as_ref())
                )?;
            }
            for name in &trait_.associated_effects {
                writeln!(f, "    AssociatedEffect {}", name.text)?;
            }
            for function in &trait_.methods {
                callable(f, function, "Function", 2)?;
            }
        }
        for implementation in &ast.impls {
            writeln!(
                f,
                "  Impl {} for {} {}",
                type_name(Some(&implementation.subject)),
                type_name(Some(&implementation.target)),
                span(&implementation.span)
            )?;
            for (name, ty) in &implementation.associated_types {
                writeln!(
                    f,
                    "    AssociatedType {} = {}",
                    name.text,
                    type_name(Some(ty))
                )?;
            }
            for (name, effects) in &implementation.associated_effects {
                writeln!(
                    f,
                    "    AssociatedEffect {} = {}",
                    name.text,
                    effect_spec(effects.as_ref())
                )?;
            }
            for function in &implementation.functions {
                callable(f, function, "Function", 2)?;
            }
        }
        for ty in &ast.types {
            writeln!(f, "  Type {}", ty.name.text)?;
        }
        for attribute in &ast.attributes {
            writeln!(f, "  Attribute {}", attribute.name.text)?;
        }
        for constant in &ast.constants {
            binding(f, constant, 1)?;
        }
        for record in &ast.structs {
            writeln!(
                f,
                "  Struct {} {}",
                text(record.name.as_ref()),
                span(&record.span)
            )?;
            for field in &record.fields {
                let visibility = if field.public { "pub " } else { "" };
                let keyword = if field.mutable { "var" } else { "let" };
                writeln!(
                    f,
                    "    Field {visibility}{keyword} {} type={}",
                    text(field.name.as_ref()),
                    type_name(field.ty.as_ref())
                )?;
                if let Some(default) = &field.default {
                    writeln!(f, "      Default")?;
                    expression(f, Some(default), 4)?;
                }
            }
            for initializer in &record.initializers {
                callable(f, initializer, "Initializer", 2)?;
            }
        }
        for enumeration in &ast.enums {
            writeln!(
                f,
                "  Enum {} {}",
                text(enumeration.name.as_ref()),
                span(&enumeration.span)
            )?;
            for parameter in &enumeration.type_parameters {
                writeln!(f, "    TypeParameter {}", text(Some(parameter)))?;
            }
            for variant in &enumeration.variants {
                write!(f, "    Variant {}", text(variant.name.as_ref()))?;
                match &variant.payload {
                    EnumPayload::Unit => writeln!(f)?,
                    EnumPayload::Positional(ty) => {
                        writeln!(f, " ({})", type_name(ty.as_ref()))?;
                    }
                    EnumPayload::Named(fields) => {
                        writeln!(f, " {{")?;
                        for field in fields {
                            writeln!(
                                f,
                                "      Field {} type={}",
                                text(field.name.as_ref()),
                                type_name(field.ty.as_ref())
                            )?;
                        }
                        writeln!(f, "    }}")?;
                    }
                }
            }
        }
        for function in &ast.functions {
            callable(f, function, "Function", 1)?;
        }
        Ok(())
    })
}

fn callable(
    f: &mut fmt::Formatter<'_>,
    function: &Function,
    kind: &str,
    depth: usize,
) -> fmt::Result {
    let indent = depth * 2;
    let visibility = if function.public { "Public " } else { "" };
    let label = match function.phase {
        nieve_analysis::ast::CallablePhase::Runtime => kind,
        nieve_analysis::ast::CallablePhase::Literal => "Literal",
        nieve_analysis::ast::CallablePhase::Loader => "Loader",
        nieve_analysis::ast::CallablePhase::Searcher => "Searcher",
    };
    writeln!(
        f,
        "{:indent$}{visibility}{label} {} {}",
        "",
        text(function.name.as_ref()),
        span(&function.span)
    )?;
    let indent = indent + 2;
    for effect in &function.effect_parameters {
        writeln!(
            f,
            "{:indent$}Effect parameter {} {}",
            "",
            effect.text,
            span(&effect.span)
        )?;
    }
    for parameter in &function.type_parameters {
        writeln!(f, "{:indent$}TypeParameter {}", "", text(Some(parameter)))?;
    }
    for param in &function.parameters {
        let label = match &param.external_label {
            ParameterLabel::Implicit => param.binding.as_ref(),
            ParameterLabel::Named(label) => Some(label),
            ParameterLabel::Positional(_) => None,
        };
        let label = label.map_or("_", |label| label.text.as_str());
        writeln!(
            f,
            "{:indent$}Parameter label={label} binding={} type={} {}{}",
            "",
            text(param.binding.as_ref()),
            type_name(param.ty.as_ref()),
            span(&param.span),
            if param.mutable { " var" } else { "" }
        )?;
        if let Some(default) = &param.default {
            writeln!(f, "{:indent$}  Default", "")?;
            expression(f, Some(default), depth + 3)?;
        }
    }
    if kind == "Function" {
        writeln!(
            f,
            "{:indent$}ReturnType {}",
            "",
            type_name(function.return_type.as_ref())
        )?;
    }
    if let Some(error) = &function.error_type {
        writeln!(f, "{:indent$}Throws {}", "", type_name(Some(error)))?;
    }
    if let Some(effects) = &function.effects {
        writeln!(f, "{:indent$}Effects {}", "", effect_spec(Some(effects)))?;
    }
    for required in &function.requires {
        if let Some(pending) = &required.pending {
            writeln!(
                f,
                "{:indent$}Requires {} ({})",
                "",
                text(Some(&required.name)),
                effect_spec(Some(pending))
            )?;
        } else {
            writeln!(f, "{:indent$}Requires {}", "", text(Some(&required.name)))?;
        }
    }
    for constraint in &function.constraints {
        writeln!(
            f,
            "{:indent$}When {}: {}",
            "",
            constraint.subject.text,
            type_name(Some(&constraint.bound))
        )?;
    }
    match &function.body {
        Some(body) => block(f, body, depth + 1),
        None => writeln!(f, "{:indent$}Block <missing>", ""),
    }
}

fn binding(f: &mut fmt::Formatter<'_>, binding: &Binding, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    let keyword = match binding.kind {
        BindingKind::Let => "Let",
        BindingKind::Var => "Var",
        BindingKind::Const => "Const",
    };
    if let Some(value) = &binding.pattern {
        writeln!(f, "{:indent$}{keyword} {}", "", span(&binding.span))?;
        pattern(f, Some(value), depth + 1)?;
    } else {
        writeln!(
            f,
            "{:indent$}{keyword} {} {}",
            "",
            text(binding.name.as_ref()),
            span(&binding.span)
        )?;
    }
    if let Some(ty) = &binding.ty {
        writeln!(f, "{:indent$}  Type {}", "", type_name(Some(ty)))?;
    }
    expression(f, binding.value.as_ref(), depth + 1)?;
    if let Some(branch) = &binding.else_branch {
        writeln!(f, "{:indent$}  Else", "")?;
        block(f, branch, depth + 2)?;
    }
    Ok(())
}

fn block(f: &mut fmt::Formatter<'_>, block: &Block, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    writeln!(f, "{:indent$}Block {}", "", span(&block.span))?;
    let indent = indent + 2;
    for statement in &block.statements {
        match statement {
            Statement::Binding(declaration) => binding(f, declaration, depth + 1)?,
            Statement::Defer(defer) => {
                if let Some(exit) = &defer.exit {
                    writeln!(f, "{:indent$}Defer {}", "", text(Some(exit)))?;
                } else {
                    writeln!(f, "{:indent$}Defer", "")?;
                }
                self::block(f, &defer.body, depth + 2)?;
            }
            Statement::For(loop_) => {
                writeln!(
                    f,
                    "{:indent$}For label={} {}",
                    "",
                    text(loop_.label.as_ref()),
                    span(&loop_.span)
                )?;
                pattern(f, loop_.pattern.as_ref(), depth + 2)?;
                expression(f, loop_.iterable.as_ref(), depth + 2)?;
                self::block(f, &loop_.body, depth + 2)?;
            }
            Statement::While(loop_) => {
                if let Some(label) = &loop_.label {
                    writeln!(f, "{:indent$}While {}", "", text(Some(label)))?;
                } else {
                    writeln!(f, "{:indent$}While", "")?;
                }
                if let Some(value) = &loop_.pattern {
                    pattern(f, Some(value), depth + 2)?;
                }
                expression(f, loop_.condition.as_ref(), depth + 2)?;
                self::block(f, &loop_.body, depth + 2)?;
            }
            Statement::Assignment { target, value, .. } => {
                writeln!(f, "{:indent$}Assignment", "")?;
                expression(f, target.as_ref(), depth + 2)?;
                expression(f, value.as_ref(), depth + 2)?;
            }
            Statement::Expression { span: range, value } => {
                writeln!(f, "{:indent$}ExpressionStatement {}", "", span(range))?;
                expression(f, value.as_ref(), depth + 2)?;
            }
        }
    }
    if let Some(tail) = &block.tail {
        expression(f, Some(tail), depth + 1)?;
    }
    Ok(())
}

fn expression(f: &mut fmt::Formatter<'_>, expr: Option<&Expr>, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    match expr {
        Some(Expr::DefaultArgument(range)) => {
            writeln!(f, "{:indent$}DefaultArgument {}", "", span(range))
        }
        Some(Expr::Pipeline {
            span: range,
            left,
            stage,
        }) => {
            writeln!(f, "{:indent$}Pipeline {}", "", span(range))?;
            expression(f, Some(left), depth + 1)?;
            expression(f, Some(stage), depth + 1)
        }
        Some(Expr::Compose {
            span: range,
            left,
            stage,
        }) => {
            writeln!(f, "{:indent$}Compose {}", "", span(range))?;
            expression(f, Some(left), depth + 1)?;
            expression(f, Some(stage), depth + 1)
        }
        Some(Expr::Name(name)) => writeln!(f, "{:indent$}Name {}", "", text(Some(name))),
        Some(Expr::Integer(value)) => writeln!(f, "{:indent$}Integer {}", "", literal(value)),
        Some(Expr::Float(value)) => writeln!(f, "{:indent$}Float {}", "", literal(value)),
        Some(Expr::String(value)) => writeln!(f, "{:indent$}String {}", "", literal(value)),
        Some(Expr::Char(value)) => writeln!(f, "{:indent$}Char {}", "", literal(value)),
        Some(Expr::InterpolationText { span, index, .. }) => {
            writeln!(f, "{:indent$}InterpolationText #{index} {span:?}", "")
        }
        Some(Expr::Byte(value)) => writeln!(f, "{:indent$}Byte {}", "", literal(value)),
        Some(Expr::Bytes(value)) => writeln!(f, "{:indent$}Bytes {}", "", literal(value)),
        Some(Expr::TypedText {
            span: range,
            target,
            value,
        }) => writeln!(
            f,
            "{:indent$}TypedText {} {} {}",
            "",
            type_name(Some(target)),
            literal(value),
            span(range)
        ),
        Some(Expr::TypedLiteral {
            target,
            arguments: values,
            ..
        }) => {
            writeln!(f, "{:indent$}TypedLiteral {}", "", target.text)?;
            arguments(f, values, depth + 1)
        }
        Some(Expr::Collection {
            span: range,
            target,
            entries,
            items,
        }) => {
            let kind = if *entries {
                "EntryCollection"
            } else {
                "ElementCollection"
            };
            writeln!(f, "{:indent$}{kind} {}", "", span(range))?;
            if let Some(target) = target {
                writeln!(f, "{:indent$}  Target {}", "", type_name(Some(target)))?;
            }
            for item in items {
                if let Some(key) = &item.key {
                    writeln!(f, "{:indent$}  Key", "")?;
                    expression(f, Some(key), depth + 2)?;
                }
                expression(f, Some(&item.value), depth + 1)?;
            }
            Ok(())
        }
        Some(Expr::Boolean(value)) => writeln!(f, "{:indent$}Boolean {}", "", literal(value)),
        Some(Expr::Unit(range)) => writeln!(f, "{:indent$}Unit {}", "", span(range)),
        Some(Expr::Field { base, name, .. }) => {
            writeln!(f, "{:indent$}FieldAccess {}", "", text(Some(name)))?;
            expression(f, Some(base), depth + 1)
        }
        Some(Expr::VariantShorthand {
            name,
            arguments,
            span: range,
            ..
        }) => {
            writeln!(
                f,
                "{:indent$}VariantShorthand {} {}",
                "",
                text(Some(name)),
                span(range)
            )?;
            if let Some(arguments) = arguments {
                self::arguments(f, arguments, depth + 1)?;
            }
            Ok(())
        }
        Some(Expr::Construct {
            arguments: fields,
            span: range,
        }) => {
            writeln!(f, "{:indent$}FieldConstruction {}", "", span(range))?;
            arguments(f, fields, depth + 1)
        }
        Some(Expr::Borrow { target, .. }) => {
            writeln!(f, "{:indent$}Borrow", "")?;
            expression(f, Some(target), depth + 1)
        }
        Some(Expr::Jump {
            kind, label, value, ..
        }) => {
            if let Some(label) = label {
                writeln!(f, "{:indent$}{kind:?} {}", "", text(Some(label)))?;
            } else {
                writeln!(f, "{:indent$}{kind:?}", "")?;
            }
            if let Some(value) = value {
                expression(f, Some(value), depth + 1)?;
            }
            Ok(())
        }
        Some(Expr::Match {
            scrutinee, arms, ..
        }) => {
            writeln!(f, "{:indent$}Match", "")?;
            expression(f, Some(scrutinee), depth + 1)?;
            for arm in arms {
                writeln!(f, "{:indent$}  Arm", "")?;
                pattern(f, arm.pattern.as_ref(), depth + 2)?;
                if let Some(guard) = &arm.guard {
                    writeln!(f, "{:indent$}    Guard", "")?;
                    expression(f, Some(guard), depth + 3)?;
                }
                expression(f, arm.value.as_ref(), depth + 2)?;
            }
            Ok(())
        }
        Some(Expr::If {
            condition,
            pattern: condition_pattern,
            then_branch,
            else_branch,
            ..
        }) => {
            writeln!(f, "{:indent$}If", "")?;
            if let Some(value) = condition_pattern {
                pattern(f, Some(value), depth + 1)?;
            }
            expression(f, Some(condition), depth + 1)?;
            block(f, then_branch, depth + 1)?;
            if let Some(branch) = else_branch {
                block(f, branch, depth + 1)?;
            }
            Ok(())
        }
        Some(Expr::Block(value)) => block(f, value, depth),
        Some(Expr::Lambda {
            span: range,
            parameters,
            body,
            ..
        }) => {
            writeln!(f, "{:indent$}Lambda {}", "", span(range))?;
            for parameter in parameters {
                writeln!(
                    f,
                    "{:indent$}  Parameter {}",
                    "",
                    text(parameter.binding.as_ref())
                )?;
            }
            block(f, body, depth + 1)
        }
        Some(Expr::Dollar { span: range, kind }) => {
            writeln!(f, "{:indent$}Dollar {:?} {}", "", kind, span(range))
        }
        Some(Expr::Call {
            span: range,
            callee,
            arguments,
            type_arguments,
        }) => call_like(f, "Call", range, callee, type_arguments, arguments, depth),
        Some(Expr::PartialApply {
            span: range,
            callee,
            arguments,
            type_arguments,
        }) => call_like(
            f,
            "PartialApply",
            range,
            callee,
            type_arguments,
            arguments,
            depth,
        ),
        None => writeln!(f, "{:indent$}<missing expression>", ""),
    }
}

fn pattern(f: &mut fmt::Formatter<'_>, value: Option<&Pattern>, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    let Some(value) = value else {
        return writeln!(f, "{:indent$}<missing pattern>", "");
    };
    match &value.kind {
        PatternKind::Wildcard => writeln!(f, "{:indent$}WildcardPattern", "")?,
        PatternKind::Bind(name) => writeln!(f, "{:indent$}BindPattern {}", "", text(Some(name)))?,
        PatternKind::Path(name) => writeln!(f, "{:indent$}PathPattern {}", "", text(Some(name)))?,
        PatternKind::Unit => writeln!(f, "{:indent$}UnitPattern", "")?,
        PatternKind::Boolean(value) => writeln!(f, "{:indent$}BooleanPattern {value}", "")?,
        PatternKind::Integer(value) => {
            writeln!(f, "{:indent$}IntegerPattern {}", "", literal(value))?
        }
        PatternKind::String(value) => {
            writeln!(f, "{:indent$}StringPattern {}", "", literal(value))?
        }
        PatternKind::Constructor {
            name,
            shorthand,
            arguments,
            rest,
            ..
        } => {
            let prefix = if *shorthand { "." } else { "" };
            writeln!(
                f,
                "{:indent$}ConstructorPattern {prefix}{}",
                "",
                text(Some(name))
            )?;
            for argument in arguments.iter().flatten() {
                if let Some(label) = &argument.label {
                    writeln!(f, "{:indent$}  Label {}", "", text(Some(label)))?;
                }
                pattern(f, argument.pattern.as_ref(), depth + 2)?;
            }
            if *rest {
                writeln!(f, "{:indent$}  RestPattern", "")?;
            }
        }
    }
    if let Some(alias) = &value.alias {
        writeln!(f, "{:indent$}As {}", "", text(Some(alias)))?;
    }
    Ok(())
}

fn call_like(
    f: &mut fmt::Formatter<'_>,
    kind: &str,
    range: &Range<usize>,
    callee: &Option<Box<Expr>>,
    type_arguments: &Option<Vec<TypeName>>,
    arguments: &[Argument],
    depth: usize,
) -> fmt::Result {
    let indent = depth * 2;
    match callee.as_deref() {
        Some(Expr::Name(name)) => {
            writeln!(
                f,
                "{:indent$}{kind} {} {}",
                "",
                text(Some(name)),
                span(range)
            )?;
        }
        Some(callee) => {
            writeln!(f, "{:indent$}{kind} {}", "", span(range))?;
            expression(f, Some(callee), depth + 1)?;
        }
        None => writeln!(f, "{:indent$}{kind} <missing> {}", "", span(range))?,
    }
    let indent = indent + 2;
    for ty in type_arguments.iter().flatten() {
        writeln!(f, "{:indent$}TypeArgument {}", "", type_name(Some(ty)))?;
    }
    self::arguments(f, arguments, depth + 1)
}

fn arguments(f: &mut fmt::Formatter<'_>, arguments: &[Argument], depth: usize) -> fmt::Result {
    let indent = depth * 2;
    for arg in arguments {
        writeln!(
            f,
            "{:indent$}Argument label={} {}",
            "",
            arg.label.as_ref().map_or("_", |label| label.text.as_str()),
            span(&arg.span)
        )?;
        expression(f, arg.value.as_ref(), depth + 1)?;
    }
    Ok(())
}

fn text<'a>(value: Option<&'a Text>) -> impl Display + 'a {
    fmt::from_fn(move |f| match value {
        Some(value) => write!(f, "{} {}", value.text, span(&value.span)),
        None => f.write_str("<missing>"),
    })
}

fn literal(value: &Literal) -> impl Display + '_ {
    fmt::from_fn(move |f| write!(f, "{} {}", value.text, span(&value.span)))
}

fn effect_spec(spec: Option<&EffectSpec>) -> impl Display + '_ {
    fmt::from_fn(move |f| {
        let Some(spec) = spec else { return Ok(()) };
        if let Some(application) = &spec.application {
            return write!(
                f,
                "{}({})",
                application.operator.text, application.operand.text
            );
        }
        if let Some(projection) = &spec.projection {
            return write!(f, "{}", projection.text);
        }
        if spec.suspends {
            write!(f, "suspend")?;
        }
        if let Some(errors) = &spec.errors {
            if spec.suspends {
                write!(f, " ")?;
            }
            write!(f, "throws {}", type_name(Some(errors)))?;
        }
        Ok(())
    })
}

fn type_name<'a>(ty: Option<&'a TypeName>) -> impl Display + 'a {
    fmt::from_fn(move |f| match ty {
        Some(ty) => {
            match &ty.kind {
                TypeKind::EffectApplication(application) => {
                    write!(
                        f,
                        "{}({})",
                        application.operator.text, application.operand.text
                    )?;
                }
                TypeKind::Named {
                    name,
                    arguments,
                    associated,
                } => {
                    write!(f, "{}", name.text)?;
                    if !arguments.is_empty() || !associated.is_empty() {
                        f.write_str("<")?;
                        for (index, arg) in arguments.iter().enumerate() {
                            if index > 0 {
                                f.write_str(", ")?;
                            }
                            write!(f, "{}", type_name(Some(arg)))?;
                        }
                        for (index, (name, value)) in associated.iter().enumerate() {
                            if index > 0 || !arguments.is_empty() {
                                f.write_str(", ")?;
                            }
                            write!(f, "{}: ", name.text)?;
                            match value {
                                AssociatedArgument::Type(ty) => {
                                    write!(f, "{}", type_name(Some(ty)))?
                                }
                                AssociatedArgument::Effect(effects) => {
                                    write!(f, "{}", effect_spec(Some(effects)))?
                                }
                            }
                        }
                        f.write_str(">")?;
                    }
                }
                TypeKind::Function {
                    parameters,
                    return_type,
                    error_type,
                    effects,
                    ..
                } => {
                    f.write_str("function(")?;
                    for (index, parameter) in parameters.iter().enumerate() {
                        if index > 0 {
                            f.write_str(", ")?;
                        }
                        match &parameter.external_label {
                            ParameterLabel::Named(label) => write!(f, "{} ", label.text)?,
                            ParameterLabel::Positional(_) => f.write_str("_ ")?,
                            ParameterLabel::Implicit => {}
                        }
                        if parameter.mutable {
                            f.write_str("var ")?;
                        }
                        if let Some(binding) = &parameter.binding {
                            write!(f, "{}", binding.text)?;
                        }
                        write!(f, ": {}", type_name(parameter.ty.as_ref()))?;
                    }
                    write!(f, ") -> {}", type_name(return_type.as_deref()))?;
                    if let Some(effects) = effects {
                        write!(f, " effects {}", effect_spec(Some(effects)))?;
                    } else if let Some(error) = error_type {
                        write!(f, " throws {}", type_name(Some(error)))?;
                    }
                }
                TypeKind::Union { members } => {
                    for (index, member) in members.iter().enumerate() {
                        if index > 0 {
                            f.write_str(" | ")?;
                        }
                        write!(f, "{}", type_name(Some(member)))?;
                    }
                }
            }
            write!(f, " {}", span(&ty.span))
        }
        None => f.write_str("<missing>"),
    })
}

fn span(range: &Range<usize>) -> impl Display + '_ {
    fmt::from_fn(|f| write!(f, "[{}..{}]", range.start, range.end))
}
