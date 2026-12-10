use std::{env, fmt::Write as _, fs, path::PathBuf};

use serde::Deserialize;

#[derive(Deserialize)]
struct NodeType {
    #[serde(rename = "type")]
    kind: String,
    named: bool,
    #[serde(default)]
    children: Option<Children>,
}

#[derive(Deserialize)]
struct Children {
    types: Vec<ChildType>,
}

#[derive(Deserialize)]
struct ChildType {
    #[serde(rename = "type")]
    kind: String,
    named: bool,
}

fn main() {
    let path = "../tree-sitter-nieve/src/node-types.json";
    println!("cargo:rerun-if-changed={path}");
    let text = fs::read_to_string(path).expect("read the grammar's node types");
    let nodes: Vec<NodeType> = serde_json::from_str(&text).expect("parse the grammar's node types");
    let root = nodes
        .iter()
        .find(|node| node.named && node.kind == "source_file")
        .expect("the grammar declares `source_file`");
    let mut items: Vec<_> = root
        .children
        .as_ref()
        .expect("`source_file` has children")
        .types
        .iter()
        .filter(|child| child.named)
        .map(|child| child.kind.as_str())
        .collect();
    items.sort_unstable();
    let mut generated = String::from(
        "/// The node kinds a source file holds directly, generated from the grammar's\n\
         /// `node-types.json`.\n\
         pub const TOP_LEVEL_ITEMS: &[&str] = &[\n",
    );
    for item in items {
        writeln!(generated, "    {item:?},").unwrap();
    }
    generated.push_str("];\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(out.join("top_level_items.rs"), generated).expect("write the top-level item list");
    manifest_schema(&out);
}

/// Generate the manifest reader's schema from the declarations in `nv/lang/project.nv`.
///
/// Package discovery reads `package.nv` before any analysis exists, so it cannot evaluate the
/// declared attributes. Instead the parameter lists, enum cases and source constructors are read
/// from the bundled declarations here, and `project.rs` decodes manifests against that table.
fn manifest_schema(out: &std::path::Path) {
    use tree_sitter::{Node, Parser};

    let path = "../nieve_core_lib/nv/src/lang/project.nv";
    println!("cargo:rerun-if-changed={path}");
    let source = fs::read_to_string(path).expect("read the manifest declarations");
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_nieve::LANGUAGE.into())
        .expect("load the Nieve grammar");
    let tree = parser
        .parse(&source, None)
        .expect("parse the manifest declarations");
    let root = tree.root_node();
    assert!(
        !root.has_error(),
        "the manifest declarations must parse cleanly"
    );
    let text = |node: Node<'_>| source[node.byte_range()].to_owned();
    let role = |node: Node<'_>| -> Option<String> {
        let mut cursor = node.walk();
        node.named_children(&mut cursor)
            .filter(|child| child.kind() == "annotation")
            .find(|annotation| {
                annotation
                    .child_by_field_name("name")
                    .is_some_and(|name| text(name) == "compiler::lang")
            })
            .and_then(|annotation| {
                let value = annotation
                    .child_by_field_name("arguments")?
                    .named_child(0)?
                    .child_by_field_name("value")?;
                Some(text(value).trim_matches('"').to_owned())
            })
    };
    let mut cursor = root.walk();
    let items: Vec<Node<'_>> = root.named_children(&mut cursor).collect();
    let mut name_types = Vec::new();
    let mut enums = Vec::new();
    let mut constructors = Vec::new();
    let mut attributes = Vec::new();
    for item in &items {
        let name = item.child_by_field_name("name").map(text);
        match item.kind() {
            "type_declaration" if role(*item).as_deref() == Some("project_name") => {
                name_types.extend(name);
            }
            "enum_declaration" => {
                let mut cursor = item.walk();
                let cases: Vec<String> = item
                    .named_children(&mut cursor)
                    .filter(|child| child.kind() == "enum_variant")
                    .filter_map(|variant| variant.child_by_field_name("name").map(text))
                    .collect();
                enums.push((name.expect("a named enum"), cases));
            }
            "function_declaration" => {
                let returns = item.child_by_field_name("return_type").map(text);
                let case = item
                    .child_by_field_name("body")
                    .and_then(|body| body.child_by_field_name("tail"))
                    .filter(|tail| tail.kind() == "variant_shorthand")
                    .and_then(|tail| tail.child_by_field_name("name"))
                    .map(text);
                if let (Some(name), Some(returns), Some(case)) = (name, returns, case) {
                    constructors.push((name, returns, case));
                }
            }
            "attribute_declaration" => {
                let role = role(*item).expect("a manifest attribute declares its role");
                let parameters = item
                    .child_by_field_name("parameters")
                    .expect("a manifest attribute declares parameters");
                let mut cursor = parameters.walk();
                let parameters: Vec<_> = parameters
                    .named_children(&mut cursor)
                    .filter(|parameter| parameter.kind() == "parameter")
                    .map(|parameter| {
                        let binding = text(parameter.child_by_field_name("binding").unwrap());
                        let label = match parameter.child_by_field_name("external_label") {
                            Some(label) if label.kind() == "_" => None,
                            Some(label) => Some(text(label)),
                            None => Some(binding),
                        };
                        let ty = parameter.child_by_field_name("type").unwrap();
                        let ty_name = text(ty.child_by_field_name("name").unwrap());
                        let element = ty
                            .child_by_field_name("arguments")
                            .and_then(|arguments| arguments.named_child(0))
                            .and_then(|element| element.child_by_field_name("name"))
                            .map(text);
                        let default = parameter.child_by_field_name("default").is_some();
                        (label, ty_name, element, default)
                    })
                    .collect();
                attributes.push((role, name.expect("a named attribute"), parameters));
            }
            _ => {}
        }
    }
    let constant_name = |role: &str| {
        role.strip_prefix("project_")
            .expect("manifest attribute roles start with project_")
            .to_uppercase()
    };
    let mut generated = String::from(
        "// Generated by build.rs from nv/lang/project.nv. Do not edit.\n\n\
         /// The bundled module that declares the manifest attributes.\n\
         pub(crate) const MODULE: &str = \"lang::project\";\n\n",
    );
    for (name, cases) in &enums {
        let rust = format!("Project{name}");
        writeln!(
            generated,
            "/// A case of the manifest enum `{name}`.\n\
             #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n\
             pub enum {rust} {{"
        )
        .unwrap();
        for case in cases {
            writeln!(generated, "    {case},").unwrap();
        }
        writeln!(
            generated,
            "}}\n\nimpl {rust} {{\n    pub(crate) const CASES: &[(&str, Self)] = &["
        )
        .unwrap();
        for case in cases {
            writeln!(generated, "        ({case:?}, Self::{case}),").unwrap();
        }
        generated.push_str("    ];\n\n    #[allow(dead_code)]\n    pub(crate) const CONSTRUCTORS: &[(&str, Self)] = &[\n");
        for (function, returns, case) in &constructors {
            if returns == name {
                writeln!(generated, "        ({function:?}, Self::{case}),").unwrap();
            }
        }
        generated.push_str("    ];\n}\n\n");
    }
    for (role, name, parameters) in &attributes {
        let constant = constant_name(role);
        writeln!(
            generated,
            "/// The declared signature of `project::{name}`.\n\
             pub(crate) const {constant}: Attribute = Attribute {{\n    name: {name:?},\n    parameters: &["
        )
        .unwrap();
        for (label, ty, element, default) in parameters {
            let kind = if name_types.contains(ty) {
                "Kind::Name".to_owned()
            } else if let Some(element) = element.as_ref().filter(|_| ty == "Vec") {
                format!("Kind::List({element:?})")
            } else if enums.iter().any(|(name, _)| name == ty) {
                format!("Kind::Case({ty:?})")
            } else {
                panic!("unsupported manifest parameter type {ty}")
            };
            writeln!(
                generated,
                "        Parameter {{ label: {label:?}, kind: {kind}, default: {default} }},"
            )
            .unwrap();
        }
        generated.push_str("    ],\n};\n\n");
    }
    generated.push_str("pub(crate) const ATTRIBUTES: &[Attribute] = &[");
    for (role, ..) in &attributes {
        write!(generated, "{}, ", constant_name(role)).unwrap();
    }
    generated.push_str("];\n");
    fs::write(out.join("manifest_schema.rs"), generated).expect("write the manifest schema");
}
