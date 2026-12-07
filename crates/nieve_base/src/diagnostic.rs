use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    pub span: Range<usize>,
}

impl Diagnostic {
    pub const WARNING_CODES: &[&str] = &[
        "nv::semantic::unreachable_code",
        "nv::semantic::shadows_prelude",
        "nv::semantic::pattern_shadows",
        "nv::semantic::unreachable_pattern",
    ];

    pub fn is_warning(&self) -> bool {
        Self::WARNING_CODES.contains(&self.code)
    }
}
