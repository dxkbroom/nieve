use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write,
    fs,
    path::PathBuf,
};

use nieve_syntax::ast::{
    Annotation, AnnotationContent, Argument, Expr, SourceFile, TypeDeclaration,
};

/// The domain directory of the declared diagnostics, below the bundled `lang` module.
const DIAGNOSTICS: &str = "lang::diagnostics::";
const LEVELS: [&str; 4] = ["Allow", "Warn", "Deny", "Error"];

fn main() {
    let mut display_names = BTreeMap::new();
    let mut diagnostics = Vec::new();
    for (module, source) in nieve_core_lib::SOURCES {
        let ast = nieve_syntax::parse(source)
            .unwrap_or_else(|error| panic!("nv::{module}: {error}"))
            .ast(source);
        let primitives: BTreeMap<_, _> = ast
            .types
            .iter()
            .filter_map(|ty| annotation(ty, "compiler::primitive").map(|hook| (ty.name.text, hook)))
            .collect();
        for (name, hook) in &primitives {
            display_names.insert((*hook).to_owned(), *name);
        }
        // Numeric diagnostics use the aliases the library designates for each number family.
        for ty in &ast.types {
            if matches!(
                annotation(ty, "compiler::lang"),
                Some("default_integer" | "default_fractional" | "preferred_unsigned")
            ) && let Some((target, [])) = ty.target.as_ref().and_then(|target| target.named())
                && let Some(hook) = primitives.get(&target.text)
            {
                display_names.insert((*hook).to_owned(), ty.name.text);
            }
        }
        if *module == "lang::diagnostic" {
            check_levels(&ast);
        }
        if let Some(domain) = module.strip_prefix(DIAGNOSTICS) {
            diagnostics.extend(declared_diagnostics(domain, &ast));
        } else {
            assert!(
                ast.diagnostics.is_empty(),
                "nv::{module}: diagnostics are declared under nv::{DIAGNOSTICS}<domain>"
            );
        }
    }

    let mut generated = String::from(
        "fn primitive_display_name(hook: &'static str) -> &'static str {\n    match hook {\n",
    );
    for (hook, name) in display_names {
        writeln!(generated, "        {hook:?} => {:?},", name.as_str()).unwrap();
    }
    generated.push_str("        _ => hook,\n    }\n}\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("primitive_display.rs"), generated).expect("write primitive display names");
    fs::write(out.join("code.rs"), codes(&diagnostics)).expect("write diagnostic codes");
}

fn annotation<'a>(ty: &'a TypeDeclaration, name: &str) -> Option<&'a str> {
    let annotation = ty.annotations.iter().find(|item| item.name.text == name)?;
    let AnnotationContent::String(value) = &annotation.content else {
        return None;
    };
    value.text.strip_prefix('"')?.strip_suffix('"')
}

struct Declared {
    domain: String,
    name: String,
    variant: String,
    level: &'static str,
    documentation: String,
}

fn check_levels(ast: &SourceFile) {
    let level = ast
        .enums
        .iter()
        .find(|item| item.name.as_ref().is_some_and(|name| name.text == "Level"))
        .expect("nv::lang::diagnostic declares `Level`");
    let variants: Vec<_> = level
        .variants
        .iter()
        .filter_map(|variant| variant.name.as_ref().map(|name| name.text.as_str()))
        .collect();
    assert_eq!(variants, LEVELS, "nv::lang::diagnostic::Level");
}

fn declared_diagnostics(domain: &str, ast: &SourceFile) -> Vec<Declared> {
    ast.diagnostics
        .iter()
        .map(|item| {
            let name = item.name.text.as_str();
            let path = format!("nv::{domain}::{name}");
            let argument = |attribute: &str| {
                let mut found = item.annotations.iter().filter(|annotation| {
                    annotation
                        .name
                        .text
                        .as_str()
                        .trim_start_matches("nv::lang::")
                        .trim_start_matches("nv::")
                        == attribute
                });
                let annotation = found
                    .next()
                    .unwrap_or_else(|| panic!("{path} needs `#[{attribute}(...)]`"));
                assert!(found.next().is_none(), "{path} repeats `{attribute}`");
                single_argument(annotation).unwrap_or_else(|| panic!("{path}: `{attribute}`"))
            };
            let level = match argument("diagnostic::level") {
                Expr::VariantShorthand { name, .. } => LEVELS
                    .into_iter()
                    .find(|level| *level == name.text.as_str())
                    .unwrap_or_else(|| panic!("{path}: unknown level `{}`", name.text)),
                _ => panic!("{path}: the level is a `Level` variant such as `.Error`"),
            };
            let documentation = match argument("meta::doc") {
                Expr::TypedLiteral {
                    target, arguments, ..
                } if target.text == "md" => match arguments.as_slice() {
                    [
                        Argument {
                            label: None,
                            value: Some(Expr::String(text)),
                            ..
                        },
                    ] => unescape(&text.text),
                    _ => panic!("{path}: the documentation is one `#:md` string"),
                },
                _ => panic!("{path}: the documentation is a `#:md` literal"),
            };
            Declared {
                domain: domain.to_owned(),
                name: name.to_owned(),
                variant: if domain == "semantic" {
                    camel(name)
                } else {
                    format!("{}{}", camel(domain), camel(name))
                },
                level,
                documentation,
            }
        })
        .collect()
}

