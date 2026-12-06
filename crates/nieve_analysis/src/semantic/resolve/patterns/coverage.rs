use super::super::{BodyKey, Name, Primitive, Scope, Type, records};
use crate::semantic::model::ItemKey;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Constructor {
    Unit,
    Bool(bool),
    Integer { negative: bool, magnitude: u128 },
    String(String),
    Struct(ItemKey),
    Entry,
    Variant(ItemKey, Name),
}

#[derive(Clone)]
pub(super) enum CheckedPattern {
    Any,
    Case(Constructor, Vec<Self>),
    /// Equality operations can run arbitrary user code. They cannot prove coverage.
    Opaque,
}

impl CheckedPattern {
    pub(super) fn member<'a>(&self, expected: Option<&'a Type>) -> Option<&'a Type> {
        let expected = expected?;
        let Self::Case(constructor, _) = self else {
            return Some(expected);
        };
        expected
            .members()
            .iter()
            .find(|member| match (constructor, member) {
                (Constructor::Struct(left), Type::Struct(right)) => left == right,
                (Constructor::Entry, Type::Applied(Primitive::Entry, _)) => true,
                (Constructor::Variant(left, _), Type::Enum(right)) => *left == right.key,
                (Constructor::Unit, Type::Builtin(Primitive::Unit)) => true,
                (Constructor::Bool(_), Type::Builtin(Primitive::Bool)) => true,
                _ => false,
            })
            .or(Some(expected))
    }

    pub(super) fn proves_coverage(&self) -> bool {
        match self {
            Self::Any => true,
            Self::Case(_, fields) => fields.iter().all(Self::proves_coverage),
            Self::Opaque => false,
        }
    }
}

pub(super) struct Coverage<'s> {
    pub scope: Scope<'s>,
}

