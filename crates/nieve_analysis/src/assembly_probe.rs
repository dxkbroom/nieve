//! Counters for incremental-analysis assembly probes (`mise run bench:incremental`).

use std::sync::atomic::{AtomicUsize, Ordering};

static BODY_MODEL_CLONES: AtomicUsize = AtomicUsize::new(0);
static PROJECT_BODY_SPANS: AtomicUsize = AtomicUsize::new(0);
static PROJECT_BODY_DIAGNOSTIC_SPANS: AtomicUsize = AtomicUsize::new(0);

/// Reset counters before a timed probe run.
pub fn reset() {
    BODY_MODEL_CLONES.store(0, Ordering::Relaxed);
    PROJECT_BODY_SPANS.store(0, Ordering::Relaxed);
    PROJECT_BODY_DIAGNOSTIC_SPANS.store(0, Ordering::Relaxed);
}

/// Body models cloned for projection during the last probe window.
pub fn body_model_clones() -> usize {
    BODY_MODEL_CLONES.load(Ordering::Relaxed)
}

/// Calls to [`crate::db::bodies::project_body_spans`] during the last probe window.
pub fn project_body_spans_calls() -> usize {
    PROJECT_BODY_SPANS.load(Ordering::Relaxed)
}

/// Lightweight diagnostic/effect projections for `file_diagnostics`.
pub fn project_body_diagnostic_spans_calls() -> usize {
    PROJECT_BODY_DIAGNOSTIC_SPANS.load(Ordering::Relaxed)
}

pub(crate) fn record_body_model_clone() {
    BODY_MODEL_CLONES.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn record_project_body_spans() {
    PROJECT_BODY_SPANS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn record_project_body_diagnostic_spans() {
    PROJECT_BODY_DIAGNOSTIC_SPANS.fetch_add(1, Ordering::Relaxed);
}
