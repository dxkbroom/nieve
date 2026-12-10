//! Project an entry function's signature to a usage spec and bind argv to typed values.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use nieve_analysis::ast::{self, Annotation, AnnotationContent, Expr};
use nieve_analysis::db::{FunctionSignature, ParameterSignature};
use nieve_session::RunValue;
use usage::docs::cli::render_help;
use usage::error::UsageErr;
use usage::parse::{ParseOutput, ParseValue};
use usage::{Spec, SpecArg, SpecArgBuilder, SpecFlag, SpecFlagBuilder, parse};

use super::subcommands::{
    FieldInfo, TypeIndex, apply_struct_parameter, bind_subcommand, project_command_functions,
    project_subcommand_enum,
};

/// How an entry's parameters become a CLI.
#[derive(Clone, Debug)]
pub(super) enum EntryCli {
    /// No parameters.
    Empty,
    /// Legacy `main(args: List<String>)`.
    ArgvList,
    /// Signature projected through usage-spec.
    Projected(Box<ProjectedCli>),
}

#[derive(Clone, Debug)]
pub(super) struct ProjectedCli {
    pub(super) spec: Spec,
    parameters: Vec<ProjectedParam>,
    types: TypeIndex,
    /// Flat `#[cli::command]` dispatch: command path → function name and parameters.
    commands: HashMap<Vec<String>, CommandTarget>,
}

#[derive(Clone, Debug)]
struct CommandTarget {
    entry: String,
    parameters: Vec<ProjectedParam>,
}

