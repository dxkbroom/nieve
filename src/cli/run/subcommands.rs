//! Project `#[cli::subcommands]` enums and `#[cli::args]` / flatten / global structs.

use std::collections::HashMap;

use nieve_analysis::ast::{
    self, Annotation, AnnotationContent, EnumPayload, Expr, TypeKind, TypeName,
};
use nieve_session::RunValue;
use usage::parse::{ParseOutput, ParseValue};
use usage::{SpecArg, SpecArgBuilder, SpecCommand, SpecFlag, SpecFlagBuilder};

use super::cli_spec::{annotation_named, doc_help_from_annotations, kebab, literal_default, snake};

#[derive(Clone, Debug, Default)]
pub(super) struct TypeIndex {
    pub(super) enums: HashMap<String, EnumInfo>,
    pub(super) structs: HashMap<String, StructInfo>,
}

#[derive(Clone, Debug)]
pub(super) struct EnumInfo {
    pub(super) subcommands: bool,
    pub(super) variants: Vec<VariantInfo>,
}

#[derive(Clone, Debug)]
pub(super) struct VariantInfo {
    pub(super) name: String,
    pub(super) default: bool,
    pub(super) alias: Option<String>,
    pub(super) help: Option<String>,
    pub(super) payload: VariantPayloadInfo,
}

#[derive(Clone, Debug)]
pub(super) enum VariantPayloadInfo {
    Unit,
    Struct(String),
    Named(Vec<FieldInfo>),
}

#[derive(Clone, Debug)]
pub(super) struct StructInfo {
    pub(super) fields: Vec<FieldInfo>,
}

#[derive(Clone, Debug)]
pub(super) struct FieldInfo {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) positional: bool,
    pub(super) flatten: bool,
    pub(super) subcommand: bool,
    pub(super) short: Option<char>,
    pub(super) help: Option<String>,
    pub(super) default: Option<RunValue>,
}

impl TypeIndex {
    pub(super) fn from_ast(ast: &ast::SourceFile, source: &str) -> Self {
        let mut index = Self::default();
        for item in &ast.enums {
            let Some(name) = item.name.as_ref() else {
                continue;
            };
            let variants = item.variants.iter().filter_map(variant_info).collect();
            index.enums.insert(
                name.text.to_string(),
                EnumInfo {
                    subcommands: annotation_named(&item.annotations, "subcommands"),
                    variants,
                },
            );
        }
        for item in &ast.structs {
            let Some(name) = item.name.as_ref() else {
                continue;
            };
            let fields = item
                .fields
                .iter()
                .filter_map(|field| field_info(field, source))
                .collect();
            index
                .structs
                .insert(name.text.to_string(), StructInfo { fields });
        }
        index
    }

    pub(super) fn is_subcommand_enum(&self, name: &str) -> bool {
        self.enums.get(name).is_some_and(|info| info.subcommands)
    }
}

fn variant_info(variant: &ast::EnumVariant) -> Option<VariantInfo> {
    let name = variant.name.as_ref()?.text.to_string();
    let payload = match &variant.payload {
        EnumPayload::Unit => VariantPayloadInfo::Unit,
        EnumPayload::Positional(Some(ty)) => VariantPayloadInfo::Struct(type_name_text(ty)?),
        EnumPayload::Positional(None) => VariantPayloadInfo::Unit,
        EnumPayload::Named(fields) => VariantPayloadInfo::Named(
            fields
                .iter()
                .filter_map(|field| {
                    Some(FieldInfo {
                        name: field.name.as_ref()?.text.to_string(),
                        ty: type_name_text(field.ty.as_ref()?)?,
                        positional: annotation_named(&field.annotations, "arg"),
                        flatten: false,
                        subcommand: annotation_named(&field.annotations, "subcommand"),
                        short: cli_short_from(&field.annotations),
                        help: doc_help_from_annotations(&field.annotations),
                        default: None,
                    })
                })
                .collect(),
        ),
    };
    Some(VariantInfo {
        name,
        default: annotation_named(&variant.annotations, "default"),
        alias: annotation_string(&variant.annotations, "alias"),
        help: doc_help_from_annotations(&variant.annotations),
        payload,
    })
}

