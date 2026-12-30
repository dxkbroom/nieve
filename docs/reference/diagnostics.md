---
id: nv::diagnostics
aliases: [diagnostics, diagnostic codes]
title: Diagnostic codes
description: Every code the checker reports, with its default level.
---

The checker reports each problem under a code `nv::<domain>::<name>`. The bundled module
`nv::lang::diagnostics::<domain>` declares each code with `diagnostic`, its documentation and its
default level, and this page lists those declarations.

A code at level `error` reports a language error. Any other level marks a lint, which `lint::allow`,
`lint::warn` and `lint::deny` can change for a declaration, a statement or a module.

## `nv::syntax`

- `nv::syntax::byte_literal_escape` (error): A byte literal uses an escape that only text has, such
  as `\u{...}`. Write the byte with `\xHH`.
- `nv::syntax::byte_literal_non_ascii` (error): A byte literal contains a character outside ASCII.
  Write the byte with `\xHH`, or use the UTF-8 bytes of a string.
- `nv::syntax::char_literal_length` (error): A char literal holds no scalar value or more than one.
  A `Char` is exactly one Unicode scalar value.
- `nv::syntax::interpolation_empty` (error): An interpolation `\()` has no value.
- `nv::syntax::interpolation_in_pattern` (error): A string pattern contains an interpolation.
  Patterns match fixed text only.
- `nv::syntax::interpolation_value` (error): The first entry of an interpolation has a label. The
  value comes first and has none.
- `nv::syntax::missing_token` (error): The parser expected a token or construct that is not there.
- `nv::syntax::multiline_close` (error): Something other than whitespace precedes the closing
  delimiter of a multiline string on its line.
- `nv::syntax::multiline_open` (error): Something follows the opening delimiter of a multiline
  string on its line. Only a line break may follow it.
- `nv::syntax::reserved_keyword` (error): A reserved word is written where an identifier is
  expected.
- `nv::syntax::string_bidi_control` (error): A literal contains a raw bidirectional control
  character. Write it as an escape so the source shows what the literal holds.
- `nv::syntax::string_control_character` (error): A literal contains a raw control character other
  than tab. Write it as an escape.
- `nv::syntax::string_escape` (error): A string literal contains an escape sequence that does not
  denote a character.
- `nv::syntax::string_indent` (error): A line of a multiline string does not begin with the margin
  set by the closing delimiter.
- `nv::syntax::unexpected_input` (error): The parser cannot fit this input into the surrounding
  construct.
- `nv::syntax::unterminated_string` (error): A string, char or byte literal has no closing
  delimiter.

## `nv::semantic`

- `nv::semantic::ambiguous_call` (error): More than one overload matches a call equally well.
- `nv::semantic::interpolation_segment` (error): A target's `check_segment` rejected a fixed text
  part of a prefixed literal.
- `nv::semantic::interpolation_target` (error): A prefixed interpolated literal names a type that
  does not implement `FromInterpolation`. Literal callables run at compile time and cannot take
  `\(...)`.
- `nv::semantic::ambiguous_iteration` (error): A `for` loop subject has more than one applicable
  iteration implementation.
- `nv::semantic::annotation` (error): An attribute is misplaced, repeated, or not permitted for this
  package.
- `nv::semantic::annotation_argument` (error): Attribute arguments do not match any signature of the
  attribute.
- `nv::semantic::annotation_target` (error): An attribute is used on a target its declaration does
  not list.
- `nv::semantic::argument_count` (error): A call passes more or fewer arguments than the callable
  accepts.
- `nv::semantic::argument_label` (error): An argument label is missing, unexpected, or out of order.
- `nv::semantic::argument_type` (error): An argument does not have the parameter type.
- `nv::semantic::assignment_type` (error): An assigned value does not have the type of its place.
- `nv::semantic::attribute_body` (error): An attribute body uses an expression the compile-time
  evaluator does not support.
- `nv::semantic::attribute_declaration` (error): An attribute declaration has an invalid signature.
- `nv::semantic::binding_type` (error): A binding value does not have its declared type.
- `nv::semantic::branch_type` (error): The branches of an expression produce incompatible types.
- `nv::semantic::break_outside_loop` (error): `break` is used outside a loop.
- `nv::semantic::callable_body` (error): A compile-time callable has no valid compile-time body.
- `nv::semantic::cannot_infer_type_argument` (error): A type argument cannot be inferred from the
  arguments.
- `nv::semantic::cannot_infer_variant` (error): A variant shorthand does not identify one enum.
- `nv::semantic::collection_inference` (error): The element type of a collection literal cannot be
  inferred.
- `nv::semantic::collection_item_type` (error): A collection literal item does not fit the
  collection type.