#[derive(Clone, Debug)]
struct ProjectedParam {
    name: String,
    kind: ParamKind,
    default: Option<RunValue>,
    choices: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ParamKind {
    PositionalString,
    PositionalEnum,
    FlagString,
    FlagBool,
    FlagInt,
    FlagEnum,
    OptionalString,
    StringList,
    /// Root `#[cli::subcommands]` enum parameter.
    Subcommand {
        enum_name: String,
        optional: bool,
    },
    /// Struct parameter projected as (possibly global) flags.
    StructFlags {
        struct_name: String,
        global: bool,
    },
}

#[derive(Debug)]
pub(super) enum BindOutcome {
    Values {
        values: Vec<RunValue>,
        /// When set, call this entry instead of the requested one (command sugar).
        entry: Option<String>,
    },
    Help(String),
    Error {
        message: String,
        synopsis: String,
    },
}

impl EntryCli {
    pub(super) fn from_signature(
        signature: &FunctionSignature,
        function: &ast::Function,
        ast: &ast::SourceFile,
        source: &str,
        bin: &str,
        enums: &HashMap<String, Vec<String>>,
    ) -> Result<Self, String> {
        if signature.parameters.is_empty() {
            // Flat `#[cli::command]` sugar: sibling command functions become the root tree and
            // `main` (or the named entry) is only a placeholder with no parameters.
            if let Some(projected) = project_command_functions(ast, source)? {
                let mut cmd = usage::SpecCommand::default();
                cmd.name = bin.to_owned();
                cmd.full_cmd = vec![bin.to_owned()];
                cmd.subcommands = projected.holder.subcommands;
                cmd.subcommand_required = projected.default.is_none();
                let mut spec = Spec::default();
                spec.bin = bin.to_owned();
                spec.name = bin.to_owned();
                spec.default_subcommand = projected.default;
                spec.cmd = cmd;
                let commands = projected
                    .targets
                    .into_iter()
                    .map(|(path, (entry, fields))| {
                        let parameters =
                            fields.into_iter().map(projected_param_from_field).collect();
                        (path, CommandTarget { entry, parameters })
                    })
                    .collect();
                return Ok(Self::Projected(Box::new(ProjectedCli {
                    spec,
                    parameters: Vec::new(),
                    types: TypeIndex::from_ast(ast, source),
                    commands,
                })));
            }
            return Ok(Self::Empty);
        }
        if is_argv_list(signature) {
            return Ok(Self::ArgvList);
        }
        let types = TypeIndex::from_ast(ast, source);
        let mut parameters = Vec::with_capacity(signature.parameters.len());
        let mut args = Vec::new();
        let mut flags = Vec::new();
        let mut subcommands = None;
        let mut default_subcommand = None;
        let mut subcommand_required = false;
        for (index, parameter) in signature.parameters.iter().enumerate() {
            let syntax = function.parameters.get(index);
            let projected = project_parameter(parameter, syntax, source, enums, &types)?;
            let short = syntax.and_then(cli_short);
            let help = syntax.and_then(|parameter| doc_help(parameter, source));
            match &projected.kind {
                ParamKind::PositionalString | ParamKind::PositionalEnum => {
                    let mut builder = SpecArgBuilder::new()
                        .name(projected.name.clone())
                        .required(projected.default.is_none());
                    if let Some(RunValue::String(default)) = &projected.default {
                        builder = builder.default_value(default.clone());
                    }
                    if !projected.choices.is_empty() {
                        builder = builder.choices(projected.choices.clone());
                    }
                    if let Some(help) = help {
                        builder = builder.help(help);
                    }
                    args.push(builder.build());
                }
                ParamKind::FlagBool => {
                    let mut builder = SpecFlagBuilder::new()
                        .name(projected.name.clone())
                        .long(kebab(&projected.name));
                    if let Some(letter) = short {
                        builder = builder.short(letter);
                    }
                    if let Some(help) = help {
                        builder = builder.help(help);
                    }
                    if let Some(RunValue::Bool(true)) = projected.default {
                        builder = builder
                            .default_value("true")
                            .negate(format!("--no-{}", kebab(&projected.name)));
                    }
                    flags.push(builder.build());
                }
                ParamKind::FlagString
                | ParamKind::FlagInt
                | ParamKind::FlagEnum
                | ParamKind::OptionalString
                | ParamKind::StringList => {
                    let mut arg = SpecArgBuilder::new().name(projected.name.clone());
                    if !projected.choices.is_empty() {
                        arg = arg.choices(projected.choices.clone());
                    }
                    let mut builder = SpecFlagBuilder::new()
                        .name(projected.name.clone())
                        .long(kebab(&projected.name))
                        .arg(arg.build());
                    if let Some(letter) = short {
                        builder = builder.short(letter);
                    }
                    if let Some(help) = help {
                        builder = builder.help(help);
                    }
                    match &projected.kind {
                        ParamKind::StringList => {
                            builder = builder.var(true).var_min(0);
                        }
                        ParamKind::OptionalString => {}
                        _ if projected.default.is_none() => {
                            builder = builder.required(true);
                        }
                        _ => {}
                    }
                    match (&projected.kind, &projected.default) {
                        (_, Some(RunValue::String(default))) => {
                            builder = builder.default_value(default.clone());
                        }
                        (_, Some(RunValue::Int(default))) => {
                            builder = builder.default_value(default.to_string());
                        }
                        (ParamKind::FlagEnum, Some(RunValue::Variant { name, .. })) => {
                            builder = builder.default_value(snake(name));
                        }
                        (ParamKind::OptionalString, Some(RunValue::Variant { name, .. }))
                            if name == "None" => {}
                        (_, Some(RunValue::List(_))) => {}
                        _ => {}
                    }
                    flags.push(builder.build());
                }
                ParamKind::Subcommand {
                    enum_name,
                    optional,
                } => {
                    let (holder, default) = project_subcommand_enum(&types, enum_name)?;
                    subcommands = Some(holder.subcommands);
                    default_subcommand = default;
                    subcommand_required = !optional && default_subcommand.is_none();
                }
                ParamKind::StructFlags {
                    struct_name,
                    global,
                } => {
                    // Applied after the root command shell exists.
                    let _ = (struct_name, global);
                }
            }
            parameters.push(projected);
        }
        let mut cmd = usage::SpecCommand::default();
        cmd.name = bin.to_owned();
        cmd.full_cmd = vec![bin.to_owned()];
        cmd.args = args;
        cmd.flags = flags;
        if let Some(subs) = subcommands {
            cmd.subcommands = subs;
            cmd.subcommand_required = subcommand_required;
        }
        for parameter in &parameters {
            if let ParamKind::StructFlags {
                struct_name,
                global,
            } = &parameter.kind
            {
                apply_struct_parameter(&types, struct_name, &mut cmd, *global)?;
            }
        }
        if let Some(about) = doc_help_from_annotations(&function.annotations, source) {
            cmd.help = Some(about);
        }
        let mut spec = Spec::default();
        spec.bin = bin.to_owned();
        spec.name = bin.to_owned();
        spec.default_subcommand = default_subcommand;
        spec.cmd = cmd;
        Ok(Self::Projected(Box::new(ProjectedCli {
            spec,
            parameters,
            types,
            commands: HashMap::new(),
        })))
    }

