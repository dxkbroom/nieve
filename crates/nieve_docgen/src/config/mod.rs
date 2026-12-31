mod modules;

use crate::Page;
use nieve_session::Session;
use psychoscript::{HostValue, Limits, Runtime};
use psychoscript_std::modules::{FsLoader, Modules};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Navigation {
    #[serde(default)]
    pub title: Option<String>,
    pub trees: Vec<Tree>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub id: String,
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Item {
    Group {
        title: String,
        #[serde(default)]
        expanded: bool,
        items: Vec<Item>,
    },
    Reference {
        id: String,
        #[serde(default)]
        label: Option<String>,
    },
    Rest,
}

// Use the same files and parsed ASTs as the CLI. A callable family has one ID,
// even if the declaration has several overloads.
fn catalog(root: &Path, pages: &[Page]) -> Result<Value, String> {
    let mut session = Session::new();
    let package = session.load_package(root).map_err(|e| e.to_string())?;
    let name = session.copo_name(package);
    let snapshot = session.snapshot();
    let mut modules = Vec::new();
    let mut declarations = BTreeMap::new();
    for &file in snapshot.package_files(package) {
        let path = snapshot.path(file).as_path();
        let relative = path
            .strip_prefix(root.join("src"))
            .map_err(|e| e.to_string())?
            .with_extension("");
        let module = format!(
            "{name}::{}",
            relative
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join("::")
        );
        let ast = snapshot
            .ast(file)
            .map_err(|_| "documentation query cancelled")?;
        let before = declarations.len();
        let mut add = |kind: &str, short: &str, owner: Option<&str>| {
            let id = format!("{}::{short}", owner.unwrap_or(&module));
            declarations.insert(
                id.clone(),
                json!({"id":id,"kind":kind,"name":short,"module":module,"owner":owner}),
            );
        };
        macro_rules! named {
            ($items:expr,$kind:literal) => {
                for item in $items.iter().filter(|i| i.public) {
                    if let Some(n) = &item.name {
                        add($kind, n.text.as_str(), None);
                    }
                }
            };
        }
        named!(ast.functions, "function");
        named!(ast.enums, "enum");
        named!(ast.structs, "struct");
        named!(ast.constants, "constant");
        for item in ast.traits.iter().filter(|i| i.public) {
            add("trait", item.name.text.as_str(), None);
        }
        for item in ast.types.iter().filter(|i| i.public) {
            add("type", item.name.text.as_str(), None);
        }
        for implementation in &ast.inherent_impls {
            if let Some((ty, _)) = implementation.target.named() {
                let owner = format!("{module}::{}", ty.text);
                for func in implementation.functions.iter().filter(|i| i.public) {
                    if let Some(n) = &func.name {
                        add("method", n.text.as_str(), Some(&owner));
                    }
                }
            }
        }
        if declarations.len() != before {
            modules
                .push(json!({"id":module,"name":relative.file_name().unwrap().to_string_lossy()}));
        }
    }
    let references=pages.iter().map(|p|json!({"id":p.metadata.id,"title":p.metadata.title,"description":p.metadata.description})).collect::<Vec<_>>();
    Ok(
        json!({"copo":{"name":name},"modules":modules,"declarations":declarations.into_values().collect::<Vec<_>>(),"references":references}),
    )
}

pub fn navigation(root: &Path, pages: &[Page]) -> Result<Navigation, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut nav = if root
        .join("docs.config.ts")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        let data = catalog(&root, pages)?;
        let limits = Limits {
            timeout_ms: Some(5000),
            max_steps: Some(500_000),
            max_output_bytes: Some(256 * 1024),
            ..Default::default()
        };
        let modules =
            Modules::new(modules::DocsLoader(FsLoader::in_root(&root))).with_limits(limits);
        let rt = Runtime::make()
            .extension(modules.clone())
            .globals(move |_| [("Catalog", HostValue::from_json(&data))])
            .limits(limits);
        let output = modules.run(
            &rt,
            "import config from './docs.config.ts'; return config;",
            "entry.ts",
            true,
        );
        let value = output
            .json()
            .map_err(|e| format!("docs.config.ts: {}", e.message))?;
        serde_json::from_value(value).map_err(|e| format!("docs.config.ts: {e}"))?
    } else {
        Navigation {
            title: None,
            trees: vec![Tree {
                id: "reference".into(),
                title: "Reference".into(),
                items: vec![Item::Rest],
            }],
        }
    };
    if nav.trees.is_empty() {
        return Err("docs.config.ts: expected at least one navigation tree".into());
    }
    let known: BTreeMap<_, _> = pages
        .iter()
        .map(|p| (p.metadata.id.as_str(), p.metadata.title.as_str()))
        .collect();
    for tree in &mut nav.trees {
        if tree.id.is_empty()
            || !tree
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || tree.title.trim().is_empty()
        {
            return Err(format!(
                "docs.config.ts: invalid navigation tree {}",
                tree.id
            ));
        }
        let mut placed = BTreeSet::new();
        validate(&mut tree.items, &known, &mut placed)?;
        let mut remaining = pages
            .iter()
            .filter(|p| !placed.contains(&p.metadata.id))
            .map(|p| Item::Reference {
                id: p.metadata.id.clone(),
                label: Some(p.metadata.title.clone()),
            })
            .collect::<Vec<_>>();
        expand(&mut tree.items, &mut remaining);
    }
    Ok(nav)
}

