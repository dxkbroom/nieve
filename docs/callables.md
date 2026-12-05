# Callables, partial application, and composition

The current frontend is documented in the [function](reference/syntax/function.md),
[lambda](reference/syntax/lambda.md), [pipeline](reference/syntax/pipeline.md), and
[partial application and composition](reference/syntax/composition.md) reference pages. This note
is the design specification those pages implement.

A callable is a first-class value whose type uses the word `function`, with labels as part of the
type and defaults not part of the type:

```nieve
function(to name: String) -> String throws NetworkError
```

There is no short `(Int) -> Int` form. How requirements are written in a function type is still
open; do not specify it here. See [signatures](signatures.md) and the
[function reference](reference/syntax/function.md).

Lambdas inhabit those types; see [lambdas](lambdas.md). Pipelines thread a value through stages;
see [value flow](value_flow.md). This page is the specification for first-class references, `$`
holes, `>>`, and derived signatures.

## First-class references

A function name without `()` is a function value. Overload choice uses the expected `function(...)`
type. An ambiguous name without that evidence is `nv::semantic::ambiguous_call`.

```nieve
function despawn(_ id: Int) -> Int { id }

function apply(_ action: function(_ id: Int) -> Int, _ id: Int) -> Int {
    action(id)
}

function stored(_ id: Int) -> Int {
    let action: function(_ id: Int) -> Int = despawn;
    apply(action, id)
}
```

Labels are part of the type. `function(to name: String) -> String` is not inhabited by
`function(_ text: String) -> String`. Thrown errors on a function value must be allowed by the
expected type.

A call still means a call. `multiply(2)` is not implicit partial application.

UFCS was considered and rejected. Free functions cannot be called with a dot. Only a type's own
methods use `.`. Extensions are the future way to add more dot members and are out of scope.

## Partial application

`$` is a hole in argument position. A call that contains one or more holes specializes the callee
instead of invoking it. Each `$` is a distinct remaining parameter. `multiply($, $)` is binary.
Multiplying a value by itself is `{ multiply($0, $0) }`.

Remaining parameters keep their external labels, order, types, unbound defaults, and thrown errors.
Partial application does not turn a labeled parameter into a positional one.

```nieve
function multiply(_ x: Int, _ y: Int) -> Int { x }
function connect(host: String, port: Int = 443) -> Int { 1 }
function apply(_ action: function(_ value: Int) -> Int, _ value: Int) -> Int {
    action(value)
}

function run() -> Int {
    let double: function(_ x: Int) -> Int = multiply($, 2);
    apply(double, 3)
}

function local() -> Int {
    let connect_local = connect(host: "localhost", port: $);
    connect_local()
}
```

`connect_local` is still called with the `port` label when the argument is supplied. Writing `$` on
a defaulted parameter preserves that default, so the later call may omit it. `$` is not a way to
force a defaulted parameter to become required.

A bare `$` outside a call argument is `nv::semantic::partial_hole`.

Bound arguments are evaluated when the specialized callable is built, not on each later call.
Effects of those arguments belong to construction. Effects of the original callable belong to later
invocation.

```nieve
struct TokenError {}
type Sender = function(_ body: String) -> Int;
function load_token() -> String throws TokenError { "t" }
function send_message(_ body: String, token: String) -> Int { 1 }

function build() -> Sender throws TokenError {
    send_message($, token: load_token())
}
```

`load_token()` runs when `build` constructs the sender. A lambda that calls `load_token()` in its
body keeps that throw on later invocation, because the call is in the lambda body rather than in a
bound argument.

Hover and inlay on the specialized binding show the derived `function(...)` type. Navigation from
the callee name still reaches the original declaration.

## Composition

`>>` takes callable values and produces a callable. It does not insert arguments the way `|>`
does. The composed callable keeps the first stage's input signature, labels included, and the last
stage's return type. Each later stage must accept the previous result as a single unlabeled
argument. A labeled later parameter needs an explicit adapter, usually a lambda.

```nieve
function plus(_ x: Int, _ y: Int) -> Int { x }
function as_text(_ value: Int) -> String { "1" }
function trim(_ value: String) -> String { value }
function lowercase(_ value: String) -> String { value }
function replace(_ value: String, _ from: String, with: String) -> String { value }
function greet(to name: String) -> String { name }

function numbers() -> function(_ x: Int, _ y: Int) -> String {
    plus >> as_text
}

function slug() -> function(_ value: String) -> String {
    trim >> lowercase >> replace($, "-", with: "_")
}

function named() -> function(_ value: String) -> String {
    trim >> { value -> greet(to: value) }
}
```

`>>` uses the same chaining layer as `|>`: left-associative, written as a chain of stages. The two
operators do not mix in one chain. Group with a block if a pipeline result must be composed, or a
composed callable must be used as a pipeline stage.

Factories run during construction. `create_normalizer(config) >> trim` calls `create_normalizer`
when the composition is built, then composes the resulting callable with `trim`.

Thrown errors from the stages combine as ordinary `throws` unions. Requirements in function types
are still open and are not specified for `>>`.

A later stage that cannot accept the previous result is `nv::semantic::composition_stage`.
`multiply(2)` in a composition is still a call, not a hole.

## Derived signatures

Partial application and composition do not rewrite source into a new function declaration. The
analyzer derives a `function(...)` type from `function_signature`, `infer_body`, and
`function_effects`. Hover shows that derived type on the binding and the original declaration on
the callee name.

## Non-goals

| Deferred or rejected | Status |
| --- | --- |
| `pipe()` / `flow()` | Wait for variadic generics |
| Automatic currying | Rejected; `multiply(2)` is a call |
| `curry()` / `uncurry()` | Out of scope |
| Backward composition | Out of scope |
| UFCS | Considered and rejected |
| Extension methods | Future work |
| Requirements in function types | Open; leave unspecified |
| Pattern matching, `match`, destructuring | Implemented in the [pattern frontend](reference/syntax/patterns.md) |

Overload families, operations, and inherent methods stay in [signatures](signatures.md),
[operations](operations.md), and [methods](reference/syntax/methods.md).