    pub(super) fn bind_argv(&self, bin: &str, argv: &[String]) -> BindOutcome {
        match self {
            Self::Empty => {
                if argv.is_empty() {
                    BindOutcome::Values {
                        values: Vec::new(),
                        entry: None,
                    }
                } else {
                    BindOutcome::Error {
                        message: format!("unexpected argument `{}`", argv[0]),
                        synopsis: format!("Usage: {bin}"),
                    }
                }
            }
            Self::ArgvList => BindOutcome::Values {
                values: vec![RunValue::List(
                    argv.iter().cloned().map(RunValue::String).collect(),
                )],
                entry: None,
            },
            Self::Projected(projected) => projected.bind(bin, argv),
        }
    }

    pub(super) fn to_kdl(&self, bin: &str) -> String {
        match self {
            Self::Projected(projected) => projected.spec.to_string(),
            Self::Empty => {
                let mut spec = Spec::default();
                spec.bin = bin.to_owned();
                spec.name = bin.to_owned();
                spec.cmd.name = bin.to_owned();
                spec.cmd.full_cmd = vec![bin.to_owned()];
                spec.to_string()
            }
            Self::ArgvList => {
                let mut spec = Spec::default();
                spec.bin = bin.to_owned();
                spec.name = bin.to_owned();
                spec.cmd.name = bin.to_owned();
                spec.cmd.full_cmd = vec![bin.to_owned()];
                spec.cmd.args = vec![
                    SpecArgBuilder::new()
                        .name("arguments")
                        .var(true)
                        .var_min(0)
                        .build(),
                ];
                spec.to_string()
            }
        }
    }
}

impl ProjectedCli {
    fn bind(&self, bin: &str, argv: &[String]) -> BindOutcome {
        if argv.iter().any(|word| word == "--help" || word == "-h") {
            return BindOutcome::Help(render_help(&self.spec, &self.spec.cmd, true));
        }
        let mut input = Vec::with_capacity(argv.len() + 1);
        input.push(bin.to_owned());
        input.extend(argv.iter().cloned());
        match parse(&self.spec, &input) {
            Ok(output) => {
                if !self.commands.is_empty() {
                    return self.bind_command(&output);
                }
                match values_from_parse(self, &output) {
                    Ok(values) => BindOutcome::Values {
                        values,
                        entry: None,
                    },
                    Err(message) => BindOutcome::Error {
                        message,
                        synopsis: synopsis(&self.spec),
                    },
                }
            }
            Err(error) => match error.downcast_ref::<UsageErr>() {
                Some(UsageErr::Help(help)) | Some(UsageErr::Version(help)) => {
                    BindOutcome::Help(help.clone())
                }
                _ => BindOutcome::Error {
                    message: error.to_string(),
                    synopsis: synopsis(&self.spec),
                },
            },
        }
    }

