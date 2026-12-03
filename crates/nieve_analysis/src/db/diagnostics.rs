//! Diagnostics as plain query results.
//!
//! These are collected from analysis results rather than through salsa accumulators, which
//! interact poorly with the `function_effects` cycle. The policy is unchanged: a file with
//! syntax errors reports those instead of its semantic diagnostics.

use nieve_base::{Diagnostic, FileId};

use super::{Db, PackageData, SourceFile, package_analysis, package_inputs};

/// The diagnostics of one file of a package's analysis inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiagnostics {
    pub file: SourceFile,
    pub diagnostics: Vec<Diagnostic>,
}

/// The diagnostics of every input of `package`'s analysis, in input order: the package's own
/// files, its dependencies' files and the bundled modules. The result is compared, so queries
/// that read it are not re-run when an edit leaves every diagnostic as it was.
#[salsa::tracked(returns(ref))]
pub fn package_diagnostics(db: &dyn Db, package: PackageData) -> Vec<FileDiagnostics> {
    let analysis = package_analysis(db, package);
    package_inputs(db, package)
        .files
        .iter()
        .enumerate()
        .map(|(index, &file)| FileDiagnostics {
            file,
            diagnostics: analysis.diagnostics(FileId::new(index)).to_vec(),
        })
        .collect()
}

/// The diagnostics of `file` as analyzed within `package`, or `None` if that analysis does not
/// read the file.
pub fn file_diagnostics(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Option<&[Diagnostic]> {
    package_diagnostics(db, package)
        .iter()
        .find(|entry| entry.file == file)
        .map(|entry| entry.diagnostics.as_slice())
}