fn field_info(field: &ast::Field, source: &str) -> Option<FieldInfo> {
    Some(FieldInfo {
        name: field.name.as_ref()?.text.to_string(),
        ty: type_name_text(field.ty.as_ref()?)?,
        positional: annotation_named(&field.annotations, "arg"),
        flatten: annotation_named(&field.annotations, "flatten"),
        subcommand: annotation_named(&field.annotations, "subcommand"),
        short: cli_short_from(&field.annotations),
        help: doc_help_from_annotations(&field.annotations),
        default: field
            .default
            .as_ref()
            .map(|expr| literal_default(expr, source))
            .transpose()
            .ok()
            .flatten(),
    })
}

pub(super) fn type_name_text(ty: &TypeName) -> Option<String> {
    match &ty.kind {
        TypeKind::Named {
            name, arguments, ..
        } if arguments.is_empty() => Some(name.text.to_string()),
        TypeKind::Named {
            name, arguments, ..
        } if name.text.as_str() == "Option" => {
            let inner = type_name_text(arguments.first()?)?;
            Some(format!("Option<{inner}>"))
        }
        TypeKind::Named {
            name, arguments, ..
        } if matches!(name.text.as_str(), "Vec" | "List") => {
            let inner = type_name_text(arguments.first()?)?;
            Some(format!("{}<{inner}>", name.text))
        }
        _ => None,
    }
}

fn annotation_string(annotations: &[Annotation], leaf: &str) -> Option<String> {
    for annotation in annotations {
        let name = annotation.name.text.as_str();
        if name != leaf && !name.ends_with(&format!("::{leaf}")) {
            continue;
        }
        match &annotation.content {
            AnnotationContent::String(literal) => {
                return Some(literal.text.as_str().trim_matches('"').to_owned());
            }
            AnnotationContent::Arguments(arguments) => {
                let Expr::String(literal) = arguments.first()?.value.as_ref()? else {
                    continue;
                };
                return Some(literal.text.as_str().trim_matches('"').to_owned());
            }
        }
    }
    None
}

fn cli_short_from(annotations: &[Annotation]) -> Option<char> {
    for annotation in annotations {
        let name = annotation.name.text.as_str();
        if name != "cli::short" && !name.ends_with("::short") && name != "short" {
            continue;
        }
        let text = match &annotation.content {
            AnnotationContent::String(literal) => literal.text.as_str(),
            AnnotationContent::Arguments(arguments) => {
                let Expr::String(literal) = arguments.first()?.value.as_ref()? else {
                    continue;
                };
                literal.text.as_str()
            }
        };
        return text
            .trim_matches('"')
            .trim()
            .chars()
            .next()
            .filter(|ch| ch.is_ascii_alphanumeric());
    }
    None
}

/// Build subcommands from a `#[cli::subcommands]` enum. Returns `(holder, default_name)`
/// where `holder.subcommands` is the projected map.
pub(super) fn project_subcommand_enum(
    index: &TypeIndex,
    enum_name: &str,
) -> Result<(SpecCommand, Option<String>), String> {
    let info = index
        .enums
        .get(enum_name)
        .ok_or_else(|| format!("unknown subcommand enum `{enum_name}`"))?;
    if !info.subcommands {
        return Err(format!(
            "enum `{enum_name}` is used as a subcommand slot but lacks `#[cli::subcommands]`"
        ));
    }
    let mut holder = SpecCommand::default();
    let mut default = None;
    for variant in &info.variants {
        let name = kebab(&snake(&variant.name));
        if variant.default {
            default = Some(name.clone());
        }
        let mut cmd = project_variant_command(index, variant)?;
        cmd.name = name.clone();
        cmd.full_cmd = vec![name.clone()];
        if let Some(alias) = &variant.alias {
            cmd.aliases = vec![alias.clone()];
        }
        if let Some(help) = &variant.help {
            cmd.help = Some(help.clone());
        }
        holder.subcommands.insert(name, cmd);
    }
    Ok((holder, default))
}

fn project_variant_command(
    index: &TypeIndex,
    variant: &VariantInfo,
) -> Result<SpecCommand, String> {
    let mut cmd = SpecCommand::default();
    match &variant.payload {
        VariantPayloadInfo::Unit => {}
        VariantPayloadInfo::Struct(struct_name) => {
            apply_struct_fields(index, struct_name, &mut cmd, false)?;
        }
        VariantPayloadInfo::Named(fields) => {
            apply_fields(index, fields, &mut cmd, false)?;
        }
    }
    Ok(cmd)
}

fn apply_struct_fields(
    index: &TypeIndex,
    struct_name: &str,
    cmd: &mut SpecCommand,
    global: bool,
) -> Result<(), String> {
    let info = index
        .structs
        .get(struct_name)
        .ok_or_else(|| format!("unknown struct `{struct_name}` for CLI args"))?;
    apply_fields(index, &info.fields, cmd, global)
}

