use std::{ops::Range, path::Path};

use crate::{Diagnostic, FileId, ModuleAnalysis, ParsedSource, Speculation, ast::SourceFile};

pub struct ImportFix {
    pub diagnostic: Diagnostic,
    pub name: String,
    pub module: String,
    pub offset: usize,
    pub insertion: String,
}

impl ModuleAnalysis {
    pub fn import_fixes(
        &self,
        files: &[(&ParsedSource, &str)],
        speculation: &mut dyn Speculation,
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
                let analysis = speculation.analysis_with(&[(file, updated)]);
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

fn import_edit(ast: &SourceFile, source: &str, module: &str, name: &str) -> (usize, String) {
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
    use crate::test_support::Analyzed;

    #[test]
    fn suggests_only_public_imports_that_resolve_the_call() {
        let source =
            "// Listener configuration\r\nfunction listener() -> Int { port(number: 443) }";
        let analyzed = Analyzed::package(
            &[
                ("/app/package.nv", "#![project::package(app)]"),
                ("/app/src/main.nv", source),
                (
                    "/app/src/network/port.nv",
                    "pub function port(number: Int) -> Int { number }",
                ),
                (
                    "/app/src/private.nv",
                    "function port(number: Int) -> Int { number }",
                ),
                (
                    "/app/src/other.nv",
                    "pub function port(_ number: Int) -> Int { number }",
                ),
            ],
            "/app",
        );
        let (analysis, sources) = (analyzed.analysis(), analyzed.sources());
        let main = analyzed.file("src/main.nv");
        let cursor = source.find("port(").unwrap() + 1;
        let fixes =
            analysis.import_fixes(&sources, &mut analyzed.speculation(), main, cursor..cursor);
        assert_eq!(fixes.len(), 1);
        assert_eq!(fixes[0].module, "network::port");
        assert_eq!(fixes[0].offset, source.find("function").unwrap());
        assert_eq!(
            fixes[0].insertion,
            "#![scope::import(network::port, members: [port])]\r\n\r\n"
        );
        assert!(
            analysis
                .import_fixes(&sources, &mut analyzed.speculation(), main, 0..0)
                .is_empty()
        );
    }
}
