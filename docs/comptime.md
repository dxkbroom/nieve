# Compile-time evaluation and macros

## Qualified hash syntax

The preferred direction is a family of qualified `#` prefixes, each establishing a distinct semantic
and completion entry point. This replaces the earlier ambiguous bare `#name(...)` direction.

| Syntax | Meaning | Completion target |
| --- | --- | --- |
| `#[...]` | Outer attribute | Visible attributes applicable to the following entity |
| `#![...]` | Inner attribute | Visible attributes applicable to the containing scope |
| `#:Type(...)`, `#:name(...)` | Typed literal interpretation | Visible literal interpreters and eligible associated types |
| `#=fn(...)` | Compile-time invocation | Compile-time eligible callables |
| `#=(...)` | Explicit compile-time expression | Eligible expressions |
| `#={...}` | Explicit compile-time block | Eligible declarations and expressions |
| `#!macro(...)` | Macro expansion (prefix preferred, macro semantics provisional) | Visible macros |

`#![` and `#!Identifier` are distinguished by the following token. Exact lexer/parser and recovery
rules remain to be specified. The bare hash is not a proposed generic invocation syntax.

```text
let size = #=multiply(1024, 64);
let pattern = #:Regex("^[a-z]+$");
let total = #=(add(10, 20));
let table = #={
    let values = generate_values();
    sort(values)
};
```

`#:` selects a literal callable with its own signature and generic arguments. It can receive exact
source input rather than already evaluated values. See [typed literals](typed_literals.md). Ordinary
constructors retain ordinary execution semantics. Type annotations do not trigger domain literal
interpretation.

Attribute arguments and specialized compile-time callable bodies already establish compile-time
contexts, so repeated `#=` markers are not preferred for ordinary eligible nested calls. `#:` still
explicitly selects literal interpretation inside such contexts.

```text
#[meta::doc(#:md("Returns the **active** user."))]
#![scope::import(json(path("config.json")), value: config)]
```

The attributes above illustrate separate attachment modes, not a valid combined attachment sequence
on their own.

## Attribute evaluation

Nieve checks the argument with ordinary name, overload, and type resolution before evaluating it.
Integer arithmetic, Boolean and string comparisons, string concatenation, interpolated strings
with constant holes, conditionals, matches,
local bindings, and loops over list values are supported. Expressions can construct enum values,
construct records by supplying every field, and read fields of those records. Calls use either a
supported compiler intrinsic or a compile-time helper selected by overload resolution. Checked
expressions lower through the shared HIR and IR pipeline and execute on FuseVM.

```nieve
attribute estimate(_ value: Int, bonus extra: Int = 2) -> Int {
    add(value, extra)
}

#[estimate(if less_than(2, 3) { 10 } else { 0 })]
fn conduct() -> Int { 12 }
```

An attribute body uses the evaluated arguments as parameters. Omitted arguments are evaluated
from their defaults in parameter order. The body runs in the declaration's scope and can read
compile-time constants. Evaluation has an execution budget and a nesting limit. Integer overflow,
division by zero, and throws report diagnostics at the use that triggered evaluation.

## Compile-time helpers

Mark a module-level function with `#[meta::comptime]` to let compile-time expressions call it.
Its body must use the supported evaluator constructs. A `var` parameter is written back to the
caller's local or field when the helper returns, so helpers can fill a builder. It can declare
`throws`. The compiler execution environment supplies reflection and tracked resources.
Runtime host calls
and suspension are unavailable in this environment.

Interpolated literals evaluate at compile time when every hole is constant and its `interpolate`
overload is a compile-time helper, as the bundled concrete `StringBuilder` and `Markdown`
overloads are. The evaluator does not dispatch the generic
`Display` overload, so a hole of a user type needs a concrete compile-time overload.

```nieve
#[meta::comptime]
fn doubled(_ value: Int) -> Int {
    add(value, value)
}

attribute capacity(_ value: Int);

#[capacity(doubled(4))]
fn configure() -> Unit {}
```

Calls in ordinary function bodies still use normal function resolution. The same helper can be
called from a literal interpreter, an attribute expression, or a resource loader. Nested
compile-time calls share the invoking expression's execution budget and nesting limit.

## Macro direction

A macro is a proposed specialized callable that materializes syntax, rather than a value or
attribute effect.

```text
macro measure(_ expression: Syntax<Expression>) -> Syntax<Expression>;

let elapsed = #!measure(process_users());
```

The macro runs during compilation. Its expansion may execute at runtime. Syntax parameters are not
automatically evaluated as runtime values. Attributes primarily produce effects attached to
entities; loaders produce reusable CodeObjects; macros expand at invocation sites. Controlled
declaration generation effects may eventually bridge attributes and macros without exposing
unrestricted compiler mutation.

## Materialization

| Construct | Result |
| --- | --- |
| Attribute | Typed effects |
| Searcher | Resource descriptor |
| Loader | CodeObject |
| Compile-time function | Materializable value |
| Macro | Syntax |
| Literal interpreter | Validated typed value |

These operations should track dependencies, provenance, permissions, execution budgets and cache
invalidation. Compile-time capability environments are separate from runtime environments. Packages
may supply extensions, but installing a package is not unrestricted authority to execute native code
or access the host. Editor services have separate activation and authority; see
[tooling extensions](tooling.md). Nieve supplies the restricted compile-time environment through
its own FuseVM runner and tracks compiler-service dependencies in Salsa.

## Open decisions

Compile-time eligibility contracts, syntax quotation and splicing, hygiene, macro expansion
ordering, typed versus untyped expansion, precise prefix grammar, compile-time execution
restrictions and dependency bootstrap. No macro system is finalized. Runtime representation and
execution implementation are deliberately deferred.
