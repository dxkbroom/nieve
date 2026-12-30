//! Diagnostics as plain query results.
//!
//! These are collected from analysis results rather than through salsa accumulators, which
//! interact poorly with the `function_effects` cycle. Expectations are matched after syntax recovery
//! and lint levels, so they observe the same diagnostics as the editor.

use nieve_base::Diagnostic;

use super::{
    CallableKind, Db, FunctionId, PackageData, SourceFile,
    bodies::{self, BodyInference, infer_body},
    effects::{self, function_effects, inferred_requirements},
    items::item_span_map,
    package_functions, package_inputs, package_scope,
};
use crate::semantic::{ProjectedBodyForDiagnostics, apply_lint_levels, with_syntax_errors};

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
    package_inputs(db, package)
        .files
        .iter()
        .map(|&file| FileDiagnostics {
            file,
            diagnostics: file_diagnostics(db, package, file)
                .clone()
                .unwrap_or_default(),
        })
        .collect()
}

/// Semantic diagnostics of `file` before `lint::allow` / `warn` / `deny` attributes are applied.
/// Absolute spans. `None` if the package does not read the file.
#[salsa::tracked(returns(ref))]
pub fn file_diagnostics_before_lints(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Option<Vec<Diagnostic>> {
    let index = package_inputs(db, package)
        .files
        .iter()
        .position(|&input| input == file)?;
    let scoped = package_scope(db, package);
    let scope = &scoped.scope;
    let body_slices: Vec<_> = file_functions(db, package, file)
        .iter()
        .filter_map(|&function| body_file_diagnostics(db, function).as_ref())
        .collect();
    let escaping = |callee| {
        effects::function_for_body(db, package, callee)
            .map(|function| function_effects(db, function).clone())
            .unwrap_or_default()
    };
    let mut diagnostics = scope.file_diagnostics(
        &scoped.models[index],
        &body_slices,
        initializer_delegations(db, package),
        &escaping,
    );
    for &function in file_functions(db, package, file) {
        if let Some(index) = function.position(db)
            && scope.requires_ceiling(index).is_some()
        {
            let inferred = inferred_requirements(db, function);
            diagnostics.extend(scope.requirement_contract_diagnostics(index, inferred));
        }
    }
    let evaluate = |expression| super::evaluation::evaluate_in_package(db, package, expression);
    diagnostics.extend(scoped.models[index].scoped_literal_diagnostics(&evaluate));
    diagnostics.extend(
        super::file_attribute_model(db, package, file, index)
            .diagnostics()
            .iter()
            .cloned(),
    );
    let derives = scope.derives_for_subject_file(index);
    if !derives.is_empty() {
        let functions = package_functions(db, package);
        for &method in derives {
            if let BodyInference(Some(body)) = infer_body(db, functions[method]) {
                diagnostics.extend(
                    scoped.models[index].derived_field_diagnostics(body.derived_field_failures()),
                );
            }
        }
    }
    let spans = item_span_map(db, file);
    for diagnostic in &mut diagnostics {
        diagnostic.span =
            spans.absolute(diagnostic.span.start)..spans.absolute(diagnostic.span.end);
    }
    Some(diagnostics)
}

/// The checker publishes only `reported`. Tools displaying negative examples
/// can also inspect the original matched diagnostics with their source spans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticReport {
    pub reported: Vec<Diagnostic>,
    pub expected: Vec<Diagnostic>,
}