fn apply_fields(
    index: &TypeIndex,
    fields: &[FieldInfo],
    cmd: &mut SpecCommand,
    global: bool,
) -> Result<(), String> {
    for field in fields {
        if field.flatten {
            apply_struct_fields(index, &field.ty, cmd, global)?;
            continue;
        }
        if field.subcommand {
            let (optional, enum_name) = match field.ty.strip_prefix("Option<") {
                Some(rest) => (true, rest.trim_end_matches('>').to_owned()),
                None => (false, field.ty.clone()),
            };
            let (holder, _default) = project_subcommand_enum(index, &enum_name)?;
            cmd.subcommands = holder.subcommands;
            cmd.subcommand_required = !optional;
            continue;
        }
        if field.positional {
            cmd.args.push(project_field_arg(field));
        } else {
            cmd.flags.push(project_field_flag(field, index, global)?);
        }
    }
    Ok(())
}

fn project_field_arg(field: &FieldInfo) -> SpecArg {
    let mut builder = SpecArgBuilder::new()
        .name(field.name.clone())
        .required(field.default.is_none());
    if let Some(help) = &field.help {
        builder = builder.help(help.clone());
    }
    if let Some(RunValue::String(default)) = &field.default {
        builder = builder.default_value(default.clone());
    }
    builder.build()
}

fn project_field_flag(
    field: &FieldInfo,
    index: &TypeIndex,
    global: bool,
) -> Result<SpecFlag, String> {
    match field.ty.as_str() {
        "Bool" => {
            let mut builder = SpecFlagBuilder::new()
                .name(field.name.clone())
                .long(kebab(&field.name));
            if let Some(letter) = field.short {
                builder = builder.short(letter);
            }
            if let Some(help) = &field.help {
                builder = builder.help(help.clone());
            }
            if global {
                builder = builder.global(true);
            }
            if let Some(RunValue::Bool(true)) = field.default {
                builder = builder
                    .default_value("true")
                    .negate(format!("--no-{}", kebab(&field.name)));
            }
            Ok(builder.build())
        }
        "String" | "Int" | "Option<String>" | "Vec<String>" | "List<String>" => {
            let arg = SpecArgBuilder::new().name(field.name.clone()).build();
            let mut builder = SpecFlagBuilder::new()
                .name(field.name.clone())
                .long(kebab(&field.name))
                .arg(arg);
            if let Some(letter) = field.short {
                builder = builder.short(letter);
            }
            if let Some(help) = &field.help {
                builder = builder.help(help.clone());
            }
            if global {
                builder = builder.global(true);
            }
            match field.ty.as_str() {
                "Vec<String>" | "List<String>" => {
                    builder = builder.var(true).var_min(0);
                }
                "Option<String>" => {}
                "String" | "Int" if field.default.is_none() => {
                    builder = builder.required(true);
                }
                _ => {}
            }
            match &field.default {
                Some(RunValue::String(default)) => {
                    builder = builder.default_value(default.clone());
                }
                Some(RunValue::Int(default)) => {
                    builder = builder.default_value(default.to_string());
                }
                Some(RunValue::Variant { name, .. }) if name == "None" => {}
                Some(RunValue::List(_)) => {}
                _ => {}
            }
            Ok(builder.build())
        }
        other => {
            if let Some(info) = index.enums.get(other) {
                let choices: Vec<_> = info.variants.iter().map(|v| snake(&v.name)).collect();
                let arg = SpecArgBuilder::new()
                    .name(field.name.clone())
                    .choices(choices)
                    .build();
                let mut builder = SpecFlagBuilder::new()
                    .name(field.name.clone())
                    .long(kebab(&field.name))
                    .arg(arg);
                if let Some(letter) = field.short {
                    builder = builder.short(letter);
                }
                if let Some(help) = &field.help {
                    builder = builder.help(help.clone());
                }
                if global {
                    builder = builder.global(true);
                }
                if let Some(RunValue::Variant { name, .. }) = &field.default {
                    builder = builder.default_value(snake(name));
                } else if field.default.is_none() {
                    builder = builder.required(true);
                }
                Ok(builder.build())
            } else {
                Err(format!(
                    "unsupported CLI field type `{other}` on `{}`",
                    field.name
                ))
            }
        }
    }
}