fn single_argument(annotation: &Annotation) -> Option<&Expr> {
    let AnnotationContent::Arguments(arguments) = &annotation.content else {
        return None;
    };
    match arguments.as_slice() {
        [
            Argument {
                label: None,
                value: Some(value),
                ..
            },
        ] => Some(value),
        _ => None,
    }
}

fn unescape(literal: &str) -> String {
    let inner = literal
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .expect("a quoted string");
    let mut text = String::new();
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            text.push(match characters.next().expect("an escaped character") {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                '0' => '\0',
                'u' => {
                    assert_eq!(characters.next(), Some('{'), "a Unicode escape");
                    let digits: String = characters.by_ref().take_while(|&c| c != '}').collect();
                    let scalar = u32::from_str_radix(&digits, 16).expect("hexadecimal digits");
                    char::from_u32(scalar).expect("a Unicode scalar")
                }
                escaped => escaped,
            });
        } else {
            text.push(character);
        }
    }
    text
}

fn camel(snake: &str) -> String {
    snake
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect()
}

fn codes(declared: &[Declared]) -> String {
    let mut variants = BTreeSet::new();
    for item in declared {
        assert!(
            variants.insert(&item.variant),
            "two diagnostics map to `Code::{}`",
            item.variant
        );
    }
    let mut out = String::from(
        "/// A diagnostic the analyzer reports, one variant per `diagnostic` declaration in\n\
         /// `nv/src/lang/diagnostics/<domain>.nv`. Semantic codes are named after the declaration;\n\
         /// other domains prefix their name.\n\
         #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]\n\
         pub enum Code {\n",
    );
    for item in declared {
        for line in item.documentation.lines() {
            writeln!(out, "    /// {line}").unwrap();
        }
        writeln!(out, "    {},", item.variant).unwrap();
    }
    out.push_str("}\n\nimpl Code {\n    /// Every declared code, in declaration order.\n    pub const ALL: &[Self] = &[\n");
    for item in declared {
        writeln!(out, "        Self::{},", item.variant).unwrap();
    }
    out.push_str("    ];\n");
    let table = |out: &mut String, signature: &str, value: &dyn Fn(&Declared) -> String| {
        writeln!(out, "\n    {signature} {{\n        match self {{").unwrap();
        for item in declared {
            writeln!(
                out,
                "            Self::{} => {},",
                item.variant,
                value(item)
            )
            .unwrap();
        }
        out.push_str("        }\n    }\n");
    };
    table(
        &mut out,
        "/// The reported spelling, `nv::<domain>::<name>`.\n    pub const fn as_str(self) -> &'static str",
        &|item| format!("{:?}", format!("nv::{}::{}", item.domain, item.name)),
    );
    table(
        &mut out,
        "/// The declaring module below `nv::lang::diagnostics`.\n    pub const fn domain(self) -> &'static str",
        &|item| format!("{:?}", item.domain),
    );
    table(
        &mut out,
        "/// The declared name.\n    pub const fn name(self) -> &'static str",
        &|item| format!("{:?}", item.name),
    );
    table(
        &mut out,
        "/// The declared `#[diagnostic::level(...)]`.\n    pub const fn level(self) -> Level",
        &|item| format!("Level::{}", item.level),
    );
    table(
        &mut out,
        "/// The declared `#[meta::doc(...)]` Markdown.\n    pub const fn documentation(self) -> &'static str",
        &|item| format!("{:?}", item.documentation),
    );
    out.push_str(
        "\n    /// The code reported as `spelling`.\n    pub fn parse(spelling: &str) -> Option<Self> {\n        Some(match spelling {\n",
    );
    for item in declared {
        writeln!(
            out,
            "            {:?} => Self::{},",
            format!("nv::{}::{}", item.domain, item.name),
            item.variant
        )
        .unwrap();
    }
    out.push_str("            _ => return None,\n        })\n    }\n}\n");
    out
}
