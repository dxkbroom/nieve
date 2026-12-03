# Callable declarations, composition and operations

Status: expanded design working document. This supersedes the earlier `callables.md` discussion
draft, retaining its shared signature and overload model. Examples are Nieve sketches, not
executable language specifications. **Established** means inherited from the existing design;
**preferred** means a direction favored in discussion; **experimental** means a proposal needing
validation.

## 1. Design goals

- One semantic callable infrastructure for functions, methods, associated functions, lambdas,
  attributes, loaders, searchers and host-provided declarations.
- Swift-inspired argument labels, Rust-inspired expression blocks, Kotlin-inspired implicit lambda
  parameters and Strykelang-inspired pipelines.
- Small privileged syntax; predictable resolution; rich analyzer projections rather than mandatory
  call-site noise.
- Stable vocabulary of operations with type-specific signatures, not a universal signature for every
  verb.
- Explicit module ownership and imports; no ambient changes to foreign types.

## 2. Shared signature grammar (established)

Distinct declaration kinds have distinct semantic contracts but share a function-like grammar.
`function`, `attribute`, `loader`, `searcher`, and `literal` are preferred; `macro` is proposed.
Examples below adopt the newer preferred semicolon and tail-expression style.

```nieve
function connect(host: String, port: Int = 443) -> Connection {
    // ...
}

searcher path(_ location: Path) -> Resource {
    // ...
}

loader json(_ resource: Resource) -> CodeObject {
    // ...
}

attribute doc(_ content: Markdown) -> DocumentationEffect {
    DocumentationEffect(content)
}

function repeat<T>(_ value: T, times count: Int) -> List<T>
when T: Clone, greater_than_or_equal(count, 0) {
    // ...
}
```

Positional arguments, external and internal labels, defaults, generics and overloads are shared
directions. Swift-style `_` labels and exact generic grammar remain provisional. `when` is preferred
for Rust-inspired type constraints and Elixir-inspired value guards. The named comparison in the
example anticipates the experimental operation vocabulary, not an existing primitive.

