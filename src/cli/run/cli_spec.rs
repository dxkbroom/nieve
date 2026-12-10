//! Project an entry function's signature to a usage spec and bind argv to typed values.

use std::path::Path;
use std::sync::Arc;

use nieve_analysis::ast::{self, Expr};
use nieve_analysis::db::{FunctionSignature, ParameterSignature};
use nieve_session::RunValue;
use usage::docs::cli::render_help;
use usage::error::UsageErr;
use usage::parse::{ParseOutput, ParseValue};
use usage::{Spec, SpecArg, SpecArgBuilder, SpecFlag, SpecFlagBuilder, parse};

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
}

#[derive(Clone, Debug)]
struct ProjectedParam {
    name: String,
    kind: ParamKind,
    default: Option<RunValue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParamKind {
    PositionalString,
    FlagString,
    FlagBool,
    FlagInt,
}

#[derive(Debug)]
pub(super) enum BindOutcome {
    Values(Vec<RunValue>),
    Help(String),
    Error { message: String, synopsis: String },
}

impl EntryCli {
    pub(super) fn from_signature(
        signature: &FunctionSignature,
        function: &ast::Function,
        source: &str,
        bin: &str,
    ) -> Result<Self, String> {
        if signature.parameters.is_empty() {
            return Ok(Self::Empty);
        }
        if is_argv_list(signature) {
            return Ok(Self::ArgvList);
        }
        let mut parameters = Vec::with_capacity(signature.parameters.len());
        let mut args = Vec::new();
        let mut flags = Vec::new();
        for (index, parameter) in signature.parameters.iter().enumerate() {
            let projected = project_parameter(parameter, function.parameters.get(index), source)?;
            match projected.kind {
                ParamKind::PositionalString => {
                    let mut builder = SpecArgBuilder::new()
                        .name(projected.name.clone())
                        .required(projected.default.is_none());
                    if let Some(RunValue::String(default)) = &projected.default {
                        builder = builder.default_value(default.clone());
                    }
                    args.push(builder.build());
                }
                ParamKind::FlagBool => {
                    let mut builder = SpecFlagBuilder::new()
                        .name(projected.name.clone())
                        .long(kebab(&projected.name));
                    if let Some(RunValue::Bool(true)) = projected.default {
                        builder = builder
                            .default_value("true")
                            .negate(format!("--no-{}", kebab(&projected.name)));
                    }
                    flags.push(builder.build());
                }
                ParamKind::FlagString | ParamKind::FlagInt => {
                    let mut builder = SpecFlagBuilder::new()
                        .name(projected.name.clone())
                        .long(kebab(&projected.name))
                        .arg(SpecArgBuilder::new().name(projected.name.clone()).build());
                    match &projected.default {
                        Some(RunValue::String(default)) => {
                            builder = builder.default_value(default.clone());
                        }
                        Some(RunValue::Int(default)) => {
                            builder = builder.default_value(default.to_string());
                        }
                        Some(RunValue::Bool(_)) | Some(_) | None => {
                            if projected.default.is_none() {
                                builder = builder.required(true);
                            }
                        }
                    }
                    flags.push(builder.build());
                }
            }
            parameters.push(projected);
        }
        let mut cmd = usage::SpecCommand::default();
        cmd.name = bin.to_owned();
        cmd.full_cmd = vec![bin.to_owned()];
        cmd.args = args;
        cmd.flags = flags;
        let mut spec = Spec::default();
        spec.bin = bin.to_owned();
        spec.name = bin.to_owned();
        spec.cmd = cmd;
        Ok(Self::Projected(Box::new(ProjectedCli { spec, parameters })))
    }

    pub(super) fn bind_argv(&self, bin: &str, argv: &[String]) -> BindOutcome {
        match self {
            Self::Empty => {
                if argv.is_empty() {
                    BindOutcome::Values(Vec::new())
                } else {
                    BindOutcome::Error {
                        message: format!("unexpected argument `{}`", argv[0]),
                        synopsis: format!("Usage: {bin}"),
                    }
                }
            }
            Self::ArgvList => BindOutcome::Values(vec![RunValue::List(
                argv.iter().cloned().map(RunValue::String).collect(),
            )]),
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
            Ok(output) => match values_from_parse(self, &output) {
                Ok(values) => BindOutcome::Values(values),
                Err(message) => BindOutcome::Error {
                    message,
                    synopsis: synopsis(&self.spec),
                },
            },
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
        let value = match parameter.kind {
            ParamKind::PositionalString => {
                let bound = find_arg(output.args.iter(), &parameter.name);
                match bound {
                    Some(ParseValue::String(text)) => RunValue::String(text.clone()),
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
            ParamKind::FlagString => match find_flag(output.flags.iter(), &parameter.name) {
                Some(ParseValue::String(text)) => RunValue::String(text.clone()),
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
        };
        values.push(value);
    }
    Ok(values)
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
    let kind = match (positional, ty) {
        (true, "String") => ParamKind::PositionalString,
        (false, "String") => ParamKind::FlagString,
        (false, "Bool") => ParamKind::FlagBool,
        (false, "Int") => ParamKind::FlagInt,
        (true, other) => {
            return Err(format!(
                "unsupported positional entry type `{other}`; use `String` or `List<String>`"
            ));
        }
        (false, other) => {
            return Err(format!(
                "unsupported flag entry type `{other}`; use `Bool`, `String` or `Int`"
            ));
        }
    };
    if positional
        && matches!(
            kind,
            ParamKind::FlagBool | ParamKind::FlagInt | ParamKind::FlagString
        )
    {
        unreachable!("positional mapping only yields PositionalString");
    }
    if !positional && kind == ParamKind::PositionalString {
        unreachable!("flag mapping does not yield PositionalString");
    }
    Ok(ProjectedParam {
        name,
        kind,
        default,
    })
}

fn literal_default(expr: &Expr, source: &str) -> Result<RunValue, String> {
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
        _ => Err("entry defaults must be constant Bool, Int or String literals".to_owned()),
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

fn kebab(name: &str) -> String {
    name.replace('_', "-")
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
