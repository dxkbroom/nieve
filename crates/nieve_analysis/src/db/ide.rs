//! Editor requests that only need the requesting file and named declarations.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{
    CallSignatureHelp, Completion, ModuleOrigin, ParsedSource, Symbol,
    semantic::DefKey,
    syntax::{file_call_signature, file_completions},
};

use super::{
    Db, PackageData, SourceFile, analysis_paths, file_model, package_inputs, package_scope,
};

pub fn builtin_type_documentation(
    db: &dyn Db,
    file: SourceFile,
    offset: usize,
) -> Option<crate::BuiltinTypeDocumentation> {
    builtin_type_documentation_at(db, file.parse(db).source(), file.text(db), offset)
}

pub(crate) fn builtin_type_documentation_at(
    db: &dyn Db,
    parsed: &ParsedSource,
    source: &str,
    offset: usize,
) -> Option<crate::BuiltinTypeDocumentation> {
    let (key, signature, span) =
        crate::syntax::builtin_type_at(parsed, source, offset, super::core_types(db))?;
    let package = super::SessionConfig::get(db).core(db);
    let inputs = package_inputs(db, package);
    let index = key.defining_file(&inputs.origins)?.index();
    let model = &package_scope(db, package).models[index];
    let description = model
        .evaluated_documentation(super::attributes::attributes_of(db, package, key))
        .unwrap_or_default()
        .to_owned();
    Some(crate::BuiltinTypeDocumentation {
        signature,
        description,
        span,
    })
}

pub fn symbol_at(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    offset: usize,
) -> Option<(SourceFile, Symbol)> {
    let model = file_model(db, package, file).as_ref()?;
    let (key, kind) = model.occurrence_at(offset)?;
    if matches!(key, DefKey::Local { .. }) {
        return Some((file, model.symbol_for(key, kind)?));
    }
    let inputs = package_inputs(db, package);
    let target = inputs.files[key.defining_file(&inputs.origins)?.index()];
    let target_model = file_model(db, package, target).as_ref()?;
    let mut declaration = target_model.symbol_for(key, kind)?;
    let attributes = super::attributes::attributes_of(db, package, key);
    if let Some(documentation) = target_model.evaluated_documentation(attributes) {
        declaration.documentation = Some(documentation.to_owned());
    }
    Some((target, model.with_occurrence_signature(offset, declaration)))
}

pub fn references_at(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    offset: usize,
    include_declaration: bool,
) -> Vec<(SourceFile, Range<usize>)> {
    let Some(model) = file_model(db, package, file) else {
        return Vec::new();
    };
    let Some((key, _)) = model.occurrence_at(offset) else {
        return Vec::new();
    };
    if matches!(key, DefKey::Local { .. }) {
        return model
            .references_to(key, include_declaration)
            .into_iter()
            .map(|span| (file, span))
            .collect();
    }
    let Some(files) = reference_index(db, package).get(&key) else {
        return Vec::new();
    };
    files
        .iter()
        .flat_map(|&owner| {
            file_model(db, package, owner)
                .as_ref()
                .unwrap()
                .references_to(key, include_declaration)
                .into_iter()
                .map(move |span| (owner, span))
        })
        .collect()
}

#[salsa::tracked(returns(ref))]
fn reference_index(db: &dyn Db, package: PackageData) -> HashMap<DefKey, Vec<SourceFile>> {
    let mut index = HashMap::<_, Vec<_>>::new();
    for &file in &package_inputs(db, package).files {
        for &key in reference_names(db, package, file) {
            index.entry(key).or_default().push(file);
        }
    }
    index
}

#[salsa::tracked(returns(ref))]
fn reference_names(db: &dyn Db, package: PackageData, file: SourceFile) -> HashSet<DefKey> {
    file_model(db, package, file)
        .as_ref()
        .map_or_else(HashSet::new, |model| model.reference_names())
}

/// Complete a manifest using the bundled attributes whose target is a package.
pub fn manifest_completions<'a>(
    db: &dyn Db,
    parsed: &crate::ParsedSource,
    source: &'a str,
    offset: usize,
) -> Vec<Completion<'a>> {
    let core = super::SessionConfig::get(db).core(db);
    let scoped = || package_scope(db, core);
    crate::syntax::annotation_argument::complete(
        parsed.root(),
        source,
        offset,
        0,
        Some(crate::semantic::AttributeTarget::Package),
        || {
            let scoped = scoped();
            (&scoped.models[0], &scoped.scope)
        },
    )
    .unwrap_or_else(|| {
        crate::syntax::manifest_completions(parsed, source, offset, || &scoped().models[0])
    })
}

pub fn completions(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    offset: usize,
) -> Vec<Completion<'_>> {
    let inputs = package_inputs(db, package);
    let Some(index) = inputs.files.iter().position(|&input| input == file) else {
        return Vec::new();
    };
    let sources = sources(db, &inputs.files);
    let (parsed, source) = sources[index];
    if let Some(items) = crate::syntax::annotation_argument::complete(
        parsed.root(),
        source,
        offset,
        index,
        None,
        || {
            let scoped = package_scope(db, package);
            (&scoped.models[index], &scoped.scope)
        },
    ) {
        return items;
    }
    let paths = analysis_paths(db, package);
    let bundled = matches!(inputs.origins[index], ModuleOrigin::Bundled(_))
        || paths.is_some()
            && crate::semantic::core::module_at_path(file.path(db).as_path()).is_some();
    file_completions(
        &sources,
        index,
        offset,
        bundled,
        || &package_scope(db, package).models[index],
        || {
            file_model(db, package, file)
                .as_ref()
                .expect("file is a package input")
        },
    )
}

pub fn call_signature(
    db: &dyn Db,
    package: PackageData,
    file: SourceFile,
    offset: usize,
) -> Option<CallSignatureHelp<'_>> {
    let inputs = package_inputs(db, package);
    let index = inputs.files.iter().position(|&input| input == file)?;
    let sources = sources(db, &inputs.files);
    file_call_signature(
        &sources,
        index,
        offset,
        file_model(db, package, file).as_ref()?,
    )
}

fn sources<'db>(db: &'db dyn Db, inputs: &[SourceFile]) -> Vec<(&'db ParsedSource, &'db str)> {
    inputs
        .iter()
        .map(|&file| (file.parse(db).source(), &**file.text(db)))
        .collect()
}
