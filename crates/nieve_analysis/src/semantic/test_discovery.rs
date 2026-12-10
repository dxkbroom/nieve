//! Discover `#[test]` functions from evaluated attribute values.

use std::ops::Range;

use nieve_base::Name;

use crate::FileId;

use super::{DefKey, ItemKey, ModuleAnalysis, ModuleOrigin, constant::ConstValue};

/// A function marked `#[test]`, ready for `--list` and later for the runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredTest {
    /// Stable id: `<file>::<group segments>::<function>`.
    pub id: String,
    /// Function name, also the default display name.
    pub function: String,
    /// Optional display name from `name:`.
    pub display_name: Option<String>,
    /// Optional group path from `group:` (as written, for example `strings > escapes`).
    pub group: Option<String>,
    pub file: FileId,
    /// Span of the `test` attribute name.
    pub span: Range<usize>,
    pub only: bool,
    pub skip: Option<String>,
    pub todo: bool,
    pub fails: bool,
    pub concurrent: bool,
    pub retry: i64,
}

/// Module-level `#![test::companion(...)]` attachment (design spelling `test::for`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCompanion {
    pub file: FileId,
    /// File id of the module the companion is for, when resolution stored a module reference.
    pub target: Option<FileId>,
    pub span: Range<usize>,
}

impl ModuleAnalysis {
    /// Every `#[nv::test::test]` / imported `#[test]` in the package inputs, in file then source
    /// order.
    pub fn discovered_tests(&self, file_path: impl Fn(FileId) -> String) -> Vec<DiscoveredTest> {
        let mut tests = Vec::new();
        for (index, model) in self.models.iter().enumerate() {
            let file = FileId::new(index);
            let path = file_path(file);
            let mut found = Vec::new();
            for (owner, value) in &model.attribute_values {
                let DefKey::Function(function) = *owner else {
                    continue;
                };
                if !self.is_bundled_test_attr(value.attribute, "test") {
                    continue;
                }
                let options = TestOptions::from_value(&value.value);
                found.push((function.name, value.span.clone(), options));
            }
            found.sort_by_key(|(_, span, _)| span.start);
            for (name, span, options) in found {
                let function = name.as_str().to_owned();
                let id = test_id(&path, options.group.as_deref(), &function);
                tests.push(DiscoveredTest {
                    id,
                    function,
                    display_name: options.name.filter(|text| !text.is_empty()),
                    group: options.group.filter(|text| !text.is_empty()),
                    file,
                    span,
                    only: options.only,
                    skip: options.skip.filter(|text| !text.is_empty()),
                    todo: options.todo,
                    fails: options.fails,
                    concurrent: options.concurrent,
                    retry: options.retry,
                });
            }
        }
        tests
    }

    /// Companion `#![test::companion(...)]` attributes that resolved on modules.
    pub fn test_companions(&self) -> Vec<TestCompanion> {
        let mut companions = Vec::new();
        for (index, model) in self.models.iter().enumerate() {
            let file = FileId::new(index);
            for (owner, value) in &model.attribute_values {
                if !matches!(owner, DefKey::Module(_)) {
                    continue;
                }
                if !self.is_bundled_test_attr(value.attribute, "companion") {
                    continue;
                }
                companions.push(TestCompanion {
                    file,
                    target: companion_target(&value.value),
                    span: value.span.clone(),
                });
            }
        }
        companions
    }

    fn is_bundled_test_attr(&self, attribute: ItemKey, name: &str) -> bool {
        attribute.name == Name::new(name)
            && matches!(
                self.origins.get(attribute.file.index()),
                Some(ModuleOrigin::Bundled(module))
                    if super::core::SOURCES
                        .get(*module)
                        .is_some_and(|(module_name, _)| *module_name == "test")
            )
    }
}

fn test_id(path: &str, group: Option<&str>, function: &str) -> String {
    let mut id = path.replace('\\', "/");
    if let Some(group) = group.filter(|group| !group.is_empty()) {
        for segment in group.split(" > ") {
            let segment = segment.trim();
            if !segment.is_empty() {
                id.push_str("::");
                id.push_str(segment);
            }
        }
    }
    id.push_str("::");
    id.push_str(function);
    id
}

struct TestOptions {
    name: Option<String>,
    group: Option<String>,
    skip: Option<String>,
    only: bool,
    todo: bool,
    fails: bool,
    concurrent: bool,
    retry: i64,
}

impl TestOptions {
    fn from_value(value: &ConstValue) -> Self {
        let mut options = Self {
            name: None,
            group: None,
            skip: None,
            only: false,
            todo: false,
            fails: false,
            concurrent: false,
            retry: 0,
        };
        let ConstValue::Record { fields, .. } = value else {
            return options;
        };
        for (name, field) in fields {
            match name.as_str() {
                "name" => options.name = string_field(field),
                "group" => options.group = string_field(field),
                "skip" => options.skip = string_field(field),
                "only" => options.only = bool_field(field).unwrap_or(false),
                "todo" => options.todo = bool_field(field).unwrap_or(false),
                "fails" => options.fails = bool_field(field).unwrap_or(false),
                "concurrent" => options.concurrent = bool_field(field).unwrap_or(false),
                "retry" => options.retry = int_field(field).unwrap_or(0),
                _ => {}
            }
        }
        options
    }
}

fn string_field(value: &ConstValue) -> Option<String> {
    match value {
        ConstValue::String(text) => Some(text.clone()),
        _ => None,
    }
}

fn bool_field(value: &ConstValue) -> Option<bool> {
    match value {
        ConstValue::Boolean(value) => Some(*value),
        _ => None,
    }
}

fn int_field(value: &ConstValue) -> Option<i64> {
    match value {
        ConstValue::Integer {
            negative,
            magnitude,
        } => {
            let value = i64::try_from(*magnitude).ok()?;
            Some(if *negative { -value } else { value })
        }
        _ => None,
    }
}

fn companion_target(value: &ConstValue) -> Option<FileId> {
    let ConstValue::Record { fields, .. } = value else {
        return None;
    };
    fields.iter().find_map(|(_, field)| match field {
        ConstValue::Module(file) => Some(*file),
        _ => None,
    })
}

/// Whether an evaluated `#[test]` value sets `only: true`.
pub(crate) fn test_marks_only(attribute: ItemKey, value: &ConstValue) -> bool {
    if attribute.name != Name::new("test") {
        return false;
    }
    let ConstValue::Record { fields, .. } = value else {
        return false;
    };
    fields
        .iter()
        .any(|(name, field)| name.as_str() == "only" && matches!(field, ConstValue::Boolean(true)))
}

/// True when `attribute` is declared in the bundled `nv::test` module.
pub(crate) fn is_bundled_nv_test(attribute: ItemKey, module_name: Option<&str>) -> bool {
    attribute.name == Name::new("test") && matches!(module_name, Some("nv::test"))
}

#[cfg(test)]
mod tests {
    use super::test_id;

    #[test]
    fn builds_stable_ids_from_path_group_and_function() {
        assert_eq!(
            test_id("src/parser_test.nv", None, "parses_a_port"),
            "src/parser_test.nv::parses_a_port"
        );
        assert_eq!(
            test_id("src/parser_test.nv", Some("strings > escapes"), "decode"),
            "src/parser_test.nv::strings::escapes::decode"
        );
    }
}