    fn bind_command(&self, output: &ParseOutput) -> BindOutcome {
        let path: Vec<String> = output
            .cmds
            .iter()
            .skip(1)
            .map(|cmd| cmd.name.clone())
            .collect();
        let Some(target) = self.commands.get(&path) else {
            return BindOutcome::Error {
                message: if path.is_empty() {
                    "missing required subcommand".to_owned()
                } else {
                    format!("unknown command `{}`", path.join(" "))
                },
                synopsis: synopsis(&self.spec),
            };
        };
        let mut cli = self.clone();
        cli.parameters = target.parameters.clone();
        match values_from_parse(&cli, output) {
            Ok(values) => BindOutcome::Values {
                values,
                entry: Some(target.entry.clone()),
            },
            Err(message) => BindOutcome::Error {
                message,
                synopsis: synopsis(&self.spec),
            },
        }
    }
}

fn synopsis(spec: &Spec) -> String {
    let help = render_help(spec, &spec.cmd, false);
    help.lines()
        .find(|line| line.starts_with("Usage:"))
        .map(|line| line.to_owned())
        .unwrap_or_else(|| format!("Usage: {}", spec.bin))
}

fn values_from_parse(cli: &ProjectedCli, output: &ParseOutput) -> Result<Vec<RunValue>, String> {
    let mut values = Vec::with_capacity(cli.parameters.len());
    for parameter in &cli.parameters {
        let value = match &parameter.kind {
            ParamKind::PositionalString | ParamKind::PositionalEnum => {
                match find_arg(output.args.iter(), &parameter.name) {
                    Some(ParseValue::String(text)) => match &parameter.kind {
                        ParamKind::PositionalEnum => enum_value(parameter, text)?,
                        _ => RunValue::String(text.clone()),
                    },
                    Some(other) => {
                        return Err(format!(
                            "internal: unexpected value for `{}`: {other:?}",
                            parameter.name
                        ));
                    }
                    None => parameter
                        .default
                        .clone()
                        .ok_or_else(|| format!("missing required argument `{}`", parameter.name))?,
                }
            }
            ParamKind::FlagBool => match find_flag(output.flags.iter(), &parameter.name) {
                Some(ParseValue::Bool(value)) => RunValue::Bool(*value),
                Some(ParseValue::String(text)) => RunValue::Bool(text == "true"),
                None => parameter.default.clone().unwrap_or(RunValue::Bool(false)),
                Some(other) => {
                    return Err(format!(
                        "internal: unexpected value for `--{}`: {other:?}",
                        kebab(&parameter.name)
                    ));
                }
            },
            ParamKind::FlagString | ParamKind::OptionalString => {
                match find_flag(output.flags.iter(), &parameter.name) {
                    Some(ParseValue::String(text)) => {
                        if matches!(parameter.kind, ParamKind::OptionalString) {
                            RunValue::Variant {
                                name: "Some".into(),
                                arguments: vec![(None, RunValue::String(text.clone()))],
                            }
                        } else {
                            RunValue::String(text.clone())
                        }
                    }
                    None if matches!(parameter.kind, ParamKind::OptionalString) => {
                        parameter.default.clone().unwrap_or(RunValue::Variant {
                            name: "None".into(),
                            arguments: Vec::new(),
                        })
                    }
                    None => parameter.default.clone().ok_or_else(|| {
                        format!("missing required flag `--{}`", kebab(&parameter.name))
                    })?,
                    Some(other) => {
                        return Err(format!(
                            "internal: unexpected value for `--{}`: {other:?}",
                            kebab(&parameter.name)
                        ));
                    }
                }
            }
            ParamKind::FlagInt => match find_flag(output.flags.iter(), &parameter.name) {
                Some(ParseValue::String(text)) => {
                    let number: i64 = text.parse().map_err(|_| {
                        format!("invalid value `{text}` for `--{}`", kebab(&parameter.name))
                    })?;
                    RunValue::Int(number)
                }
                None => parameter.default.clone().ok_or_else(|| {
                    format!("missing required flag `--{}`", kebab(&parameter.name))
                })?,
                Some(other) => {
                    return Err(format!(
                        "internal: unexpected value for `--{}`: {other:?}",
                        kebab(&parameter.name)
                    ));
                }
            },
            ParamKind::FlagEnum => match find_flag(output.flags.iter(), &parameter.name) {
                Some(ParseValue::String(text)) => enum_value(parameter, text)?,
                None => parameter.default.clone().ok_or_else(|| {
                    format!("missing required flag `--{}`", kebab(&parameter.name))
                })?,
                Some(other) => {
                    return Err(format!(
                        "internal: unexpected value for `--{}`: {other:?}",
                        kebab(&parameter.name)
                    ));
                }
            },
            ParamKind::StringList => match find_flag(output.flags.iter(), &parameter.name) {
                Some(ParseValue::MultiString(texts)) => {
                    RunValue::List(texts.iter().cloned().map(RunValue::String).collect())
                }
                Some(ParseValue::String(text)) => {
                    RunValue::List(vec![RunValue::String(text.clone())])
                }
                None => parameter
                    .default
                    .clone()
                    .unwrap_or_else(|| RunValue::List(Vec::new())),
                Some(other) => {
                    return Err(format!(
                        "internal: unexpected value for `--{}`: {other:?}",
                        kebab(&parameter.name)
                    ));
                }
            },
            ParamKind::Subcommand {
                enum_name,
                optional,
            } => bind_subcommand(&cli.types, enum_name, output, *optional, 0)?,
            ParamKind::StructFlags {
                struct_name,
                global: _,
            } => super::subcommands::bind_struct_root(&cli.types, struct_name, output)?,
        };
        values.push(value);
    }
    Ok(values)
}

fn enum_value(parameter: &ProjectedParam, text: &str) -> Result<RunValue, String> {
    let choice = parameter
        .choices
        .iter()
        .find(|choice| choice.eq_ignore_ascii_case(text))
        .ok_or_else(|| format!("invalid value `{text}` for `--{}`", kebab(&parameter.name)))?;
    let variant = parameter
        .choices
        .iter()
        .zip(parameter.choices.iter().map(|c| pascal_from_snake(c)))
        .find(|(snake, _)| *snake == choice)
        .map(|(_, pascal)| pascal)
        .unwrap_or_else(|| pascal_from_snake(choice));
    Ok(RunValue::Variant {
        name: variant,
        arguments: Vec::new(),
    })
}

fn find_arg<'a, I>(args: I, name: &str) -> Option<&'a ParseValue>
where
    I: IntoIterator<Item = (&'a Arc<SpecArg>, &'a ParseValue)>,
{
    args.into_iter()
        .find(|(arg, _)| arg.name == name)
        .map(|(_, value)| value)
}

fn find_flag<'a, I>(flags: I, name: &str) -> Option<&'a ParseValue>
where
    I: IntoIterator<Item = (&'a Arc<SpecFlag>, &'a ParseValue)>,
{
    flags
        .into_iter()
        .find(|(flag, _)| flag.name == name)
        .map(|(_, value)| value)
}

fn project_parameter(
    signature: &ParameterSignature,
    syntax: Option<&ast::Parameter>,
    source: &str,
    enums: &HashMap<String, Vec<String>>,
    types: &TypeIndex,
) -> Result<ProjectedParam, String> {
    let name = signature
        .binding
        .clone()
        .or_else(|| signature.label.clone())
        .ok_or_else(|| "entry parameter is missing a name".to_owned())?;
    let ty = signature
        .ty
        .as_deref()
        .ok_or_else(|| format!("parameter `{name}` is missing a type"))?;
    let positional = signature.label.is_none();
    let default = syntax
        .and_then(|parameter| parameter.default.as_ref())
        .map(|expr| literal_default(expr, source))
        .transpose()?;
    let global = syntax.is_some_and(|parameter| annotation_named(&parameter.annotations, "global"));
    if let Some(inner) = ty.strip_prefix("Option<") {
        let enum_name = inner.trim_end_matches('>');
        if types.is_subcommand_enum(enum_name) {
            return Ok(ProjectedParam {
                name,
                kind: ParamKind::Subcommand {
                    enum_name: enum_name.to_owned(),
                    optional: true,
                },
                default,
                choices: Vec::new(),
            });
        }
    }
    if types.is_subcommand_enum(ty) {
        return Ok(ProjectedParam {
            name,
            kind: ParamKind::Subcommand {
                enum_name: ty.to_owned(),
                optional: false,
            },
            default,
            choices: Vec::new(),
        });
    }
    if types.structs.contains_key(ty) {
        return Ok(ProjectedParam {
            name,
            kind: ParamKind::StructFlags {
                struct_name: ty.to_owned(),
                global,
            },
            default,
            choices: Vec::new(),
        });
    }
    let (kind, choices) = match (positional, ty) {
        (true, "String") => (ParamKind::PositionalString, Vec::new()),
        (false, "String") => (ParamKind::FlagString, Vec::new()),
        (false, "Bool") => (ParamKind::FlagBool, Vec::new()),
        (false, "Int") => (ParamKind::FlagInt, Vec::new()),
        (false, "Option<String>") => (ParamKind::OptionalString, Vec::new()),
        (false, "Vec<String>" | "List<String>") => (ParamKind::StringList, Vec::new()),
        (positional, other) => {
            if let Some(variants) = enums.get(other) {
                let choices = variants.iter().map(|name| snake(name)).collect();
                (
                    if positional {
                        ParamKind::PositionalEnum
                    } else {
                        ParamKind::FlagEnum
                    },
                    choices,
                )
            } else if positional {
                return Err(format!(
                    "unsupported positional entry type `{other}`; use String, a subcommand enum, or an enum"
                ));
            } else {
                return Err(format!(
                    "unsupported flag entry type `{other}`; use Bool, String, Int, Option<String>, Vec<String>, a struct, or an enum"
                ));
            }
        }
    };
    Ok(ProjectedParam {
        name,
        kind,
        default,
        choices,
    })
}

pub(super) fn literal_default(expr: &Expr, source: &str) -> Result<RunValue, String> {
    match expr {
        Expr::Boolean(literal) => Ok(RunValue::Bool(literal.text.as_str() == "true")),
        Expr::Integer(literal) => {
            let text = literal.text.as_str();
            text.parse::<i64>()
                .map(RunValue::Int)
                .map_err(|_| format!("entry default `{text}` is not a constant Int"))
        }
        Expr::String(literal) => {
            let raw = source
                .get(literal.span.clone())
                .ok_or_else(|| "entry default string is out of range".to_owned())?;
            Ok(RunValue::String(unescape_string_literal(raw)?))
        }
        Expr::VariantShorthand { name, .. } => Ok(RunValue::Variant {
            name: name.text.to_string(),
            arguments: Vec::new(),
        }),
        Expr::Collection { items, .. } if items.is_empty() => Ok(RunValue::List(Vec::new())),
        Expr::TypedLiteral {
            target, arguments, ..
        } if arguments.is_empty() => Ok(RunValue::Variant {
            name: target.text.to_string(),
            arguments: Vec::new(),
        }),
        _ => Err(
            "entry defaults must be constant Bool, Int, String, enum, or empty list literals"
                .to_owned(),
        ),
    }
}

fn unescape_string_literal(raw: &str) -> Result<String, String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'"' || bytes[bytes.len() - 1] != b'"' {
        return Err(format!("unsupported string literal `{raw}`"));
    }
    let mut out = String::new();
    let mut chars = raw[1..raw.len() - 1].chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some('"') => out.push('"'),
            Some(other) => {
                return Err(format!("unsupported escape `\\{other}` in entry default"));
            }
            None => return Err("unterminated escape in entry default".to_owned()),
        }
    }
    Ok(out)
}

