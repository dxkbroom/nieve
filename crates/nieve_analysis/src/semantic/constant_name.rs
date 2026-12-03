use std::ops::Range;

use crate::{Diagnostic, FileId, ModuleAnalysis, ParsedSource};

pub(super) const CODE: &str = "nv::semantic::constant_name";

pub struct ConstantNameFix {
    pub diagnostic: Diagnostic,
    pub new_name: String,
    pub edits: Vec<(FileId, Range<usize>)>,
}

pub(super) fn is_valid(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && name.split('_').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        })
}

fn suggestion(name: &str) -> Option<String> {
    let mut result = String::new();
    for word in name.split('_').filter(|word| !word.is_empty()) {
        if !result.is_empty() {
            result.push('_');
        }
        let bytes = word.as_bytes();
        for (index, &byte) in bytes.iter().enumerate() {
            if byte.is_ascii_uppercase()
                && index > 0
                && (bytes[index - 1].is_ascii_lowercase()
                    || (index + 1 < bytes.len() && bytes[index + 1].is_ascii_lowercase()))
            {
                result.push('_');
            }
            result.push(char::from(byte.to_ascii_uppercase()));
        }
    }
    is_valid(&result).then_some(result)
}

impl ModuleAnalysis {
    pub fn constant_name_fixes(
        &self,
        files: &[(&ParsedSource, &str)],
        file: FileId,
        selection: Range<usize>,
    ) -> Vec<ConstantNameFix> {
        let source = files[file.index()].1;
        self.diagnostics(file)
            .iter()
            .filter(|diagnostic| {
                diagnostic.code == CODE
                    && diagnostic.span.start <= selection.end
                    && selection.start <= diagnostic.span.end
            })
            .filter_map(|diagnostic| {
                let new_name = suggestion(source.get(diagnostic.span.clone())?)?;
                let edits = self.rename_spans(files, file, diagnostic.span.start, &new_name)?;
                (!edits.is_empty()).then(|| ConstantNameFix {
                    diagnostic: diagnostic.clone(),
                    new_name,
                    edits,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::SourceAnalysis as _;
    use crate::parse;

    #[test]
    fn requires_uppercase_module_and_local_constant_names() {
        let source = "const MAX_HTTP2_SIZE = 4;
const max_upload_size = MAX_HTTP2_SIZE;
function read() -> Int {
    const chunkSize = max_upload_size;
    chunkSize
}";
        let parsed = parse(source).unwrap();
        let diagnostics = parsed.diagnostics(source);
        assert_eq!(diagnostics.len(), 2);
        for (diagnostic, spelling) in diagnostics.iter().zip(["max_upload_size", "chunkSize"]) {
            assert_eq!(diagnostic.code, super::CODE);
            assert_eq!(&source[diagnostic.span.clone()], spelling);
            assert!(!diagnostic.is_warning());
        }
        for spelling in ["MAX__SIZE", "_MAX_SIZE", "MAX_SIZE_", "_"] {
            assert!(!super::is_valid(spelling), "{spelling}");
        }
    }
}
