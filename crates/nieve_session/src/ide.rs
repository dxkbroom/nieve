//! Editor queries on a [`Snapshot`]: symbols, references, rename, completion, signature help,
//! hints and fixes.
//!
//! Each method analyzes a file as part of a package. Position queries use the requesting file's
//! model and read the relevant declaration or reference index when needed. Every method returns
//! [`Cancelled`] once the session has changed an input after the snapshot was taken.

use std::{ops::Range, panic::AssertUnwindSafe};

use nieve_analysis::{
    BindingFix, BundledSource, CallFix, CallSignatureHelp, CallableDeclaration, Completion,
    ConstantNameFix, FileId, ImportFix, InferredThrows, ModuleAnalysis, ParameterTypeHint,
    ParsedSource, Symbol, ThrowsFix, db,
};

use super::{Cancelled, PackageData, Snapshot, SourceFile};

/// A byte offset in a file, as analyzed within a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilePosition {
    pub package: PackageData,
    pub file: SourceFile,
    pub offset: usize,
}

/// A byte range in a file. Bundled `nv` modules are files of the core package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub file: SourceFile,
    pub span: Range<usize>,
}

/// A rename that makes a constant follow the naming convention.
pub struct ConstantRename {
    pub diagnostic: nieve_analysis::Diagnostic,
    pub new_name: String,
    pub edits: Vec<Location>,
}

/// A callable declaration and the file that declares it.
pub struct Declaration<'a> {
    pub file: SourceFile,
    pub declaration: CallableDeclaration<'a>,
}

/// The analysis and inputs of one package, with a file's index among them.
struct Context<'a> {
    analysis: &'a ModuleAnalysis,
    inputs: &'a [SourceFile],
    sources: Vec<(&'a ParsedSource, &'a str)>,
    file: FileId,
}

impl Context<'_> {
    fn location(&self, file: FileId, span: Range<usize>) -> Location {
        Location {
            file: self.inputs[file.index()],
            span,
        }
    }
}

impl Snapshot {
    fn catch<T>(&self, query: impl FnOnce() -> T) -> Result<T, Cancelled> {
        Cancelled::catch(AssertUnwindSafe(query))
    }