#[salsa::tracked(returns(ref))]
pub fn file_diagnostics(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Option<Vec<Diagnostic>> {
    diagnostic_report(db, package, file).map(|report| report.reported)
}

/// The diagnostics of `file` as analyzed within `package`, or `None` if that analysis does not
/// read the file: syntax errors, and the semantic diagnostics that do not overlap one.
///
/// Built from the file's part of the package scope, the bodies it declares, what their callees
/// throw and the package's initializer delegations, so editing a body re-runs that body and
/// the diagnostic query for its file, not the merge of every body in the package.
pub fn diagnostic_report(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Option<DiagnosticReport> {
    let diagnostics = file_diagnostics_before_lints(db, package, file).clone()?;
    let scoped = package_scope(db, package);
    let parsed = file.parse(db).source();
    let diagnostics = apply_lint_levels(diagnostics, parsed.root(), file.text(db), &|name| {
        scoped.scope.attribute_name_role(name)
    });
    let mut recovered = parsed.syntax_diagnostics();
    recovered.extend(parsed.project_annotation_diagnostics(file.text(db)));
    let mut reported = with_syntax_errors(recovered, &diagnostics);
    let expected =
        crate::semantic::take_expected(&mut reported, parsed.root(), file.text(db), &|name| {
            scoped.scope.attribute_name_role(name)
        });
    Some(DiagnosticReport { reported, expected })
}

/// Guard execution once per package snapshot, including calls into dependencies.
/// Only inputs with a possible expectation need to be checked for matched errors.
#[salsa::tracked]
pub fn expected_error(db: &dyn Db, package: PackageData) -> Option<&'static str> {
    package_inputs(db, package).files.iter().find_map(|&file| {
        if !file.text(db).contains("expect") {
            return None;
        }
        diagnostic_report(db, package, file)?
            .expected
            .into_iter()
            .find(|d| !d.is_warning())
            .map(|d| d.code)
    })
}

/// Diagnostics and effects for one body, projected into segmented file coordinates for merging.
#[salsa::tracked(returns(ref), no_eq)]
pub(crate) fn body_file_diagnostics<'db>(
    db: &'db dyn Db,
    function: FunctionId<'db>,
) -> Option<ProjectedBodyForDiagnostics> {
    let BodyInference(Some(body)) = infer_body(db, function) else {
        return None;
    };
    let mut slice = ProjectedBodyForDiagnostics::from_body(body);
    if !body.deferred_attributes.is_empty()
        && let Some(attributes) = bodies::deferred_body_attributes(db, function)
    {
        slice
            .diagnostics
            .extend(attributes.diagnostics().iter().cloned());
    }
    if let Some(info) = bodies::body_callable(db, function)
        .as_ref()
        .filter(|info| info.promises_compile_time())
        && let Some(block) = bodies::function_body(db, function).as_ref()
        && let Some((_, file)) = bodies::body_owner(db, function)
        && let Some(key) = super::effects::callable_body_key(db, function)
    {
        let resolver = bodies::body_resolver(db, function, key, file);
        if let Some(diagnostic) = crate::semantic::check_comptime_body(
            block,
            body,
            info,
            &resolver,
            function.key(db).name.as_str(),
            &|key| super::evaluation::lookup_program(db, function.package(db), key, false),
        ) {
            slice.diagnostics.push(diagnostic);
        }
    }
    bodies::project_body_diagnostic_spans(db, function, &mut slice);
    Some(slice)
}

/// Declared callables owned by one analysis input, in declaration order.
#[salsa::tracked(returns(ref))]
pub(crate) fn file_functions(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
) -> Vec<FunctionId<'_>> {
    let inputs = package_inputs(db, package);
    let Some(index) = inputs.files.iter().position(|&input| input == file) else {
        return Vec::new();
    };
    let scoped = package_scope(db, package);
    package_functions(db, package)
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(position, function)| {
            (scoped.scope.declaration_file(position) == index).then_some(function)
        })
        .collect()
}

/// The callables each initializer of `package` delegates to. Compared, so editing a body that
/// does not change a delegation leaves the cycle checks of other files alone.
#[salsa::tracked(returns(ref))]
pub(crate) fn initializer_delegations(
    db: &dyn Db,
    package: PackageData,
) -> crate::semantic::Delegations {
    let scoped = package_scope(db, package);
    let bodies = package_functions(db, package)
        .iter()
        .copied()
        .filter(|&function| function.key(db).kind == CallableKind::Initializer)
        .filter_map(|function| infer_body(db, function).0.as_ref());
    scoped.scope.delegations(scoped.models.iter().chain(bodies))
}