fn cli_short(parameter: &ast::Parameter) -> Option<char> {
    for annotation in &parameter.annotations {
        let name = annotation.name.text.as_str();
        if name != "cli::short" && !name.ends_with("::short") && name != "short" {
            continue;
        }
        let text = match &annotation.content {
            AnnotationContent::String(literal) => literal.text.as_str(),
            AnnotationContent::Arguments(arguments) => {
                let Some(argument) = arguments.first() else {
                    continue;
                };
                match argument.value.as_ref() {
                    Some(Expr::String(literal)) => literal.text.as_str(),
                    _ => continue,
                }
            }
        };
        let letter = text.trim_matches('"').trim();
        if let Some(ch) = letter
            .chars()
            .next()
            .filter(|ch| ch.is_ascii_alphanumeric())
        {
            return Some(ch);
        }
    }
    None
}

fn doc_help(parameter: &ast::Parameter, source: &str) -> Option<String> {
    doc_help_from_annotations(&parameter.annotations, source)
}

pub(super) fn annotation_named(annotations: &[Annotation], leaf: &str) -> bool {
    annotations.iter().any(|annotation| {
        let name = annotation.name.text.as_str();
        name == leaf || name.ends_with(&format!("::{leaf}"))
    })
}

pub(super) fn doc_help_from_annotations(
    annotations: &[ast::Annotation],
    source: &str,
) -> Option<String> {
    for annotation in annotations {
        let name = annotation.name.text.as_str();
        if name != "meta::doc" && !name.ends_with("::doc") && name != "doc" {
            continue;
        }
        let AnnotationContent::Arguments(arguments) = &annotation.content else {
            continue;
        };
        let Some(argument) = arguments.first() else {
            continue;
        };
        let Some(expr) = argument.value.as_ref() else {
            continue;
        };
        if let Some(text) = markdown_doc_text(expr, source) {
            return Some(text);
        }
    }
    None
}