/// Apply a global / flattened struct parameter onto the root command.
pub(super) fn apply_struct_parameter(
    index: &TypeIndex,
    struct_name: &str,
    cmd: &mut SpecCommand,
    global: bool,
) -> Result<(), String> {
    apply_struct_fields(index, struct_name, cmd, global)
}

/// Bind a root-level struct parameter from the parse output.
pub(super) fn bind_struct_root(
    index: &TypeIndex,
    struct_name: &str,
    output: &ParseOutput,
) -> Result<RunValue, String> {
    bind_struct(index, struct_name, output, 0)
}

/// Reconstruct a subcommand enum value from the parse command chain.
///
/// `depth` is how many commands under the root belong to enclosing groups (0 at the root slot).
pub(super) fn bind_subcommand(
    index: &TypeIndex,
    enum_name: &str,
    output: &ParseOutput,
    optional: bool,
    depth: usize,
) -> Result<RunValue, String> {
    let info = index
        .enums
        .get(enum_name)
        .ok_or_else(|| format!("unknown subcommand enum `{enum_name}`"))?;
    let selected = match output.cmds.get(1 + depth) {
        Some(cmd) => cmd,
        None if optional => {
            return Ok(RunValue::Variant {
                owner: None,
                name: "None".into(),
                arguments: Vec::new(),
            });
        }
        None => {
            if let Some(default) = info.variants.iter().find(|variant| variant.default) {
                return bind_variant(index, default, output, depth);
            }
            return Err(format!("missing required subcommand for `{enum_name}`"));
        }
    };
    let variant = info
        .variants
        .iter()
        .find(|variant| kebab(&snake(&variant.name)) == selected.name)
        .ok_or_else(|| format!("unknown subcommand `{}`", selected.name))?;
    let value = bind_variant(index, variant, output, depth)?;
    if optional {
        Ok(RunValue::Variant {
            owner: None,
            name: "Some".into(),
            arguments: vec![(None, value)],
        })
    } else {
        Ok(value)
    }
}

fn bind_variant(
    index: &TypeIndex,
    variant: &VariantInfo,
    output: &ParseOutput,
    depth: usize,
) -> Result<RunValue, String> {
    match &variant.payload {
        VariantPayloadInfo::Unit => Ok(RunValue::Variant {
            owner: None,
            name: variant.name.clone(),
            arguments: Vec::new(),
        }),
        VariantPayloadInfo::Struct(struct_name) => {
            let record = bind_struct(index, struct_name, output, depth)?;
            Ok(RunValue::Variant {
                owner: None,
                name: variant.name.clone(),
                arguments: vec![(None, record)],
            })
        }
        VariantPayloadInfo::Named(fields) => {
            let mut arguments = Vec::new();
            for field in fields {
                let value = bind_field_value(index, field, output, depth)?;
                arguments.push((Some(field.name.clone()), value));
            }
            Ok(RunValue::Variant {
                owner: None,
                name: variant.name.clone(),
                arguments,
            })
        }
    }
}

fn bind_struct(
    index: &TypeIndex,
    struct_name: &str,
    output: &ParseOutput,
    depth: usize,
) -> Result<RunValue, String> {
    let info = index
        .structs
        .get(struct_name)
        .ok_or_else(|| format!("unknown struct `{struct_name}`"))?;
    let mut fields = Vec::new();
    for field in &info.fields {
        if field.flatten {
            let nested = bind_struct(index, &field.ty, output, depth)?;
            fields.push((field.name.clone(), nested));
            continue;
        }
        let value = bind_field_value(index, field, output, depth)?;
        fields.push((field.name.clone(), value));
    }
    Ok(RunValue::Record {
        name: struct_name.to_owned(),
        fields,
    })
}

