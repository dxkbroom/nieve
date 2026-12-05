use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: Range<usize>,
}

impl Diagnostic {
    pub fn is_warning(&self) -> bool {
        matches!(
            self.code,
            "nv::semantic::unreachable_code"
                | "nv::semantic::shadows_prelude"
                | "nv::semantic::pattern_shadows"
                | "nv::semantic::unreachable_pattern"
        )
    }
}