impl Coverage<'_> {
    pub(super) fn witness(
        &self,
        covered: &[CheckedPattern],
        candidate: &CheckedPattern,
        ty: &Type,
    ) -> Option<CheckedPattern> {
        let matrix: Vec<_> = covered.iter().map(|pattern| vec![pattern]).collect();
        self.useful(&matrix, &[candidate], &[Some(ty.clone())])
            .and_then(|mut patterns| patterns.pop())
    }

    // Maranget usefulness. Specialization exposes the fields of a constructor as columns.
    // The default matrix keeps rows that could match an unlisted constructor.
    fn useful(
        &self,
        matrix: &[Vec<&CheckedPattern>],
        candidate: &[&CheckedPattern],
        columns: &[Option<Type>],
    ) -> Option<Vec<CheckedPattern>> {
        let Some((head, tail)) = candidate.split_first() else {
            return matrix.is_empty().then(Vec::new);
        };
        if matrix
            .iter()
            .any(|row| row.iter().all(|p| matches!(p, CheckedPattern::Any)))
        {
            return None;
        }
        let (ty, remaining) = columns.split_first().expect("one type per pattern column");
        if ty.as_ref().is_some_and(Type::is_never) {
            return None;
        }
        if let CheckedPattern::Case(constructor, fields) = head {
            let field_types = self.fields(constructor, ty.as_ref());
            return self.specialize(
                matrix,
                tail,
                remaining,
                constructor,
                fields.iter(),
                field_types,
            );
        }

        let constructors = self.constructors(ty.as_ref());
        let missing = constructors.as_ref().and_then(|constructors| {
            constructors.iter().find(|(constructor, _)| {
                !matrix.iter().any(|row| {
                    matches!(row[0], CheckedPattern::Case(present, _) if present == constructor)
                })
            })
        });
        match (constructors.as_ref(), missing) {
            (Some(all), None) => {
                for (constructor, field_types) in all {
                    if let Some(witness) = self.specialize(
                        matrix,
                        tail,
                        remaining,
                        constructor,
                        std::iter::repeat_n(&CheckedPattern::Any, field_types.len()),
                        field_types.clone(),
                    ) {
                        return Some(witness);
                    }
                }
                None
            }
            (_, missing) => {
                let default: Vec<_> = matrix
                    .iter()
                    .filter_map(|row| {
                        matches!(row[0], CheckedPattern::Any).then(|| row[1..].to_vec())
                    })
                    .collect();
                let mut witness = self.useful(&default, tail, remaining)?;
                let first = match missing {
                    Some((constructor, fields)) => CheckedPattern::Case(
                        constructor.clone(),
                        vec![CheckedPattern::Any; fields.len()],
                    ),
                    None => CheckedPattern::Any,
                };
                witness.insert(0, first);
                Some(witness)
            }
        }
    }

    fn specialize<'p>(
        &self,
        matrix: &[Vec<&'p CheckedPattern>],
        tail: &[&'p CheckedPattern],
        remaining: &[Option<Type>],
        constructor: &Constructor,
        fields: impl IntoIterator<Item = &'p CheckedPattern>,
        mut field_types: Vec<Option<Type>>,
    ) -> Option<Vec<CheckedPattern>> {
        let arity = field_types.len();
        let matrix: Vec<_> = matrix
            .iter()
            .filter_map(|row| {
                let fields = match row[0] {
                    CheckedPattern::Case(head, fields) if head == constructor => {
                        fields.iter().collect()
                    }
                    CheckedPattern::Any => vec![&CheckedPattern::Any; arity],
                    _ => return None,
                };
                Some([fields, row[1..].to_vec()].concat())
            })
            .collect();
        let candidate: Vec<_> = fields.into_iter().chain(tail.iter().copied()).collect();
        field_types.extend_from_slice(remaining);
        let mut witness = self.useful(&matrix, &candidate, &field_types)?;
        let mut rest = witness.split_off(arity);
        rest.insert(0, CheckedPattern::Case(constructor.clone(), witness));
        Some(rest)
    }

    pub(super) fn constructors(
        &self,
        ty: Option<&Type>,
    ) -> Option<Vec<(Constructor, Vec<Option<Type>>)>> {
        Some(match ty? {
            Type::Builtin(Primitive::Bool) => vec![
                (Constructor::Bool(false), Vec::new()),
                (Constructor::Bool(true), Vec::new()),
            ],
            Type::Builtin(Primitive::Unit) => vec![(Constructor::Unit, Vec::new())],
            Type::Applied(Primitive::Entry, arguments) => {
                let fields: Vec<_> = arguments.iter().cloned().map(Some).collect();
                if has_never_field(&fields) {
                    Vec::new()
                } else {
                    vec![(Constructor::Entry, fields)]
                }
            }

            Type::Struct(key) => {
                let constructor = Constructor::Struct(*key);
                let fields = self.fields(&constructor, ty);
                if has_never_field(&fields) {
                    Vec::new()
                } else {
                    vec![(constructor, fields)]
                }
            }
            Type::Enum(shape) => {
                if shape.key.name == "Report"
                    && matches!(
                        self.scope.resolver.type_named("nv::outcome::Report"),
                        Some(Type::Enum(report)) if report.key == shape.key
                    )
                {
                    return None;
                }
                let shape = self.scope.resolver.enum_shape(shape.key)?;
                shape
                    .variants
                    .into_iter()
                    .filter_map(|variant| {
                        let constructor = Constructor::Variant(shape.key, variant.name?);
                        let fields = variant_fields(&variant.payload, ty);
                        (!has_never_field(&fields)).then_some((constructor, fields))
                    })
                    .collect()
            }
            Type::Union(members) => {
                let mut constructors = Vec::new();
                for member in members.iter() {
                    for (constructor, fields) in self.constructors(Some(member))? {
                        if !constructors.iter().any(|(seen, _)| *seen == constructor) {
                            constructors.push((constructor, fields));
                        }
                    }
                }
                constructors
            }
            _ => return None,
        })
    }

    fn fields(&self, constructor: &Constructor, ty: Option<&Type>) -> Vec<Option<Type>> {
        match constructor {
            Constructor::Entry => ty
                .and_then(|ty| {
                    ty.members().iter().find_map(|member| match member {
                        Type::Applied(Primitive::Entry, args) => {
                            Some(args.iter().cloned().map(Some).collect())
                        }
                        _ => None,
                    })
                })
                .unwrap_or_else(|| vec![None, None]),
            Constructor::Struct(key) => self
                .scope
                .resolver
                .function(BodyKey::Item(*key))
                .parameters
                .iter()
                .map(|field| field.ty.clone())
                .collect(),
            Constructor::Variant(key, name) => {
                self.variant(*key, *name).map_or_else(Vec::new, |variant| {
                    let ty = ty.and_then(|ty| {
                        ty.members().iter().find(
                            |member| matches!(member, Type::Enum(member) if member.key == *key),
                        )
                    });
                    variant_fields(&variant.payload, ty)
                })
            }
            _ => Vec::new(),
        }
    }

    fn variant(&self, owner: ItemKey, name: Name) -> Option<records::VariantShape> {
        self.scope
            .resolver
            .enum_shape(owner)?
            .variants
            .into_iter()
            .find(|variant| variant.name == Some(name))
    }

    pub(super) fn describe(&self, pattern: &CheckedPattern) -> String {
        let CheckedPattern::Case(constructor, fields) = pattern else {
            return "_".to_owned();
        };
        let (name, labels) = match constructor {
            Constructor::Unit => return "()".to_owned(),
            Constructor::Bool(value) => return value.to_string(),
            Constructor::Integer {
                negative,
                magnitude,
            } => {
                let sign = if *negative { "-" } else { "" };
                return format!("{sign}{magnitude}");
            }
            Constructor::String(value) => return format!("{value:?}"),
            Constructor::Entry => (
                "Entry".into(),
                vec![Some(Name::new("key")), Some(Name::new("value"))],
            ),
            Constructor::Struct(key) => (
                key.name.to_string(),
                self.scope
                    .resolver
                    .function(BodyKey::Item(*key))
                    .parameters
                    .iter()
                    .map(|field| field.label)
                    .collect(),
            ),
            Constructor::Variant(key, variant) => {
                let labels = self
                    .variant(*key, *variant)
                    .map(|variant| match variant.payload {
                        records::VariantShapePayload::Unit => Vec::new(),
                        records::VariantShapePayload::Positional(_) => vec![None],
                        records::VariantShapePayload::Named(fields) => {
                            fields.into_iter().map(|(label, _)| label).collect()
                        }
                    })
                    .unwrap_or_default();
                if labels.is_empty() {
                    return format!(".{variant}");
                }
                (format!(".{variant}"), labels)
            }
        };
        let fields: Vec<_> = fields
            .iter()
            .zip(labels)
            .map(|(field, label)| {
                let field = self.describe(field);
                label.map_or_else(|| field.clone(), |label| format!("{label}: {field}"))
            })
            .collect();
        format!("{name}({})", fields.join(", "))
    }
}

fn has_never_field(fields: &[Option<Type>]) -> bool {
    fields.iter().flatten().any(Type::is_never)
}

fn variant_fields(payload: &records::VariantShapePayload, ty: Option<&Type>) -> Vec<Option<Type>> {
    let arguments: Vec<_> = match ty {
        Some(Type::Enum(ty)) => ty.arguments.iter().cloned().map(Some).collect(),
        _ => Vec::new(),
    };
    let substitute = |ty: &Option<Type>| ty.as_ref().and_then(|ty| ty.substitute(&arguments));
    match payload {
        records::VariantShapePayload::Unit => Vec::new(),
        records::VariantShapePayload::Positional(ty) => vec![substitute(ty)],
        records::VariantShapePayload::Named(fields) => {
            fields.iter().map(|(_, ty)| substitute(ty)).collect()
        }
    }
}
