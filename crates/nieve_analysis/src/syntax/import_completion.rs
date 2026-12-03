use std::{
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::SymbolKind;

use super::{Completion, CompletionEdit, ParsedSource, call};

const DIRECTIVE: &str = "#![scope::import(";

pub(super) fn at<'a>(
    files: &[(&ParsedSource, &'a str)],
    file: usize,
    offset: usize,
    layout: Option<(&[PathBuf], &Path)>,
) -> Option<Vec<Completion<'a>>> {
    let (parsed, source) = files[file];
    let before = source.get(..offset)?;
    let after = source.get(offset..)?;
    if let Some(previous) = offset.checked_sub(1)
        && parsed
            .root()
            .descendant_for_byte_range(previous, offset)
            .is_some_and(|node| node.kind() == "comment")
    {
        return None;
    }
    let line = before.rsplit('\n').next()?.trim_start();
    if line.starts_with('#') && DIRECTIVE.starts_with(line) && line != DIRECTIVE {
        let end = offset
            + after
                .bytes()
                .take_while(|&byte| identifier(byte) || byte == b':')
                .count();
        let replacement = if source[end..].starts_with('(') {
            &DIRECTIVE[..DIRECTIVE.len() - 1]
        } else {
            DIRECTIVE
        };
        return Some(vec![item(
            "scope::import",
            "Import public members from a module",
            SymbolKind::Keyword,
            offset - line.len()..end,
            replacement,
        )]);
    }

    let start = before.rfind("#![")?;
    if !before[..start].rsplit('\n').next()?.trim().is_empty() {
        return None;
    }
    let remaining = before[start + 3..]
        .trim_start()
        .strip_prefix("scope")?
        .trim_start()
        .strip_prefix("::")?
        .trim_start()
        .strip_prefix("import")?
        .trim_start()
        .strip_prefix('(')?;
    if remaining.contains(']') || remaining.contains(')') {
        return None;
    }
    let range_end = offset + after.bytes().take_while(|&byte| identifier(byte)).count();
    let Some((path, selector)) = remaining.split_once(',') else {
        let fragment = remaining.trim_start();
        let (parent, prefix) = fragment.rsplit_once("::").unwrap_or(("", fragment));
        let prefix = prefix.trim_start();
        if !prefix.bytes().all(identifier) {
            return None;
        }
        let range = offset - prefix.len()..range_end;
        return Some(layout.map_or_else(Vec::new, |(paths, root)| {
            modules(
                paths,
                root,
                file,
                parent,
                prefix,
                range,
                source[range_end..].starts_with("::"),
            )
        }));
    };
    let selector = selector.trim_start();
    if let Some((label, list)) = selector.split_once(':')
        && matches!(label.trim_end(), "members" | "types")
        && let Some(list) = list.trim_start().strip_prefix('[')
    {
        let mut parts = list.split(',').map(str::trim_start);
        let prefix = parts.next_back()?;
        if !prefix.bytes().all(identifier) {
            return None;
        }
        let range = offset - prefix.len()..range_end;
        return Some(layout.map_or_else(Vec::new, |(paths, root)| {
            let mut items = members(
                files,
                paths,
                root,
                path.trim(),
                prefix,
                range,
                label.trim_end() == "types",
            );
            items.retain(|item| {
                !parts
                    .clone()
                    .any(|selected| selected.trim_end() == item.name)
            });
            items
        }));
    }
    let keywords = [
        ("members", "Select public functions to import"),
        ("types", "Select public types to import"),
    ];
    let mut items = Vec::new();
    for (name, detail) in keywords {
        if name.starts_with(selector) {
            let replacement = if source[range_end..].trim_start().starts_with(':') {
                name.to_owned()
            } else {
                format!("{name}: [")
            };
            items.push(item(
                name,
                detail,
                SymbolKind::Keyword,
                offset - selector.len()..range_end,
                &replacement,
            ));
        }
    }
    (!items.is_empty()).then_some(items)
}

fn identifier(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn name_segment(text: &str) -> bool {
    text.as_bytes()
        .first()
        .is_some_and(|&byte| byte == b'_' || byte.is_ascii_alphabetic())
        && text.bytes().all(identifier)
}

fn modules(
    paths: &[PathBuf],
    root: &Path,
    file: usize,
    parent: &str,
    prefix: &str,
    range: Range<usize>,
    separator_follows: bool,
) -> Vec<Completion<'static>> {
    let mut directory = root.to_owned();
    if !parent.is_empty() {
        for part in parent.split("::").map(str::trim) {
            if !name_segment(part) {
                return Vec::new();
            }
            directory.push(part);
        }
    }
    let mut candidates = BTreeMap::new();
    for (index, path) in paths.iter().enumerate() {
        if index == file {
            continue;
        }
        let Ok(relative) = path.strip_prefix(&directory) else {
            continue;
        };
        let mut components = relative.components();
        let Some(first) = components.next() else {
            continue;
        };
        let first = Path::new(first.as_os_str());
        let is_directory = components.next().is_some();
        let name = if is_directory {
            first.to_str()
        } else {
            first.file_stem().and_then(|stem| stem.to_str())
        };
        let Some(name) = name.filter(|name| name.starts_with(prefix) && name_segment(name)) else {
            continue;
        };
        let label = if is_directory {
            format!("{name}::")
        } else {
            name.to_owned()
        };
        let replacement = if separator_follows { name } else { &label };
        let detail = if is_directory {
            "Module path"
        } else {
            "Module"
        };
        let candidate = item(
            &label,
            detail,
            SymbolKind::Module,
            range.clone(),
            replacement,
        );
        candidates.insert(label, candidate);
    }
    candidates.into_values().collect()
}

fn members<'a>(
    files: &[(&ParsedSource, &'a str)],
    paths: &[PathBuf],
    root: &Path,
    module: &str,
    prefix: &str,
    range: Range<usize>,
    types: bool,
) -> Vec<Completion<'a>> {
    let mut path = root.to_owned();
    for part in module.split("::").map(str::trim) {
        if !name_segment(part) {
            return Vec::new();
        }
        path.push(part);
    }
    path.set_extension("nv");
    let Some(file) = paths.iter().position(|candidate| *candidate == path) else {
        return Vec::new();
    };
    let (parsed, source) = files[file];
    if types {
        let root = parsed.root();
        let mut cursor = root.walk();
        return root
            .named_children(&mut cursor)
            .filter(|node| {
                matches!(node.kind(), "struct_declaration" | "enum_declaration")
                    && node.child_by_field_name("visibility").is_some()
            })
            .filter_map(|declaration| {
                let name = source.get(declaration.child_by_field_name("name")?.byte_range())?;
                (!name.is_empty() && name.starts_with(prefix)).then(|| {
                    let (kind, keyword) = if declaration.kind() == "enum_declaration" {
                        (SymbolKind::Enum, "enum")
                    } else {
                        (SymbolKind::Struct, "struct")
                    };
                    let mut completion = item(name, "", kind, range.clone(), name);
                    completion.signature = format!("pub {keyword} {name}").into();
                    completion
                })
            })
            .collect();
    }
    let mut candidates = BTreeMap::new();
    for function in call::functions(parsed.root()) {
        if function.child_by_field_name("visibility").is_none() {
            continue;
        }
        let Some(name) = function
            .child_by_field_name("name")
            .and_then(|node| source.get(node.byte_range()))
            .filter(|name| !name.is_empty() && name.starts_with(prefix))
        else {
            continue;
        };
        if let Some(signature) = call::signature(function, source) {
            let completion = item(name, signature, SymbolKind::Reference, range.clone(), name);
            candidates.entry(name).or_insert(completion);
        }
    }
    candidates.into_values().collect()
}

fn item<'a>(
    name: &str,
    signature: &'a str,
    kind: SymbolKind,
    range: Range<usize>,
    replacement: &str,
) -> Completion<'a> {
    Completion {
        name: name.to_owned().into(),
        signature: signature.into(),
        kind,
        edit: Some(CompletionEdit {
            range,
            replacement: replacement.to_owned(),
            snippet: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use crate::test_support::Analyzed;

    #[test]
    fn completes_unfinished_imports_and_filters_private_members() {
        let cases = [
            ("#![s", "scope::import", "#![scope::import("),
            ("#![scope::import(net", "network::", "network::"),
            ("#![ scope :: import ( network :: p", "ports", "ports"),
            (
                "#![scope::import(network::ports, m",
                "members",
                "members: [",
            ),
            (
                "#![scope::import(network::ports, members: [ht",
                "https_port",
                "https_port",
            ),
            (
                "#![scope::import(network::ports, types: [C",
                "Color",
                "Color",
            ),
        ];
        let exports = indoc! {r#"
                pub function https_port() -> Int { 443 }
                function private_port() -> Int { 80 }
                pub enum Color {
                    Red,
                }
                enum Hidden {
                    Secret,
                }"#};
        for (input, label, replacement) in cases {
            let analyzed = Analyzed::package(
                &[
                    ("/app/package.nv", "#![project::package(app)]"),
                    ("/app/src/main.nv", input),
                    ("/app/src/network/ports.nv", exports),
                ],
                "/app",
            );
            let items = analyzed.completions(input.len());
            assert_eq!(items.len(), 1, "{input}");
            assert_eq!(items[0].name, label, "{input}");
            assert_eq!(items[0].edit.as_ref().unwrap().replacement, replacement);
        }
    }
}
