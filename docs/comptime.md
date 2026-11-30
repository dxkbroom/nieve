# Compile-time evaluation and macros

## Hash syntax

The established attribute syntax uses `#[...]` (outer) and `#![...]` (inner). The broader preferred direction is that `#` introduces an explicit compile-time facility. The following additional forms are proposals, not finalized grammar.

| Syntax | Proposed meaning |
| --- | --- |
| `#name(...)` | Compile-time invocation or macro expansion |
| `#(...)` | Compile-time expression |
| `#{...}` | Compile-time block |

```nieve
let size = #(1024 * 64)
let pattern = #Regex("^[a-z]+$")
let table = #{
    // Compute a materializable value.
}
```

Ordinary constructors retain ordinary execution semantics; explicit compile-time constructor evaluation is not necessarily the same as contextual literal interpretation.

Attribute arguments and specialized compile-time callable bodies already establish a compile-time context, so repeated hash markers are not preferred for ordinary nested compile-time calls.

```nieve
#![scope::import(json(path("config.json")), value: config)]
```

## Macro direction

A macro is a proposed specialized callable that materializes syntax, rather than a value or attribute effect.

```nieve
macro measure(_ expression: Syntax<Expression>) -> Syntax<Expression> {
    // Construct syntax that measures the expression at runtime.
}

let elapsed = #measure(process_users())
```

The macro runs during compilation. Its expansion may execute at runtime. Syntax parameters are not automatically evaluated as runtime values.

Attributes primarily produce effects attached to entities; loaders produce reusable CodeObjects; macros expand at invocation sites. Controlled declaration generation effects may eventually bridge attributes and macros without exposing unrestricted compiler mutation.

## Materialization

| Construct | Result |
| --- | --- |
| Attribute | Typed effects |
| Searcher | Resource descriptor |
| Loader | CodeObject |
| Compile-time function | Materializable value |
| Macro | Syntax |
| Literal interpreter | Validated typed value |

These operations should track dependencies, provenance, permissions, execution budgets and cache invalidation. A restricted compile-time FuseVM environment is an implementation direction to investigate, not an established VM API.

## Open decisions

Hash invocation and block grammar, compile-time function eligibility, syntax quotation and splicing, hygiene, macro expansion ordering, typed versus untyped expansion, whether macros always require an explicit marker, and compile-time execution restrictions. No macro system is finalized.
