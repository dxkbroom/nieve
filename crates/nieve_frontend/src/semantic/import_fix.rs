use std::{ops::Range, path::Path};

use crate::{
    Diagnostic, FileId, ModuleAnalysis, ParsedSource, analyze_package, ast::SourceFile, parse,
};

pub struct ImportFix {
    pub diagnostic: Diagnostic,
    pub name: String,
    pub module: String,
    pub offset: usize,
    pub insertion: String,
}

impl ModuleAnalysis<'_> {
    pub fn import_fixes(
        &self,
        files: &[(&ParsedSource, &str)],
        file: FileId,
        selection: Range<usize>,
    ) -> Vec<ImportFix> {
        let Some((paths, root)) = self.package_layout() else {
            return Vec::new();
        };
        let unresolved: Vec<_> = self
            .diagnostics(file)
            .iter()
            .filter(|diagnostic| {
                matches!(
                    diagnostic.code,
                    "nv::semantic::unknown_function" | "nv::semantic::unknown_name"
                ) && diagnostic.span.start <= selection.end
                    && selection.start <= diagnostic.span.end
            })
            .collect();
        if unresolved.is_empty() {
            return Vec::new();
        }
        let (parsed, source) = files[file.index()];
        let ast = parsed.ast(source);
        let mut fixes = Vec::new();
        for (target, (path, (parsed, text))) in paths.iter().zip(files).enumerate() {
            if target == file.index() {
                continue;
            }
            let Some(module) = module_name(root, path) else {
                continue;
            };
            let exports = parsed.ast(text);
            for diagnostic in &unresolved {
                let name = &source[diagnostic.span.clone()];
                if !exports.functions.iter().any(|function| {
                    function.public
                        && function
                            .name
                            .as_ref()
                            .is_some_and(|export| export.text == name)
                }) {
                    continue;
                }
                let (offset, insertion) = import_edit(&ast, source, &module, name);
                let mut updated = source.to_owned();
                updated.insert_str(offset, &insertion);
                let Ok(parsed) = parse(&updated) else {
                    continue;
                };
                let mut inputs = files.to_vec();
                inputs[file.index()] = (&parsed, &updated);
                let analysis = analyze_package(&inputs, paths.to_vec(), root);
                let use_offset = diagnostic.span.start + insertion.len();
                if analysis
                    .symbol_at(file, use_offset)
                    .is_some_and(|(defined_in, _)| defined_in.index() == target)
                {
                    fixes.push(ImportFix {
                        diagnostic: (*diagnostic).clone(),
                        name: name.to_owned(),
                        module: module.clone(),
                        offset,
                        insertion,
                    });
                }
            }
        }
        fixes.sort_by(|left, right| (&left.name, &left.module).cmp(&(&right.name, &right.module)));
        fixes
    }
}

fn module_name(root: &Path, path: &Path) -> Option<String> {
    let path = path.strip_prefix(root).ok()?.with_extension("");
    let parts = path
        .iter()
        .map(|component| {
            let name = component.to_str()?;
            let mut bytes = name.bytes();
            let first = bytes.next()?;
            ((first == b'_' || first.is_ascii_alphabetic())
                && bytes.all(|byte| byte == b'_' || byte.is_ascii_alphanumeric()))
            .then_some(name)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(parts.join("::"))
}

fn import_edit(ast: &SourceFile<'_>, source: &str, module: &str, name: &str) -> (usize, String) {
    for import in &ast.imports {
        if import
            .path
            .iter()
            .map(|part| part.text)
            .eq(module.split("::"))
            && let Some(last) = import.members.last()
        {
            return (last.span.end, format!(", {name}"));
        }
    }
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let statement = format!("#![scope::import({module}, members: [{name}])]{newline}");
    if let Some(first) = ast.imports.first() {
        return (first.span.start, statement);
    }
    let first = ast
        .functions
        .first()
        .map_or(0, |function| function.span.start);
    let line_start = source[..first].rfind('\n').map_or(0, |offset| offset + 1);
    if line_start > 0 && source[..line_start].trim().is_empty() {
        // The leading blank lines already separate the import from the first declaration.
        return (0, statement);
    }
    (line_start, format!("{statement}{newline}"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::{analyze_package, parse};

    #[test]
    fn suggests_only_public_imports_that_resolve_the_call() {
        let sources = [
            (
                "src/main.nv",
                "// Listener configuration\r\nfunction listener() -> Int { port(number: 443) }",
            ),
            (
                "src/network/port.nv",
                "pub function port(number: Int) -> Int { number }",
            ),
            (
                "src/private.nv",
                "function port(number: Int) -> Int { number }",
            ),
            (
                "src/other.nv",
                "pub function port(_ number: Int) -> Int { number }",
            ),
        ];
        let parsed: Vec<_> = sources
            .iter()
            .map(|(_, source)| parse(source).unwrap())
            .collect();
        let inputs: Vec<_> = parsed
            .iter()
            .zip(sources)
            .map(|(parsed, (_, source))| (parsed, source))
            .collect();
        let analysis = analyze_package(
            &inputs,
            sources.iter().map(|(path, _)| (*path).into()).collect(),
            Path::new("src"),
        );
        let source = sources[0].1;
        let cursor = source.find("port(").unwrap() + 1;
        let fixes = analysis.import_fixes(&inputs, crate::FileId::new(0), cursor..cursor);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].module, "network::port");
        assert_eq!(fixes[0].offset, source.find("function").unwrap());
        assert_eq!(
            fixes[0].insertion,
            "#![scope::import(network::port, members: [port])]\r\n\r\n"
        );
        assert!(
            analysis
                .import_fixes(&inputs, crate::FileId::new(0), 0..0)
                .is_empty()
        );
    }
}
