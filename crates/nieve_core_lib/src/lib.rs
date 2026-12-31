//! Bundled Nieve sources, in analysis order. Keep module names and paths together so
//! the editor and compiler cannot select different files.

pub const MANIFEST: &str = include_str!("../../../copos/nv/copo.nv");

/// Only the two host declaration trees in the checkout that built Nieve.
/// A matching copo name elsewhere never makes a bodyless declaration legal.
pub const HOST_ROOTS: &[(&str, &str)] = &[
    ("sys", concat!(env!("NIEVE_COPOS"), "/sys")),
    ("cli", concat!(env!("NIEVE_COPOS"), "/cli")),
];

macro_rules! sources {
    ($($name:literal => $path:literal,)*) => {
        pub const SOURCES: &[(&str, &str)] = &[
            $(($name, include_str!(concat!("../../../copos/nv/", $path))),)*
        ];
        pub const RELATIVE_PATHS: &[&str] = &[$($path,)*];
        pub const DEVELOPMENT_PATHS: &[&str] = &[
            $(concat!(env!("NIEVE_COPOS"), "/nv/", $path),)*
        ];
    };
}

sources! {
    "op" => "src/op.nv",
    "num" => "src/num.nv",
    "core" => "src/core.nv",
    "text" => "src/text.nv",
    "collections" => "src/collections.nv",
    "outcome" => "src/outcome.nv",
    "fs" => "src/fs.nv",
    "control" => "src/control.nv",
    "lang" => "src/lang.nv",
    "iter" => "src/iter.nv",
    "prelude" => "src/prelude.nv",
    "lang::meta" => "src/lang/meta.nv",
    "lang::compiler" => "src/lang/compiler.nv",
    "lang::refs" => "src/lang/refs.nv",
    "lang::scope" => "src/lang/scope.nv",
    "lang::collection" => "src/lang/collection.nv",
    "lang::contract" => "src/lang/contract.nv",
    "lang::project" => "src/lang/project.nv",
    "lang::literals" => "src/lang/literals.nv",
    "lang::resources" => "src/lang/resources.nv",
    "lang::reflect" => "src/lang/reflect.nv",
    "lang::derive" => "src/lang/derive.nv",
    "lang::debug" => "src/lang/debug.nv",
    "lang::effects" => "src/lang/effects.nv",
    "lang::diagnostic" => "src/lang/diagnostic.nv",
    "lang::lint" => "src/lang/lint.nv",
    "lang::tooling" => "src/lang/tooling.nv",
    "lang::capability" => "src/lang/capability.nv",
    "lang::host" => "src/lang/host.nv",
    "test" => "src/test.nv",
    "lang::diagnostics::syntax" => "src/lang/diagnostics/syntax.nv",
    "lang::diagnostics::semantic" => "src/lang/diagnostics/semantic.nv",
    "lang::diagnostics::annotation" => "src/lang/diagnostics/annotation.nv",
    "lang::diagnostics::contract" => "src/lang/diagnostics/contract.nv",
    "lang::diagnostics::eval" => "src/lang/diagnostics/eval.nv",
    "lang::diagnostics::project" => "src/lang/diagnostics/project.nv",
    "lang::diagnostics::test" => "src/lang/diagnostics/test.nv",
    "lang::diagnostics::lint" => "src/lang/diagnostics/lint.nv",
    "lang::diagnostics::requirement" => "src/lang/diagnostics/requirement.nv",
}