A function type uses the full word `function`, not a short `(Int) -> Int` form. Labels are part of
the type; defaults are not. See [signatures](signatures.md#6-rich-callable-types). UFCS was
considered and rejected.

### Swift inspiration

```swift
func repeatValue<T>(_ value: T, times count: Int) -> [T] {
    Array(repeating: value, count: count)
}
let values = repeatValue("snow", times: 3)
```

Adopt external/internal naming and `_` for an omitted external label. Do not automatically adopt
Swift's entire overload ranking, argument omission or initializer system. In Nieve, the same
convention should apply to all callable kinds, including compile-time declarations and native host
callables.

### Rust and Elixir constraints

```rust
fn duplicate<T>(value: T) -> (T, T)
where T: Clone {
    (value.clone(), value)
}
```

```elixir
def classify(n) when n < 0, do: :negative
def classify(n) when n == 0, do: :zero
def classify(n) when n > 0, do: :positive
```

Adopt the distinction between static constraints and value guards, with a shared `when` spelling. Do
not assume an Elixir-style ordered runtime clause system for all overloads.

## 3. Overload families (established)

```nieve
function connect(host: String, port: Int) -> Connection { /* ... */ }
function connect(socket: Path) -> Connection { /* ... */ }

function classify(_ value: Int) -> String
when less_than(value, 0) { "negative" }

function classify(_ value: Int) -> String
when equals(value, 0) { "zero" }

function classify(_ value: Int) -> String
when greater_than(value, 0) { "positive" }
```

Overloads discriminate by arity, labels, types and constraints. Static resolution and runtime guard
dispatch are distinct; the analyzer identifies the family before a runtime guard executes.
Side-effect-free guards are preferred; compile-time guards obey compile-time restrictions.

```nieve
attribute import(_ source: CodeObject) -> ScopeEffect {
    ScopeEffect.bind(source.prelude)
}

attribute import(_ source: CodeObject, members: List<Name>) -> ScopeEffect {
    ScopeEffect.bind(source.select_members(members))
}
```

Open: ranking, guard ordering and exhaustiveness, defaults, typed literals, ambiguity,
return-type-only overloads, generic constraints, family identity and metadata. No silent arbitrary
tie-breaking. Literal interpretation should follow `typed_literals.md`, not probe unrelated parsers
to choose a candidate.

## 4. Expression blocks and statements (preferred)

A block produces its final unterminated expression; a terminated expression discards its value.
Explicit `return` remains useful for early return. The exact set of constructs that require
semicolons is open.

```nieve
function double(_ value: Int) -> Int {
    multiply(value, 2)
}

let total = {
    let subtotal = add(price, tax);
    multiply(subtotal, quantity)
};

let discarded = {
    multiply(2, 3);
}; // Unit

let port = if development { 8080 } else { 443 };
```

Rust inspiration:

```rust
let total = {
    let subtotal = price + tax;
    subtotal * quantity
};
let discarded = { 2 * 3; }; // ()
```

Adopt tail expressions, not necessarily Rust's unit spelling, ownership or complete punctuation
rules. Decide whether unused non-Unit expressions trigger warnings and how `return`, `break`,
`throw` and `defer` interact with nested expression blocks.

## 5. Lambdas

Shipped syntax and typing live in [lambdas](lambdas.md). Implicit parameters are `$0`, `$1`, … of
the nearest lambda. Explicit headers use `{ a, b -> ... }`. Mixing the two in one lambda is an
error. A trailing lambda is the last argument of the call:
`users.filter { $0.active }` means `users.filter({ $0.active })`. Types use `function(...)`, not a
short `(Int) -> Int` form.

The notes below keep the earlier comparison with Kotlin, Swift, and Rust. Prefer `$n` over `it`.
`self` denotes a receiver; `$$` will be the pipeline topic in later work. These roles do not
implicitly bleed into each other.

```nieve
let names = users |> map { it.name };
let names = users |> map { |user| user.name };
let add_pair = { |a: Int, b: Int| add(a, b) };
let names = groups |> map { |group|
    group.users |> map { |user| "${group.name}: ${user.name}" }
};
```

Kotlin:

```kotlin
val names = users.map { it.name }
val names2 = users.map { user -> user.name }
```

Rust:

```rust
let names: Vec<_> = users.iter().map(|user| &user.name).collect();
```

Swift:

```swift
let names = users.map { user in user.name }
let names2 = users.map { $0.name }
```

Take trailing lambdas and `it` from Kotlin, explicit names from all three, and consider Rust-like
`|...|` inside a block. Do not adopt numbered shorthand parameters initially; names are clearer for
nesting. A nested implicit `it` shadows the outer one; use an explicit outer name when needed.
Require contextual arity/type evidence before introducing `it`; unresolved arity should diagnose
rather than guess.

Do not assume automatic currying or placeholder-generated functions. `map(_.name)` would compete
with pipeline `_`; prefer `map { it.name }`. Capture by value/reference, escaping closures, closure
identity, trailing-lambda label rules, empty lambdas and overload inference remain open. A lambda
body is an ordinary expression block.

## 6. Pipelines (preferred)

Use one general `|>` operator. Proposed default: pass the left-hand value as the first positional
argument of the right-hand call when no placeholder occurs. `_` explicitly places that value,
including nested argument expressions and receivers.

```nieve
value |> transform(a, b);          // transform(value, a, b)
value |> transform(a, _, b);       // transform(a, value, b)
value |> save(encode(_));          // save(encode(value))
value |> write(to: path, data: _); // write(to: path, data: value)
value |> _.normalize();            // value.normalize()
value |> _.name;                   // value.name
value |> Type::convert();          // Type::convert(value)
```

The left operand evaluates exactly once and before the stage's other argument expressions. Repeated
placeholders refer to the same evaluated value; validity of repeated consumption depends on the
future ownership model. A placeholder belongs to its nearest pipeline stage; whether it may appear
inside a nested closure is unresolved (initially forbid implicit capture across lambda boundaries).
Labels still follow the ordinary call rules; no automatic guessing of a missing external label. Bare
`value |> f` versus required `value |> f()` remains open; the latter favors explicit call syntax.

```nieve
let output = generate_id() |> pair(_, _);
// Conceptual lowering, not an AST substitution that duplicates evaluation:
let output = {
    let temp = generate_id();
    pair(temp, temp)
};
```

Ordinary calls preserve `Option`, `Result`, tasks and other containers. No automatic unwrapping.
Typed failure and suspension propagate according to callable effects, not special pipeline rules.

### Inspiration and alternatives

Strykelang's pipe-forward and threading forms inspired first-argument placement and arbitrary
placeholders. Its documentation describes `|>` and compact thread aliases including `~>`, `->>`,
`thread` and `t`; `_`/`$_` appear in threaded calls. A representative pipe example (check exact
release grammar before treating it as a test):

```text
x |> f(a, b)
x |> f(a, _, b)
```

Take placement flexibility; avoid compact shell-oriented thread aliases and multiple topic-variable
spellings initially. We do not adopt a separate error or async pipeline operator. Exact Strykelang
version-specific grammar should be independently regression-checked against its reference.

Clojure offers thread-first, thread-last and named threading:

```clojure
(-> user (assoc :active true) (dissoc :password))
(->> numbers (filter even?) (map inc) (reduce +))
(as-> 10 x (+ 2 x) (/ x 3) (- 100 x))
```

Take arbitrary placement; do not multiply operators for parameter order or nil propagation
(`some->`).

OCaml pipes function values rather than rewriting call argument lists:

```ocaml
let result = numbers |> List.filter is_even |> List.map double
```

Take module-oriented composition; do not make automatic currying a prerequisite. Currying interacts
with labels, overloads, defaults, and variadics. Partial application can be studied independently.

Kotlin's `also` inspires an ordinary `tap` operation:

```kotlin
val user = loadUser().also { logger.debug(it.toString()) }
```

```nieve
let user = load_user(id)
    |> tap { logger.debug(it); }
    |> validate_user();
```

`tap` runs a callback and returns the original value, propagating callback effects. It is not a
special pipeline operator. Ordinary pipeline stages returning Unit pass Unit onward.

## 7. Methods and associated functions (preferred)

The type's own package owns its official interface. Multiple inherent `impl` blocks may appear in
any module of that package, and not from outside it. A receiver determines whether an associated
callable is an instance method; no `static` keyword is needed. UFCS was considered and rejected:
free functions cannot be called with a dot. Extensions are the future way to add more dot members.

```nieve
impl User {
    function new(_ name: String) -> User { /* ... */ }
}
impl User {
    function display_name(self) -> String { self.name }
    function from_json(_ source: String) -> User throws JsonError { /* ... */ }
}
```

```nieve
user.display_name();
User::display_name(user);
user |> User::display_name();
user |> _.display_name();
User::from_json(source);
```

These identify one callable when equivalent (including effects and docs), not unrelated wrappers.
`user.display_name()` and `User::display_name(user)` are the same method. PascalCase enum variants
are preferred; `Option::Some` and contextual `.Some` do not conflict lexically with snake_case
member names. A leading-dot pipeline receiver shorthand is optional; explicit `_` already works.
Pipeline method stages such as `user |> _.display_name()` wait for the pipeline stack.

Rust inspiration:

```rust
impl User {
    fn name(&self) -> &str { &self.name }
}
let a = user.name();
let b = User::name(&user);
```

OCaml shows that type-associated operations can live in modules without object methods. Clojure uses
namespace functions and protocols, with JVM interop for object methods. Keep methods for
discoverability, receiver semantics and clear ownership; pipelines remain complementary rather than
mandatory.

The checker supports receiverless construction requirements in implementations of the built-in
collection traits. See the [collection initializer reference](reference/syntax/collection.md).

## 8. Named extensions and coherence (experimental)

UFCS is not deferred and is not how extra dot members will appear. Extensions are that future
mechanism, and they are out of scope for the current checker.

```nieve
extension StringUtilities for String {
    function slugify(self) -> String { /* ... */ }
    function random(length: Int) -> String { /* ... */ }
}
```

Extensions have their own identity, namespace, origin, metadata and callable families. Prefer
explicit qualification to importing foreign methods into `.` resolution. They cannot modify type
layout or access private state merely by extending a type.

```nieve
#![scope::import(text::utilities, extensions: [StringUtilities])]
let slug = text |> StringUtilities::slugify();
```

`extensions:` is a proposed selector, not existing import grammar. Alias syntax remains unresolved.
`::` continues to qualify modules, types, traits or extensions; `.` is reserved for the official
instance interface under this proposal. No dedicated extension operator is needed. Importing a name
must not activate a conformance automatically. CodeObjects may describe extension declarations in
`symbols`; no new top-level collection is assumed.

Rust extension traits permit a locally defined trait for an external type, but orphan/coherence
rules generally prevent implementing an external trait for an external type. A newtype often solves
this at the cost of wrapping.

```rust
trait Slugify { fn slugify(&self) -> String; }
impl Slugify for String {
    fn slugify(&self) -> String { self.to_lowercase().replace(' ', "-") }
}
```

Kotlin extensions are statically resolved; applicable members win. Swift permits retroactive
conformances, with warnings for foreign-type/foreign-protocol cases. Neither transparent member
injection nor globally competing retroactive conformances is preferred.

Proposed scoped evidence:

```nieve
extension JsonDocument for Document {
    impl Serialize {
        function serialize(self) -> Buffer { /* ... */ }
    }
}

function export_document(_ document: Document) {
    #![scope::conformance(JsonDocument)]
    save(document, to: "document.json");
}
```

`scope::conformance` is a hypothetical compile-time materialized effect that selects a witness,
separate from `scope::import`. Generic calls could receive a witness/dictionary without wrapping the
value. Canonical conformances should remain coherent. Ambiguous witnesses must diagnose;
equality/hash evidence must remain consistent for a collection's lifetime. Associated types, dynamic
trait values, witness escape and package versioning are unresolved. This is not an adopted extension
specification.

## 9. Operations: stable verbs, flexible callable contracts (preferred concept)

`nv::op` is the bundled vocabulary for core operations. The
[operations reference](reference/syntax/operations.md) describes the implemented declaration,
provider, and activation syntax.
**Standardize the semantic identity and meaning of the operation, not every callable signature.**
This supersedes the narrower earlier idea that each operation is merely a generic forwarding
function to a fixed-signature trait.

```nieve
#![scope::import(nv::op, members: [get, reverse, map])]
get(users, at: 3);
get(settings, key: "port");
get(image, x: 10, y: 20);
get(matrix, row: 2, column: 4);
reverse(buffer, chunks_of: 4);
reverse(text, by: .Grapheme);
```

Each implementation owns its labels, arity, defaults, parameter types, overloads, output,
documentation and effects. A common name does not imply identical semantics beyond the documented
operation meaning. Dispatch evidence and which argument is the designated operand must be defined;
receiver-first is a candidate, not a commitment to arbitrary multiple dispatch.

```nieve
impl Buffer {
    #[op::implements(nv::op::reverse)]
    function reverse(self) -> Buffer { /* ... */ }

    #[op::implements(nv::op::reverse)]
    function reverse(self, chunks_of size: Int)
        -> Buffer throws InvalidChunkSize { /* ... */ }
}
```

The attribute is illustrative. The registration might instead use a dedicated operation declaration
or descriptor. Free functions and host callables may contribute where authorized. An operation
descriptor should relate stable identity to candidate callable descriptors; it need not itself
pretend to have a single universal signature. Overload resolution selects the concrete callable; the
analyzer reports its actual effects and documentation. Imports bind an operation identity and do not
globally mutate its implementations.

### Inspirations and differences

Lua metamethods delegate language behavior to type-associated implementations:

```lua
local mt = { __add = function(a, b) return a.n + b.n end }
local a = setmetatable({n = 2}, mt)
local b = setmetatable({n = 3}, mt)
print(a + b)
```

Python offers callable operator equivalents:

```python
from operator import add, getitem
add(2, 3)
getitem([10, 20], 1)
```

Rust uses fixed protocol contracts with associated output types:

```rust
use std::ops::Add;
fn sum<T: Add<Output = T>>(a: T, b: T) -> T { a + b }
```

Julia generic functions allow methods with different argument signatures:

```julia
measure(x::Number) = abs(x)
measure(x::AbstractString, unit::Symbol) = length(x)
```

Take Lua's protocol orientation, Python's callable vocabulary, Rust's enforceable generic
constraints and Julia's idea of an operation family. Do not adopt magic dunder names, a universal
fixed signature for every operation, or unrestricted open-world method insertion. Julia's full
multiple dispatch is a separate decision.

### Generic contracts remain separate

Knowing that a type participates in `reverse` does not establish that `reverse(value)` is callable,
returns the same type or is infallible. A trait can guarantee a particular usable signature:

```nieve
trait Reversible {
    function reverse(self) -> Self;
}
function reversed<T>(_ value: T) -> T
when T: Reversible {
    Reversible::reverse(value)
}
```

A future contract could explicitly link this trait method to `nv::op::reverse`. Do not assume an
operation name alone proves the contract. Generic `map` across containers raises associated generic
types/type-constructor abstractions and effect polymorphism; avoid committing to higher-kinded types
solely for it.

## 10. Named computation and parentheses (updated direction)

Prototype named operations instead of arithmetic/comparison/indexing and compound-assignment
operators. Pipeline composition mitigates deeply nested calls.

```nieve
#![scope::import(nv::op)]
let total = price |> add(tax) |> multiply(quantity) |> subtract(discount);
count = add(count, 1);
add_assign(count, 1); // mutation semantics depend on the reference model
let pixel = get(image, x: 10, y: 20);
```

A curated `nv::op` prelude may be imported through the existing scope attribute. Whether it is
implicitly available is unresolved. Preserve distinction between pure and mutating operations. No
assumption that an ordinary by-value argument can mutate a binding.

Conventional `a + b * c` relies on precedence; `add(a, multiply(b, c))` states the tree explicitly.
Consider reserving parentheses for callable signatures/invocation rather than grouping, tuples or
unit literals. This is a hypothesis, not a ban already adopted. Function types use the word
`function` with a parameter list; they are not a short `(Int) -> Int` form. Tuples, casts, unary
signs and unit syntax need independent solutions. Braced expression blocks can provide explicit
grouping where valid.

Short-circuiting cannot be implemented by eager `and(a, b())` without changing behavior. Prefer
explicit lazy callbacks or control-flow constructs:

```nieve
if authenticated {
    if has_permission() { perform_action(); }
}
// Alternative library API, if specified:
and_then(authenticated, { has_permission() });
```

Test numeric algorithms, graphics, bit manipulation, conditions and dense algebra before removing
familiar operators. Structural punctuation (`=`, `.`, `::`, `->`, `=>`, `|>`, `;`, `:`, `#`)
remains; exact grammar and precedence even among structural forms need specification. Callable
objects via a typed protocol are also a candidate, not finalized.

## 11. Effects and semantic tooling

A callable descriptor should expose successful return type, typed failures, contextual requirements,
suspension, receiver, labels, selected overload, origin and docs. See `errors.md` for `throws`,
`try()`, reports and execution outcomes. Runtime effects are distinct from compile-time materialized
attribute effects.

```nieve
function load_config(_ path: Path) -> Config {
    path |> read_file() |> parse_config() |> validate_config()
}
```

Illustrative editor hints (not source):

```text
load_config(path: Path) → Config
  throws FileError | ParseError | ValidationError
  requires filesystem
    path
      |> read_file()         [suspends · FileError]
      |> parse_config()      [ParseError]
      |> validate_config()   [ValidationError]
```

Provide parameter-name and implicit-it hints, selected operation signature, extension provenance,
inferred effects and navigation to concrete implementations. Hints are semantic database
projections, not heuristics. They do not replace stable public contracts or CLI diagnostics.
Higher-order functions should ideally propagate callback effects without `map`, `try_map`,
`async_map` families. Effect variables/row polymorphism, callable subtype rules and separate
compilation require design work.

## 12. Integration and migration

Preserve `modules.md` ownership, `attributes.md` attachment modes, `code_objects.md` imports,
`comptime.md` phase restrictions, and `embedding.md` descriptor separation. No standalone import
statement is introduced. Existing examples elsewhere still use operators, explicit returns without
semicolons, lower-case variants and nullable syntax; these are historical examples until those
documents are updated. See the current companion specifications for later refinements.

## References and reading

- [Swift functions](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/functions/),
  [closures](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/closures/),
  [retroactive conformance warning SE-0364](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0364-retroactive-conformance-warning.md)
- [Rust expressions](https://doc.rust-lang.org/reference/expressions.html),
  [implementations/coherence](https://doc.rust-lang.org/reference/items/implementations.html),
  [std::ops](https://doc.rust-lang.org/std/ops/)
- [Kotlin lambdas](https://kotlinlang.org/docs/lambdas.html),
  [extensions](https://kotlinlang.org/docs/extensions.html),
  [scope functions](https://kotlinlang.org/docs/scope-functions.html)
- [Elixir guards](https://hexdocs.pm/elixir/patterns-and-guards.html)
- [Strykelang](https://github.com/MenkeTechnologies/strykelang),
  [language documentation](https://menketechnologies.github.io/strykelang/)
- [Clojure threading](https://clojure.org/guides/threading_macros),
  [protocols](https://clojure.org/reference/protocols), [OCaml manual](https://ocaml.org/manual/)
- [Lua 5.4 metamethods](https://www.lua.org/manual/5.4/manual.html#2.4),
  [Python operator](https://docs.python.org/3/library/operator.html),
  [Julia methods](https://docs.julialang.org/en/v1/manual/methods/)
- [Koka](https://koka-lang.github.io/koka/doc/index.html) for effect polymorphism.

## 13. Subsequent design decisions and companion specifications

The later discussion rejects all symbolic computational operators, including arithmetic, comparison
and concatenation. Earlier operator-light alternatives in this document are historical candidates
superseded by that decision. Use `add`, `equals`, `concat`, etc. Structural punctuation remains. See
`operations.md` for dedicated `impl operation for Type` blocks, merged visible overload clusters and
uniform contracts. Named operations are extensible by users and hosts.

The signature system now prefers `variadic T`, multiple labelled variadic groups, explicit
structural spreading, and four evaluation conventions (`T`, `deferred T`, `lazy T`,
`function() -> T`). Deferred and lazy computations are invoked explicitly inside bodies. Ordinary
lambdas remain explicit callable values. Generic invocation uses `decode<User>(source)` without a
turbofish. Multiple trailing closures and heterogeneous generic packs are candidates. See
`signatures.md` section 10 for examples and open questions.

`contracts.md` develops Kotlin-inspired return implications, calls-in-place guarantees, conditional
callback entry facts, assertion/refinement contracts and verified short-circuit behavior. Contracts
are typed semantic metadata, not arbitrary compiler promises. `bindings.md` describes const/let/var,
definite assignment, late initialization and explicit lazy/deferred callable bindings. The memory
model and precise syntax remain unresolved. These companion documents supersede earlier illustrative
syntax where inconsistent; they do not imply a finalized language implementation.

## 14. Intrinsics, contextual APIs and effect-polymorphic callables

Preferred: intrinsic callables `throw`, `try`, `try_report` and `provide` use ordinary invocation
syntax, with semantic privilege attached to a resolved core identity. They are not new control-flow
keywords. A user-defined same-spelled function does not obtain intrinsic behavior. `capture`
expression is superseded. `synchronize` is simply a function name. `defer`, `using`, `launch`,
`async`, `scoped`, `coroutine_scoped` and `supervisor_scoped` are standard-library callables,
implemented in Nieve where practical over trusted primitives. `finalize` is a core operation.
Contextual defer replaces lexical defer. `provide` accepts materialized Context; no special with
statement.

```nieve
function benchmark<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects E
requires clock, logger;
```

Effect generic binders and requirement sets are candidate compile-time semantic kinds; `when`
constrains them. Intrinsic semantic-reference positions accept named requirement identities without
turning them into arbitrary runtime keys. See effects.md, requirements.md, context.md, resources.md.
Calls to `try` and `using` implicitly wrap deferred expressions; `provide` takes an explicit
callable, including a trailing lambda. Do not infer that a deferred expression runs merely because
it is passed. Trailing lambdas must resolve against the selected callable parameter, including arity
and effects.

### Working keyword inventory (not a reserved-word grammar)

Preferred declaration/binding/signature words: function, attribute, loader, searcher, literal,
operation, requirement, impl, extension, const, let, var, pub, self, when, throws, requires,
suspend, variadic, deferred, lazy. Candidate type/declaration words: struct, enum, trait, type,
error, macro. Candidate generic/contextual words: effect, effects, requirements, optional, late, as.
Control flow examples use if, else, match, for, in, while, loop, break, continue, return; formal
grammar is pending. Named computation and intrinsic callables should not become reserved keywords
merely by virtue of their standard definitions.

## 15. Explicit literal callables and widening

`literal` is a specialized callable kind with ordinary signature features and a compile-time
interpretation contract. Both unnamed type-associated overloads and named literal families are
preferred. Invoke with `#:Type(...)` or `#:name(...)`, explicitly supplying non-defaulted generics.
Unlike ordinary calls, source-aware parameters may consume original literal syntax. See
[typed literals](typed_literals.md) and [compile-time facilities](comptime.md).

`widen<Target>(value)` is an intrinsic that preserves the concrete value while exposing a statically
compatible broader type. It does not introduce numeric conversions or expected errors. Subtyping
rules remain open; see [numeric types](numeric_types.md).
