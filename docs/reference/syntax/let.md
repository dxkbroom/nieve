---
id: nv::syntax::let
aliases: [let]
title: Local bindings
description: Bind values with let, var, and const.
---

Write `let name = expression;` to introduce a local binding. Nieve infers the type from the
initializer. An explicit annotation, as in `let name: Int = expression;`, checks the initializer
against that type.

With inlay hints enabled, the language server displays the inferred type after an unannotated `let`
binding. A [code action](../lsp/code_action.md) can write that annotation or omit an explicit
`: Type`.

## Example

```nieve
function nested(_ input: Int) -> Int {
    let result = {
        let input = input;
        input
    };
    result
}
```

A binding is visible after its semicolon through the end of the block, including in nested blocks. A
nested binding can shadow an outer binding or parameter. Its initializer still sees the outer name.
Declaring the same name twice in one block is an error.

Use `let` for a binding whose value stays fixed. Use `var` to allow assignment after initialization.
Both require an initializer.

```nieve
function next_attempt(_ attempts: Int) -> Int {
    var count = attempts;
    count = add(count, 1);
    count
}
```

Use `const` for a compile-time value at module or block scope. Constant initializers currently
accept numbers, explicitly typed numeric literals, strings, booleans, `()`, and names of earlier
constants.

Constant names use `SCREAMING_SNAKE_CASE`. Start with an uppercase letter, then use uppercase
letters and digits with single underscores between words.

```nieve
const STANDARD_RETRY_DELAY_MS = 250;
```

An expression followed by a semicolon discards its result. The final expression without a semicolon
supplies the block's value. A block without a final expression has type `Unit`.

See [mutation](mutation.md) for writable fields, receivers, and parameters.

Collection initializers can use a binding annotation to determine their collection and element
types, as in `let values: Set<Int> = [];`. A direct `#:` initializer already specifies its type. See
[collection initializers](collection.md) and [numeric literals](numeric.md).

## Destructuring and conditional binding

Use a [pattern](patterns.md) on the left side of `let` to bind parts of a value. A
destructuring binding takes its type from the initializer. It must match every possible
initializer value unless it has an `else` block.

```nieve
struct Window { start: Int, end: Int }

function start_of(_ window: Window) -> Int {
    let Window(start:, ..) = window;
    start
}
```

A `let … else` keeps the pattern bindings in scope after the semicolon. If the pattern
fails, the `else` block runs and must have type `Never`.

```nieve
struct MissingPort {}

function require_port(_ port: Option<Int>) -> Int throws MissingPort {
    let .Some(value) = port else {
        throw(MissingPort())
    };
    value
}
```

Use `if let` to keep bindings inside the branch that matched. A chain can include `else if`
and `else if let`. If there is no `else`, the branch and the whole expression have type `Unit`.
When using `if let` as a statement, add a semicolon after its closing brace.

```nieve
function label(_ configured: Option<Int>, _ defaults: Option<Int>) -> String {
    if let .Some(80) = configured {
        "http"
    } else if let .Some(_) = defaults {
        "fallback"
    } else {
        "unset"
    }
}
```
