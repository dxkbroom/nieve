//! The bundled `nv` package as data: its sources, manifest and paths.
//!
//! This crate does no parsing. Analysis crates read these tables instead of embedding the sibling
//! `nv/` directory themselves.

/// Module name and source text of every bundled module, in analysis order.
pub const SOURCES: &[(&str, &str)] = &[
    ("op", include_str!("../nv/src/op.nv")),
    ("num", include_str!("../nv/src/num.nv")),
    ("core", include_str!("../nv/src/core.nv")),
    ("text", include_str!("../nv/src/text.nv")),
    ("collections", include_str!("../nv/src/collections.nv")),
    ("outcome", include_str!("../nv/src/outcome.nv")),
    ("fs", include_str!("../nv/src/fs.nv")),
    ("control", include_str!("../nv/src/control.nv")),
    ("lang", include_str!("../nv/src/lang.nv")),
    ("iter", include_str!("../nv/src/iter.nv")),
    ("prelude", include_str!("../nv/src/prelude.nv")),
    ("lang::meta", include_str!("../nv/src/lang/meta.nv")),
    ("lang::compiler", include_str!("../nv/src/lang/compiler.nv")),
    ("lang::refs", include_str!("../nv/src/lang/refs.nv")),
    ("lang::scope", include_str!("../nv/src/lang/scope.nv")),
    (
        "lang::collection",
        include_str!("../nv/src/lang/collection.nv"),
    ),
    ("lang::contract", include_str!("../nv/src/lang/contract.nv")),
    ("lang::project", include_str!("../nv/src/lang/project.nv")),
    ("lang::literals", include_str!("../nv/src/lang/literals.nv")),
    (
        "lang::resources",
        include_str!("../nv/src/lang/resources.nv"),
    ),
    ("lang::reflect", include_str!("../nv/src/lang/reflect.nv")),
    ("lang::derive", include_str!("../nv/src/lang/derive.nv")),
    ("lang::debug", include_str!("../nv/src/lang/debug.nv")),
    ("lang::effects", include_str!("../nv/src/lang/effects.nv")),
    (
        "lang::diagnostic",
        include_str!("../nv/src/lang/diagnostic.nv"),
    ),
    ("lang::lint", include_str!("../nv/src/lang/lint.nv")),
    ("lang::tooling", include_str!("../nv/src/lang/tooling.nv")),
    (
        "lang::capability",
        include_str!("../nv/src/lang/capability.nv"),
    ),
    ("lang::host", include_str!("../nv/src/lang/host.nv")),
    ("test", include_str!("../nv/src/test.nv")),
    (
        "lang::diagnostics::syntax",
        include_str!("../nv/src/lang/diagnostics/syntax.nv"),
    ),
    (
        "lang::diagnostics::semantic",
        include_str!("../nv/src/lang/diagnostics/semantic.nv"),
    ),
    (
        "lang::diagnostics::annotation",
        include_str!("../nv/src/lang/diagnostics/annotation.nv"),
    ),
    (
        "lang::diagnostics::contract",
        include_str!("../nv/src/lang/diagnostics/contract.nv"),
    ),
    (
        "lang::diagnostics::eval",
        include_str!("../nv/src/lang/diagnostics/eval.nv"),
    ),
    (
        "lang::diagnostics::project",
        include_str!("../nv/src/lang/diagnostics/project.nv"),
    ),
    (
        "lang::diagnostics::test",
        include_str!("../nv/src/lang/diagnostics/test.nv"),
    ),
    (
        "lang::diagnostics::lint",
        include_str!("../nv/src/lang/diagnostics/lint.nv"),
    ),
    (
        "lang::diagnostics::requirement",
        include_str!("../nv/src/lang/diagnostics/requirement.nv"),
    ),
];

/// The `package.nv` manifest of the bundled package.
pub const MANIFEST: &str = include_str!("../nv/package.nv");

/// Paths of the bundled sources in the checkout that built this binary.
///
/// A session that loads the package at their common root, whose `package.nv` is [`MANIFEST`],
/// analyzes it as the bundled package itself, so the `nv` package can be edited in place.
pub const DEVELOPMENT_PATHS: &[&str] = &[
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/op.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/num.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/core.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/text.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/collections.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/outcome.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/fs.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/control.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/iter.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/prelude.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/meta.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/compiler.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/refs.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/scope.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/collection.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/contract.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/project.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/literals.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/resources.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/reflect.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/derive.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/debug.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/effects.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/diagnostic.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/lint.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/tooling.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/capability.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/lang/host.nv"),
    concat!(env!("CARGO_MANIFEST_DIR"), "/nv/src/test.nv"),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/syntax.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/semantic.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/annotation.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/contract.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/eval.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/project.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/test.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/lint.nv"
    ),
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/nv/src/lang/diagnostics/requirement.nv"
    ),
];

/// Paths of the bundled sources relative to the package root, in the order of [`SOURCES`].
pub const RELATIVE_PATHS: &[&str] = &[
    "src/op.nv",
    "src/num.nv",
    "src/core.nv",
    "src/text.nv",
    "src/collections.nv",
    "src/outcome.nv",
    "src/fs.nv",
    "src/control.nv",
    "src/lang.nv",
    "src/iter.nv",
    "src/prelude.nv",
    "src/lang/meta.nv",
    "src/lang/compiler.nv",
    "src/lang/refs.nv",
    "src/lang/scope.nv",
    "src/lang/collection.nv",
    "src/lang/contract.nv",
    "src/lang/project.nv",
    "src/lang/literals.nv",
    "src/lang/resources.nv",
    "src/lang/reflect.nv",
    "src/lang/derive.nv",
    "src/lang/debug.nv",
    "src/lang/effects.nv",
    "src/lang/diagnostic.nv",
    "src/lang/lint.nv",
    "src/lang/tooling.nv",
    "src/lang/capability.nv",
    "src/lang/host.nv",
    "src/test.nv",
    "src/lang/diagnostics/syntax.nv",
    "src/lang/diagnostics/semantic.nv",
    "src/lang/diagnostics/annotation.nv",
    "src/lang/diagnostics/contract.nv",
    "src/lang/diagnostics/eval.nv",
    "src/lang/diagnostics/project.nv",
    "src/lang/diagnostics/test.nv",
    "src/lang/diagnostics/lint.nv",
    "src/lang/diagnostics/requirement.nv",
];