fn bind_field_value(
    index: &TypeIndex,
    field: &FieldInfo,
    output: &ParseOutput,
    depth: usize,
) -> Result<RunValue, String> {
    if field.subcommand {
        let (optional, enum_name) = match field.ty.strip_prefix("Option<") {
            Some(rest) => (true, rest.trim_end_matches('>')),
            None => (false, field.ty.as_str()),
        };
        return bind_subcommand(index, enum_name, output, optional, depth + 1);
    }
    if field.positional {
        return match find_arg(output, &field.name) {
            Some(ParseValue::String(text)) => Ok(RunValue::String(text.clone())),
            None => field
                .default
                .clone()
                .ok_or_else(|| format!("missing required argument `{}`", field.name)),
            Some(other) => Err(format!(
                "internal: unexpected value for `{}`: {other:?}",
                field.name
            )),
        };
    }
    match field.ty.as_str() {
        "Bool" => match find_flag(output, &field.name) {
            Some(ParseValue::Bool(value)) => Ok(RunValue::Bool(*value)),
            Some(ParseValue::String(text)) => Ok(RunValue::Bool(text == "true")),
            None => Ok(field.default.clone().unwrap_or(RunValue::Bool(false))),
            Some(other) => Err(format!(
                "internal: unexpected value for `--{}`: {other:?}",
                kebab(&field.name)
            )),
        },
        "String" => match find_flag(output, &field.name) {
            Some(ParseValue::String(text)) => Ok(RunValue::String(text.clone())),
            None => field
                .default
                .clone()
                .ok_or_else(|| format!("missing required flag `--{}`", kebab(&field.name))),
            Some(other) => Err(format!(
                "internal: unexpected value for `--{}`: {other:?}",
                kebab(&field.name)
            )),
        },
        "Int" => match find_flag(output, &field.name) {
            Some(ParseValue::String(text)) => text
                .parse()
                .map(RunValue::Int)
                .map_err(|_| format!("invalid value `{text}` for `--{}`", kebab(&field.name))),
            None => field
                .default
                .clone()
                .ok_or_else(|| format!("missing required flag `--{}`", kebab(&field.name))),
            Some(other) => Err(format!(
                "internal: unexpected value for `--{}`: {other:?}",
                kebab(&field.name)
            )),
        },
        "Option<String>" => match find_flag(output, &field.name) {
            Some(ParseValue::String(text)) => Ok(RunValue::Variant {
                owner: None,
                name: "Some".into(),
                arguments: vec![(None, RunValue::String(text.clone()))],
            }),
            None => Ok(field.default.clone().unwrap_or(RunValue::Variant {
                owner: None,
                name: "None".into(),
                arguments: Vec::new(),
            })),
            Some(other) => Err(format!(
                "internal: unexpected value for `--{}`: {other:?}",
                kebab(&field.name)
            )),
        },
        "Vec<String>" | "List<String>" => match find_flag(output, &field.name) {
            Some(ParseValue::MultiString(texts)) => Ok(RunValue::List(
                texts.iter().cloned().map(RunValue::String).collect(),
            )),
            Some(ParseValue::String(text)) => {
                Ok(RunValue::List(vec![RunValue::String(text.clone())]))
            }
            None => Ok(field
                .default
                .clone()
                .unwrap_or_else(|| RunValue::List(Vec::new()))),
            Some(other) => Err(format!(
                "internal: unexpected value for `--{}`: {other:?}",
                kebab(&field.name)
            )),
        },
        other => {
            if let Some(info) = index.enums.get(other) {
                match find_flag(output, &field.name) {
                    Some(ParseValue::String(text)) => {
                        let choice = info
                            .variants
                            .iter()
                            .map(|v| snake(&v.name))
                            .find(|choice| choice.eq_ignore_ascii_case(text))
                            .ok_or_else(|| {
                                format!("invalid value `{text}` for `--{}`", kebab(&field.name))
                            })?;
                        let variant = info
                            .variants
                            .iter()
                            .find(|v| snake(&v.name) == choice)
                            .map(|v| v.name.clone())
                            .unwrap_or(choice);
                        Ok(RunValue::Variant {
                            owner: None,
                            name: variant,
                            arguments: Vec::new(),
                        })
                    }
                    None => field
                        .default
                        .clone()
                        .ok_or_else(|| format!("missing required flag `--{}`", kebab(&field.name))),
                    Some(other) => Err(format!(
                        "internal: unexpected value for `--{}`: {other:?}",
                        kebab(&field.name)
                    )),
                }
            } else {
                Err(format!(
                    "unsupported CLI field type `{other}` on `{}`",
                    field.name
                ))
            }
        }
    }
}

fn find_arg<'a>(output: &'a ParseOutput, name: &str) -> Option<&'a ParseValue> {
    output
        .args
        .iter()
        .find(|(arg, _)| arg.name == name)
        .map(|(_, value)| value)
}

fn find_flag<'a>(output: &'a ParseOutput, name: &str) -> Option<&'a ParseValue> {
    output
        .flags
        .iter()
        .find(|(flag, _)| flag.name == name)
        .map(|(_, value)| value)
}