- `nv::semantic::collection_target` (error): A collection literal is built for a type that cannot be
  constructed from it.
- `nv::semantic::compile_callable_owner` (error): A compile-time callable is not declared at module
  scope.
- `nv::semantic::compile_time_helper` (error): A compile-time helper has an unsupported signature or
  body.
- `nv::semantic::composition_stage` (error): A composition stage is not a callable that accepts the
  previous result.
- `nv::semantic::concat_chain` (warn): Three or more strings are joined with nested `concat` calls.
  One interpolated literal is clearer.
- `nv::semantic::condition_type` (error): A condition is not `Bool`.
- `nv::semantic::constant_name` (warn): Constant names use `UPPER_SNAKE_CASE`.
- `nv::semantic::continue_outside_loop` (error): `continue` is used outside a loop.
- `nv::semantic::default_argument_type` (error): A default argument does not have the parameter
  type.
- `nv::semantic::default_parameter_scope` (error): A default argument refers to a parameter that is
  not bound yet.
- `nv::semantic::default_type` (error): A field default does not have the field type.
- `nv::semantic::derive_field` (error): A derive template cannot be applied to a field of the
  implementing type.
- `nv::semantic::duplicate_binding` (error): A name is bound twice in the same scope or pattern.
- `nv::semantic::duplicate_declaration` (error): A declaration name is already declared in this
  module.
- `nv::semantic::duplicate_field` (error): A field is declared or supplied twice.
- `nv::semantic::duplicate_loop_label` (error): A loop label repeats the label of an enclosing loop.
- `nv::semantic::duplicate_type` (error): A type name is already declared in this module.
- `nv::semantic::duplicate_type_parameter` (error): A type parameter is declared more than once.
- `nv::semantic::duplicate_variant` (error): An enum variant is declared twice.
- `nv::semantic::effect_exceeds_bound` (error): An implementation has more effects than the trait
  method allows.
- `nv::semantic::effect_inference` (error): An effect parameter cannot be inferred from the call.
- `nv::semantic::escaping_error` (error): A callable throws an error its signature does not declare.
- `nv::semantic::exclusive_access` (error): Overlapping places are used in one call while one of
  them is writable.
- `nv::semantic::give_outside_lambda` (error): `give` is used outside a lambda.
- `nv::semantic::immutable_assignment` (error): An assignment targets an immutable place.
- `nv::semantic::immutable_receiver` (error): A `var self` method is called on a receiver that is
  not writable.
- `nv::semantic::impl_subject` (error): An `impl` subject is neither a trait nor an operation.
- `nv::semantic::implicit_parameter` (error): An implicit `$n` parameter does not belong to the
  nearest lambda.
- `nv::semantic::import_conflict` (error): An imported name is already in scope.
- `nv::semantic::import_outside_package` (error): An import names a module that is not visible from
  this package.
- `nv::semantic::inaccessible_initializer` (error): A type has no initializer accessible from this
  module.
- `nv::semantic::inherent_impl` (error): Inherent methods are added to a type defined in another
  package.
- `nv::semantic::initializer_cycle` (error): Initializer delegation forms a cycle.
- `nv::semantic::invalid_delegation` (error): `Self` delegation is used outside an initializer body.
- `nv::semantic::invalid_field_construction` (error): `Self` field construction is used outside an
  initializer body.
- `nv::semantic::invalid_intrinsic` (error): A bodyless callable has no authorized compiler hook or
  host implementation.
- `nv::semantic::jump_out_of_defer` (error): A jump leaves a `defer` block.
- `nv::semantic::jump_out_of_lambda` (error): A jump leaves a lambda that has no calls-in-place
  guarantee.
- `nv::semantic::lambda_arity` (error): A lambda has a different number of parameters than its
  expected function type.
- `nv::semantic::lambda_parameter_mode` (error): A lambda parameter mode differs from the expected
  parameter mode.
- `nv::semantic::lang_item` (error): A language role is unknown, duplicated, missing, or declared
  without permission.
- `nv::semantic::let_else_must_diverge` (error): The `else` block of a `let ... else` does not
  diverge.
- `nv::semantic::literal_argument` (error): A literal callable receives arguments that do not match
  its source form.
- `nv::semantic::literal_body` (error): A literal callable has no valid compile-time body.
- `nv::semantic::literal_declaration` (error): A literal callable declaration has an unsupported
  signature.
- `nv::semantic::literal_thrown` (error): A literal callable rejected its source text.
- `nv::semantic::loader_import` (error): An import calls something other than a loader returning a
  `CodeObject`.
- `nv::semantic::missing_ampersand` (error): A writable-place argument is passed without `&`.
- `nv::semantic::missing_default` (error): An omitted argument has no default in any matching
  overload.
