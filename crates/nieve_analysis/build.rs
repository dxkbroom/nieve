use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

use nieve_syntax::ast::{AnnotationContent, TypeDeclaration};

fn main() {
    let mut display_names = BTreeMap::new();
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
}

fn annotation<'a>(ty: &'a TypeDeclaration, name: &str) -> Option<&'a str> {
    let annotation = ty.annotations.iter().find(|item| item.name.text == name)?;
    let AnnotationContent::String(value) = &annotation.content else {
        return None;
    };
    value.text.strip_prefix('"')?.strip_suffix('"')
}