// Resolve explicit placements before expanding rest, even when rest occurs first.
fn validate(
    items: &mut [Item],
    known: &BTreeMap<&str, &str>,
    placed: &mut BTreeSet<String>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Reference { id, label } => {
                let title = known
                    .get(id.as_str())
                    .ok_or_else(|| format!("docs.config.ts: unknown authored reference {id}"))?;
                label.get_or_insert_with(|| title.to_string());
                placed.insert(id.clone());
            }
            Item::Group { items, .. } => validate(items, known, placed)?,
            Item::Rest => {}
        }
    }
    Ok(())
}

fn expand(items: &mut Vec<Item>, remaining: &mut Vec<Item>) {
    let mut result = Vec::new();
    for mut item in std::mem::take(items) {
        if matches!(item, Item::Rest) {
            result.append(remaining);
            continue;
        }
        if let Item::Group { items, .. } = &mut item {
            expand(items, remaining);
            if items.is_empty() {
                continue;
            }
        }
        result.push(item);
    }
    *items = result;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn bundled_config_queries_the_actual_copo() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../copos/nv");
        let pages = crate::reference(&root).unwrap();
        let nav = navigation(&root, &pages).unwrap();
        assert_eq!(nav.trees[0].id, "reference");
        assert_eq!(nav.trees[1].id, "errors");
        fn contains(items: &[Item], target: &str) -> bool {
            items.iter().any(|item| match item {
                Item::Reference { id, .. } => id == target,
                Item::Group { items, .. } => contains(items, target),
                Item::Rest => panic!("unexpanded rest"),
            })
        }
        for page in &pages {
            assert!(
                contains(&nav.trees[0].items, &page.metadata.id),
                "{}",
                page.metadata.id
            );
        }
    }

    #[test]
    fn typed_relative_default_exports_and_diagnostics() {
        let dir = std::env::temp_dir().join(format!("nv-nav-{}", std::process::id()));
        let root = dir.join("library");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("copo.nv"), "#![project::copo(example)]").unwrap();
        fs::write(root.join("src/lib.nv"), "pub fn hello() -> Int { 1 }").unwrap();
        let config = root.join("docs.config.ts");
        let part = root.join("tree.ts");
        fs::create_dir_all(root.join("navigation")).unwrap();
        fs::write(
            root.join("navigation/labels.ts"),
            "export const title: string = 'Learn'",
        )
        .unwrap();
        let pages = [Page {
            path: "start.mdx".into(),
            metadata: crate::Metadata {
                id: "example::start".into(),
                title: "Start".into(),
                description: "Introduction".into(),
                aliases: vec![],
            },
            blocks: vec![],
        }];
        let fallback = navigation(&root, &pages).unwrap();
        assert_eq!(fallback.trees[0].items.len(), 1);
        fs::write(
            &config,
            r#"
            import { defineConfig } from 'nieve:docs'
            import tree from './tree'
            import { title } from './navigation/labels'
            export default defineConfig({navigation:{ learn: tree(title) }})
        "#,
        )
        .unwrap();
        fs::write(
            &part,
            r#"
            import {query, rest, reference as page} from 'nieve:docs'
            export default (title: string) => ({
                title, items:[rest(),page(query.references()[0].id,{label:query.modules()[0].name})]
            })
        "#,
        )
        .unwrap();
        let nav = navigation(&root, &pages).unwrap();
        assert!(
            matches!(&nav.trees[0].items[..],[Item::Reference{label:Some(label),..}] if label=="lib")
        );
        fs::write(&part, "import x from './docs.config.ts'; export default x").unwrap();
        assert!(navigation(&root, &pages).is_err());
        fs::write(
            dir.join("outside.ts"),
            "export default title => ({title, items:[]})",
        )
        .unwrap();
        fs::write(&part, "import x from '../outside'; export default x").unwrap();
        assert!(navigation(&root, &pages).unwrap_err().contains("outside"));
        fs::write(&part, "import x from 'node:fs'; export default x").unwrap();
        assert!(
            navigation(&root, &pages)
                .unwrap_err()
                .contains("relative TypeScript")
        );
        fs::write(&part,"import {reference} from 'nieve:docs'; export default title => ({title,items:[reference('unknown')]})").unwrap();
        assert!(
            navigation(&root, &pages)
                .unwrap_err()
                .contains("unknown authored reference")
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
