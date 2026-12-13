use crate::rule::Rule;

mod allow_without_effect;
mod long_function;
mod public_requires_explicit;
mod unused_binding;
mod unused_import;
mod unused_parameter;

#[cfg(test)]
mod tests;

pub(crate) fn all() -> Vec<&'static dyn Rule> {
    vec![
        &unused_import::UnusedImport,
        &unused_binding::UnusedBinding,
        &unused_parameter::UnusedParameter,
        &allow_without_effect::AllowWithoutEffect,
        &long_function::LongFunction,
        &public_requires_explicit::PublicRequiresExplicit,
    ]
}