pub(super) fn markdown_doc_text(expr: &Expr, source: &str) -> Option<String> {
    match expr {
        Expr::TypedText { value, .. } => {
            let raw = source.get(value.span.clone())?;
            unescape_string_literal(raw).ok()
        }
        Expr::String(literal) => {
            let raw = source.get(literal.span.clone())?;
            unescape_string_literal(raw).ok()
        }
        Expr::TypedLiteral { arguments, .. } => {
            let argument = arguments.first()?;
            let Expr::String(literal) = argument.value.as_ref()? else {
                return None;
            };
            let raw = source.get(literal.span.clone())?;
            unescape_string_literal(raw).ok()
        }
        _ => None,
    }
}

fn projected_param_from_field(field: FieldInfo) -> ProjectedParam {
    let kind = if field.positional {
        ParamKind::PositionalString
    } else {
        match field.ty.as_str() {
            "Bool" => ParamKind::FlagBool,
            "Int" => ParamKind::FlagInt,
            "Option<String>" => ParamKind::OptionalString,
            "Vec<String>" | "List<String>" => ParamKind::StringList,
            _ => ParamKind::FlagString,
        }
    };
    ProjectedParam {
        name: field.name,
        kind,
        default: field.default,
        choices: Vec::new(),
    }
}

fn is_argv_list(signature: &FunctionSignature) -> bool {
    matches!(
        signature.parameters.as_slice(),
        [ParameterSignature {
            label: Some(_),
            ty: Some(ty),
            ..
        }] if ty == "List<String>"
    )
}

pub(super) fn kebab(name: &str) -> String {
    name.replace('_', "-")
}

pub(super) fn snake(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        if ch.is_uppercase() {
            if index > 0 {
                out.push('_');
            }
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn pascal_from_snake(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

pub(super) fn bin_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("script")
        .to_owned()
}

pub(super) fn find_entry_function<'a>(
    ast: &'a ast::SourceFile,
    entry: &str,
) -> Option<&'a ast::Function> {
    ast.functions.iter().find(|function| {
        function
            .name
            .as_ref()
            .is_some_and(|name| name.text == entry)
    })
}