    fn context(&self, package: PackageData, file: SourceFile) -> Option<Context<'_>> {
        let inputs = &db::package_inputs(&self.db, package).files;
        let index = inputs.iter().position(|&input| input == file)?;
        Some(Context {
            analysis: db::package_analysis(&self.db, package),
            inputs,
            sources: inputs
                .iter()
                .map(|&file| (file.parse(&self.db).source(), &**file.text(&self.db)))
                .collect(),
            file: FileId::new(index),
        })
    }

    /// Completion for a package manifest, including an unsaved manifest without a package yet.
    pub fn manifest_completions<'a>(
        &self,
        parsed: &ParsedSource,
        source: &'a str,
        offset: usize,
    ) -> Result<Vec<Completion<'a>>, Cancelled> {
        self.catch(|| db::manifest_completions(&self.db, parsed, source, offset))
    }

    /// The declaration or reference at a position and the file that defines it.
    pub fn symbol_at(&self, at: FilePosition) -> Result<Option<(SourceFile, Symbol)>, Cancelled> {
        self.catch(|| db::symbol_at(&self.db, at.package, at.file, at.offset))
    }

    /// Bundled type documentation for a type occurrence in a source file.
    pub fn builtin_type_documentation(
        &self,
        at: FilePosition,
    ) -> Result<Option<nieve_analysis::BuiltinTypeDocumentation>, Cancelled> {
        self.catch(|| db::builtin_type_documentation(&self.db, at.file, at.offset))
    }

    /// Interface references and declarations in one file.
    pub fn trait_occurrences(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Vec<(Range<usize>, bool)>, Cancelled> {
        self.catch(|| db::trait_occurrences(&self.db, package, file))
    }

    /// Where the symbol at a position is defined.
    pub fn definition(&self, at: FilePosition) -> Result<Option<Location>, Cancelled> {
        self.symbol_at(at).map(|result| {
            result.map(|(file, symbol)| Location {
                file,
                span: symbol.definition,
            })
        })
    }

    /// Every occurrence of the symbol at a position in the package and what it sees.
    pub fn references(
        &self,
        at: FilePosition,
        include_declaration: bool,
    ) -> Result<Vec<Location>, Cancelled> {
        self.catch(|| {
            db::references_at(
                &self.db,
                at.package,
                at.file,
                at.offset,
                include_declaration,
            )
            .into_iter()
            .map(|(file, span)| Location { file, span })
            .collect()
        })
    }

    /// The spans to replace with `new_name`, or `None` if renaming would change what a name
    /// refers to or would edit a bundled module.
    pub fn rename(
        &self,
        at: FilePosition,
        new_name: &str,
    ) -> Result<Option<Vec<Location>>, Cancelled> {
        self.catch(|| {
            let context = self.context(at.package, at.file)?;
            let spans = context.analysis.rename_spans(
                &context.sources,
                &mut db::Fork::new(&self.db, at.package),
                context.file,
                at.offset,
                new_name,
            )?;
            Some(
                spans
                    .into_iter()
                    .map(|(file, span)| context.location(file, span))
                    .collect(),
            )
        })
    }

    /// Completion candidates at a position.
    pub fn completions(&self, at: FilePosition) -> Result<Vec<Completion<'_>>, Cancelled> {
        self.catch(|| db::completions(&self.db, at.package, at.file, at.offset))
    }

    /// The call whose arguments surround a position, and which parameter is active.
    pub fn call_signature(
        &self,
        at: FilePosition,
    ) -> Result<Option<CallSignatureHelp<'_>>, Cancelled> {
        self.catch(|| db::call_signature(&self.db, at.package, at.file, at.offset))
    }

    /// Callables declared in `file`, or every visible callable named `name`.
    pub fn callable_declarations(
        &self,
        package: PackageData,
        file: SourceFile,
        name: Option<&str>,
    ) -> Result<Vec<Declaration<'_>>, Cancelled> {
        self.catch(|| {
            let Some(context) = self.context(package, file) else {
                return Vec::new();
            };
            context
                .analysis
                .callable_declarations(&context.sources, context.file, name)
                .into_iter()
                .map(|declaration| Declaration {
                    file: context.inputs[declaration.file.index()],
                    declaration,
                })
                .collect()
        })
    }

    /// Inferred parameter types to show after unannotated parameters.
    pub fn parameter_type_hints(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Vec<ParameterTypeHint<'_>>, Cancelled> {
        self.catch(|| {
            let Some(context) = self.context(package, file) else {
                return Vec::new();
            };
            let (parsed, source) = context.sources[context.file.index()];
            context
                .analysis
                .parameter_type_hints(parsed, source, context.file)
        })
    }

    /// Inferred types and their insertion offsets after unannotated `let` names.
    pub fn binding_type_hints(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Vec<(usize, String)>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context.analysis.binding_type_hints(context.file).collect()
                })
        })
    }

    /// The inferred `throws` clauses of callables in `file` that declare none.
    pub fn inferred_throws(
        &self,
        package: PackageData,
        file: SourceFile,
    ) -> Result<Vec<InferredThrows>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context.analysis.inferred_throws(context.file).to_vec()
                })
        })
    }

    /// Argument fixes for diagnostics that overlap `range`.
    pub fn call_fixes(
        &self,
        package: PackageData,
        file: SourceFile,
        range: Range<usize>,
    ) -> Result<Vec<CallFix>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context.analysis.call_fixes(context.file, range)
                })
        })
    }

    /// Explicit ↔ inferred `throws` edits for callables overlapping `range`.
    pub fn throws_fixes(
        &self,
        package: PackageData,
        file: SourceFile,
        range: Range<usize>,
    ) -> Result<Vec<ThrowsFix>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context
                        .analysis
                        .throws_fixes(&context.sources, context.file, range)
                })
        })
    }

    /// Explicit ↔ inferred type edits for `let` bindings overlapping `range`.
    pub fn binding_fixes(
        &self,
        package: PackageData,
        file: SourceFile,
        range: Range<usize>,
    ) -> Result<Vec<BindingFix>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context
                        .analysis
                        .binding_fixes(&context.sources, context.file, range)
                })
        })
    }

    /// Imports that would resolve unknown names overlapping `range`.
    pub fn import_fixes(
        &self,
        package: PackageData,
        file: SourceFile,
        range: Range<usize>,
    ) -> Result<Vec<ImportFix>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context.analysis.import_fixes(
                        &context.sources,
                        &mut db::Fork::new(&self.db, package),
                        context.file,
                        range,
                    )
                })
        })
    }

    /// Renames of constants that break the naming convention, overlapping `range`.
    pub fn constant_name_fixes(
        &self,
        package: PackageData,
        file: SourceFile,
        range: Range<usize>,
    ) -> Result<Vec<ConstantRename>, Cancelled> {
        self.catch(|| {
            self.context(package, file)
                .map_or_else(Vec::new, |context| {
                    context
                        .analysis
                        .constant_name_fixes(
                            &context.sources,
                            &mut db::Fork::new(&self.db, package),
                            context.file,
                            range,
                        )
                        .into_iter()
                        .map(|fix: ConstantNameFix| ConstantRename {
                            diagnostic: fix.diagnostic,
                            new_name: fix.new_name,
                            edits: fix
                                .edits
                                .into_iter()
                                .map(|(file, span)| context.location(file, span))
                                .collect(),
                        })
                        .collect()
                })
        })
    }

    /// The bundled `nv` module `file` holds, if it is one.
    pub fn bundled_source(&self, file: SourceFile) -> Option<BundledSource> {
        let core = self.config.core(&self.db);
        let index = core
            .files(&self.db)
            .iter()
            .position(|&input| input == file)?;
        nieve_analysis::bundled_package()
            .sources
            .into_iter()
            .nth(index)
    }
}