- `nv::semantic::missing_field` (error): A construction omits a field that has no default.
- `nv::semantic::missing_resource` (error): The session did not supply a resource the program reads.
- `nv::semantic::mixed_lambda_parameters` (error): A lambda mixes explicit parameters with implicit
  `$n` parameters.
- `nv::semantic::no_match` (error): No overload matches a call.
- `nv::semantic::non_exhaustive_match` (error): A `match` does not cover every value of its subject.
- `nv::semantic::nonconstant_initializer` (error): A constant is initialized from something other
  than a literal or an earlier constant.
- `nv::semantic::not_callable` (error): A called expression is not callable.
- `nv::semantic::not_interpolatable` (error): No `interpolate` overload of the target builder
  accepts the value. Implement `Display` for its type, or write `\(debug(value))`.
- `nv::semantic::not_iterable` (error): A `for` loop subject implements neither `Iterable` nor
  `Iterator`.
- `nv::semantic::not_writable_place` (error): `&` is applied to an expression that is not a writable
  place.
- `nv::semantic::numeric_literal` (error): A numeric literal does not fit its target type.
- `nv::semantic::opaque_pattern` (error): A pattern destructures a value whose representation is
  opaque.
- `nv::semantic::operation_activation` (error): An operations provider does not supply an operation
  that is in scope.
- `nv::semantic::operation_name` (error): An operation overload is not named after its operation.
- `nv::semantic::operation_receiver` (error): An operation overload does not take `self` as its
  first parameter.
- `nv::semantic::partial_hole` (error): `$` is used outside a call argument.
- `nv::semantic::pattern_shadows` (warn): A pattern binding shadows a name already in scope.
- `nv::semantic::pattern_type` (error): A pattern does not match the type of its subject.
- `nv::semantic::pipeline_insertion` (error): A pipeline stage has no unlabeled parameter to receive
  its input.
- `nv::semantic::pipeline_stage` (error): A pipeline stage cannot accept the inserted value.
- `nv::semantic::pipeline_topic` (error): `$$` is used outside a pipeline stage.
- `nv::semantic::pipeline_var_slot` (error): A pipeline passes a value to a slot that needs a
  writable place.
- `nv::semantic::private_member` (error): A private member is used from another module.
- `nv::semantic::redundant_interpolation` (warn): A string literal holds one interpolated `String`
  and no text. Use the value itself.
- `nv::semantic::reflection_cycle` (error): Reflecting an attribute value requires evaluating that
  same value.
- `nv::semantic::reflection_target` (error): Reflection is applied to a type that is not concrete or
  not of the requested kind.
- `nv::semantic::refutable_pattern` (error): A pattern that can fail is used where every value must
  match.
- `nv::semantic::reserved_name` (error): The reserved root `nv` is bound to another module.
- `nv::semantic::resource_callable` (error): A resource callable has an unsupported signature or
  body.
- `nv::semantic::return_outside_body` (error): `return` is used outside a function or initializer
  body.
- `nv::semantic::return_type` (error): A returned value does not have the declared return type.
- `nv::semantic::shadows_prelude` (warn): A declaration shadows a name the prelude exports.
- `nv::semantic::suspend_not_allowed` (error): An expression may suspend where suspension is
  forbidden.
- `nv::semantic::throw_out_of_defer` (error): A `defer` block throws instead of handling its error.
- `nv::semantic::trait_associated_argument` (error): An associated type or effect argument is
  duplicated or unknown.
- `nv::semantic::trait_bound` (error): A trait bound or constraint is invalid or unsatisfied.
- `nv::semantic::trait_impl` (error): A trait implementation is incomplete, duplicated, or does not
  fit the trait.
- `nv::semantic::type_argument_conflict` (error): Arguments infer different types for one type
  parameter.
- `nv::semantic::type_argument_count` (error): A type is applied to the wrong number of type
  arguments.
- `nv::semantic::type_declaration` (error): A type alias declaration is incomplete.
- `nv::semantic::type_test_unsupported` (error): A type test names a type that cannot be tested at
  run time.
- `nv::semantic::typed_literal_annotation` (error): A typed literal names a target that does not
  accept it.
- `nv::semantic::unexpected_ampersand` (error): `&` is passed to a by-value parameter.
- `nv::semantic::unknown_effect` (error): An effect name or effect operator is unknown in this
  position.
- `nv::semantic::unknown_field` (error): A field name is not declared by the type.
- `nv::semantic::unknown_function` (error): A called function is not declared or imported.
- `nv::semantic::unknown_literal` (error): A typed literal names no visible literal callable, or
  more than one.
