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
}