#[derive(Clone, Debug)]
pub(super) struct CommandProjection {
    pub(super) holder: SpecCommand,
    pub(super) default: Option<String>,
    pub(super) targets: HashMap<Vec<String>, (String, Vec<FieldInfo>)>,
}

/// Collect `#[cli::command]` functions as a flat root command tree.
pub(super) fn project_command_functions(
    ast: &ast::SourceFile,
    source: &str,
) -> Result<Option<CommandProjection>, String> {
    let mut holder = SpecCommand::default();
    let mut targets = HashMap::new();
    let mut any = false;
    for function in &ast.functions {
        if !annotation_named(&function.annotations, "command") {
            continue;
        }
        let Some(name) = function.name.as_ref() else {
            continue;
        };
        let name_text = name.text.as_str();
        let path = command_path(&function.annotations).unwrap_or_else(|| vec![kebab(name_text)]);
        let leaf = path.last().cloned().unwrap_or_else(|| kebab(name_text));
        let mut cmd = SpecCommand::default();
        cmd.name = leaf.clone();
        cmd.full_cmd = path.clone();
        if let Some(help) = doc_help_from_annotations(&function.annotations) {
            cmd.help = Some(help);
        }
        let mut fields = Vec::new();
        for parameter in &function.parameters {
            let field = parameter_as_field(parameter, source)?;
            if field.positional {
                cmd.args.push(project_field_arg(&field));
            } else {
                // Command sugar has no type index for custom enums here.
                let empty = TypeIndex::default();
                cmd.flags.push(project_field_flag(&field, &empty, false)?);
            }
            fields.push(field);
        }
        targets.insert(path.clone(), (name_text.to_owned(), fields));
        insert_nested_map(&mut holder.subcommands, &path, cmd);
        any = true;
    }
    if any {
        Ok(Some(CommandProjection {
            holder,
            default: None,
            targets,
        }))
    } else {
        Ok(None)
    }
}

fn command_path(annotations: &[Annotation]) -> Option<Vec<String>> {
    for annotation in annotations {
        let name = annotation.name.text.as_str();
        if name != "cli::command" && !name.ends_with("::command") && name != "command" {
            continue;
        }
        let AnnotationContent::Arguments(arguments) = &annotation.content else {
            continue;
        };
        for argument in arguments {
            if argument
                .label
                .as_ref()
                .is_some_and(|label| label.text.as_str() == "path")
                && let Some(Expr::Collection { items, .. }) = argument.value.as_ref()
            {
                let mut path = Vec::new();
                for item in items {
                    if let Expr::String(literal) = &item.value {
                        path.push(literal.text.as_str().trim_matches('"').to_owned());
                    }
                }
                if !path.is_empty() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn parameter_as_field(parameter: &ast::Parameter, source: &str) -> Result<FieldInfo, String> {
    // `_ name` is positional; a bare `name:` (Implicit or Named) is a flag.
    let positional = matches!(parameter.external_label, ast::ParameterLabel::Positional(_));
    let name = parameter
        .binding
        .as_ref()
        .map(|name| name.text.to_string())
        .or_else(|| match &parameter.external_label {
            ast::ParameterLabel::Named(name) | ast::ParameterLabel::Positional(name) => {
                Some(name.text.to_string())
            }
            ast::ParameterLabel::Implicit => None,
        })
        .ok_or_else(|| "command parameter is missing a name".to_owned())?;
    let ty = parameter
        .ty
        .as_ref()
        .and_then(type_name_text)
        .ok_or_else(|| format!("command parameter `{name}` is missing a type"))?;
    Ok(FieldInfo {
        name,
        ty,
        positional,
        flatten: false,
        subcommand: false,
        short: cli_short_from(&parameter.annotations),
        help: doc_help_from_annotations(&parameter.annotations),
        default: parameter
            .default
            .as_ref()
            .map(|expr| literal_default(expr, source))
            .transpose()?,
    })
}

fn insert_nested_map(
    root: &mut indexmap::IndexMap<String, SpecCommand>,
    path: &[String],
    leaf: SpecCommand,
) {
    if path.is_empty() {
        return;
    }
    if path.len() == 1 {
        root.insert(path[0].clone(), leaf);
        return;
    }
    let head = &path[0];
    let entry = root.entry(head.clone()).or_insert_with(|| {
        let mut cmd = SpecCommand::default();
        cmd.name = head.clone();
        cmd.full_cmd = vec![head.clone()];
        cmd
    });
    insert_nested_map(&mut entry.subcommands, &path[1..], leaf);
}