- `nv::semantic::unknown_loop_label` (error): A jump names a loop label that no enclosing loop has.
- `nv::semantic::unknown_member` (error): A module has no member with the imported name.
- `nv::semantic::unknown_method` (error): A type has no method with the called name.
- `nv::semantic::unknown_module` (error): A module path does not name a visible module.
- `nv::semantic::unknown_name` (error): A name cannot be resolved in this scope.
- `nv::semantic::unknown_type` (error): A type name cannot be resolved in this scope.
- `nv::semantic::unknown_variant` (error): An enum has no variant with the given name or shape.
- `nv::semantic::unlabeled_field` (error): A labeled payload is supplied without labels, or a
  positional payload with them.
- `nv::semantic::unreachable_code` (warn): Code follows an expression that never completes.
- `nv::semantic::unreachable_pattern` (warn): A `match` arm cannot match because earlier arms cover
  it.
- `nv::semantic::untyped_lambda` (error): A lambda has no expected function type to check against.
- `nv::semantic::var_capture_escapes` (error): An escaping lambda or partial application retains a
  writable place.
- `nv::semantic::var_parameter_default` (error): A writable-place parameter has a default value.

## `nv::annotation`

- `nv::annotation::invalid_reference` (error): An entity reference argument does not name a
  declaration of the expected kind.
- `nv::annotation::non_constant_argument` (error): An attribute argument is not a compile-time
  constant.
- `nv::annotation::not_a_lint` (error): A lint attribute names a diagnostic whose default level is
  `.Error`. Errors cannot be allowed, warned or denied.
- `nv::annotation::unmet_expectation` (error): An expected diagnostic was not reported on the
  annotated statement or declaration.

## `nv::contract`

- `nv::contract::escaping_callback` (error): A callback guaranteed to run in place can escape the
  call.
- `nv::contract::invalid_contract` (error): A contract attribute is malformed or names parameters it
  cannot constrain.
- `nv::contract::invocation_count` (error): A callable does not invoke a callback as often as its
  contract promises.
- `nv::contract::unverified` (error): The checker cannot prove that a callable keeps its declared
  contract.

## `nv::eval`

- `nv::eval::arithmetic` (error): Compile-time arithmetic overflowed or divided by zero.
- `nv::eval::limit` (error): Compile-time evaluation exceeded its execution budget or nesting limit.
- `nv::eval::malformed_text` (error): Compile-time evaluation could not decode a string literal.
- `nv::eval::thrown` (error): A compile-time expression threw an error.

## `nv::project`

- `nv::project::annotation` (error): A package or workspace manifest directive is malformed.
- `nv::project::dependency_cycle` (error): Package dependencies form a cycle.
- `nv::project::duplicate_package_name` (error): Two packages in one workspace use the same name.
- `nv::project::nested_workspace` (error): A workspace manifest appears inside another workspace.
- `nv::project::package_outside_workspace` (error): A workspace member names a package outside the
  workspace directory.
- `nv::project::reserved_package_name` (error): A package uses the reserved name `nv`.
- `nv::project::unknown_dependency` (error): A dependency names a package that the workspace does
  not contain.

## `nv::test`

- `nv::test::only` (warn): A test is marked `only: true`. Remove the flag before committing; `nieve
  test --ci` will fail the run while any remain.

## `nv::lint`

- `nv::lint::unused_import` (warn): An imported name is never used in this file.
- `nv::lint::unused_binding` (warn): A local binding is never read.
- `nv::lint::unused_parameter` (warn): A parameter is never read.
- `nv::lint::allow_without_effect` (warn): `#[lint::allow]` does not silence any diagnostic in its
  scope.
- `nv::lint::long_function` (warn): A function body has more statements than the configured maximum.
- `nv::lint::public_requires_explicit` (allow): A public function should declare its requirements
  explicitly. Off by default until requirements land.

## `nv::requirement`

- `nv::requirement::unsatisfied` (error): An entry point, an explicit contract, or a host start
  needs a requirement nobody provides.
- `nv::requirement::not_in_contract` (error): The body needs a requirement that the written
  `requires` clause does not cover.
- `nv::requirement::provider_type` (error): `provide` receives a value whose type is not the
  requirement's declared type.
- `nv::requirement::host_only` (error): Guest code tries to `provide` a `#[requirement::host]`
  requirement.
- `nv::requirement::runtime_in_comptime` (error): A runtime requirement is used where only
  compile-time evaluation is allowed.
- `nv::requirement::unused_in_contract` (warn): A written `requires` clause names a requirement the
  body never needs.
- `nv::requirement::unused_provide` (warn): A `provide` whose body never looks the requirement up.
- `nv::requirement::undeclared_grant` (warn): A script reaches a host requirement its `run::grants`
  does not declare.
