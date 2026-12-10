# Operations and protocol-directed computation

Companion to `callables.md`, `signatures.md`, `errors.md`, `attributes.md`, `code_objects.md` and
`embedding.md`. This document records the latest explicit design preferences and distinguishes
proposed semantics from unresolved implementation details.

**Mission.** Give common actions a shared name across types and libraries. Let each domain define
the arguments, results, and guarantees that fit its work.

**Vision.** Learn a verb once, then discover what it can do with the value in front of you. Pick a
provider with a short qualifier when the choice matters.

**Why.** A shared vocabulary makes unfamiliar APIs easier to explore and compose. Independent
libraries can extend that vocabulary while keeping callers in control.

The implemented lookup model and full workspace example are in the
[operations reference](reference/syntax/operations.md).

## 1. Design decisions

Nieve is callable-first. Computational operations use names, not symbolic operators. This includes
ordinary arithmetic, comparison, concatenation and compound assignment. No user-defined symbolic
operators, precedence groups or mathematical precedence table. Nested calls and the single pipeline
`|>` express composition. See [value flow](value_flow.md). Structural punctuation (assignment,
qualification, member access, unions, declaration arrows, etc.) is not eliminated. The exact minimal
grammar remains open.

```nieve
#![scope::import(nv::op)]
let amount = price |> multiply(quantity) |> add(tax);
let other = add(multiply(price, quantity), tax);
let label = concat(prefix, suffix);
count = add(count, 1);
```

`add` means addition rather than also meaning string concatenation. `concat` is a separate semantic
verb. Explicit mutating operations such as `add_assign` may exist, but passing mutable locations
depends on the memory model. Eager calls cannot implement short-circuit evaluation unless they
accept deferred bodies; retain explicit control-flow constructs or closure-taking operations.
Parentheses are preferred for callable syntax rather than grouping; the exact tuple/type syntax
remains open.

## 2. Stable semantic identities, flexible signatures

An operation is an open family of callables sharing a semantic identity and documented meaning. It
is not necessarily a fixed-signature trait or a conventional closed function family. Users and hosts
may define operations. The standard namespace `nv::op` supplies common verbs; other packages define
their own. Identity is a resolved declaration ID, not a string or unqualified name.

```nieve
#[meta::doc(#:md("Retrieves a value from a container or structured object."))]
pub operation get;
```

Use an operation declaration and one or more receiver-specific implementation blocks. A block can
provide several call shapes:

```nieve
impl<T> nv::op::get for List<T> {
    function get(self, at index: Int) -> Option<T> { /* ... */ }
    function get(self, from start: Int, to end: Int) -> List<T> { /* ... */ }
}
impl nv::op::get for Image {
    function get(self, x: Int, y: Int) -> Pixel { /* ... */ }
}
```

Use `impl<T> nv::op::get for List<T>` to bind a generic receiver parameter. Operation and trait
implementations share one `impl Subject for Type { ... }` form. Name resolution decides what the
subject is: a path that names a trait implements that trait, a path that names an operation
contributes overloads to it, and anything else is `nv::semantic::impl_subject`. The spelling of the
subject never selects the kind. Every function in an operation block takes `self` first. An
operation implementation is not automatically an inherent member. `image.get(...)` requires an
official member or an explicitly established member mapping; `get(image, x: 1, y: 2)` uses operation
resolution. Preserve the distinction between `.` and qualified extension calls.

Each implementation owns its argument labels, arity, types, output, defaults, effects and
documentation. The operation owns the semantic meaning and dispatch convention. Implementations may
overload within the block. The first operand determines candidate discovery; ordinary static
overload selection chooses among candidates. No unrestricted symmetric multiple dispatch initially.

## 3. Merging implementation clusters

The preferred direction is to merge visible implementations of the same operation and dispatch type
into one overload cluster, including independently owned contributions. Do not require a unique
provider for the entire operation/type pair as ordinary trait coherence might.

```nieve
// package A
impl imaging::resize for Image {
    function resize(self, width: Int, height: Int) -> Image { /* ... */ }
}
// package B
impl imaging::resize for Image {
    function resize(self, scale: Float) -> Image { /* ... */ }
}
```

Both can coexist. Exact duplicate signatures within one provider are rejected. Distinct providers
may publish the same signature, and the call diagnoses a tie when both are visible. Internal
parameter names and default expressions do not distinguish overloads. Different signatures may also
overlap:

```nieve
function resize(self, width: Int, height: Int = 600) -> Image;
function resize(self, width: Int, dpi: Int = 300) -> Image;
```

A more specific match takes priority. Among equally specific candidates, prefer fewer defaults. A
tie reports the candidate signatures and providers. A package update may still introduce a more
specific match.

The receiver type's package provides its public overloads automatically. Independent providers enter
shared lookup through `#![scope::operations(Press, members: [resize])]`. This activation contributes
candidates to an operation identity and leaves name binding to `scope::import`. `Press::resize`
selects the module's own contributions and works without activation. It resolves overloads within
that provider as usual. Within one provider, a distinguishing label may be enough to resolve a tie.
For example, `resize(image, width: 800, dpi: default)` selects the overload with a default for `dpi`
without copying that default.

Julia inspiration: open generic methods and the risks of type piracy. Nieve takes distributed
families, not arbitrary runtime method injection or unrestricted multiple dispatch.

```julia
function resize_image end
resize_image(x::Raster, w::Int, h::Int) = resample(x, w, h)
resize_image(x::Raster, scale::Float64) = rescale(x, scale)
```

Clojure inspiration: protocols dispatch on the first argument, but protocol methods have fixed
declared arities rather than independently chosen per-type signatures.

```clojure
(defprotocol Reversible (reverse-value [x]))
(extend-type String Reversible
  (reverse-value [x] (apply str (reverse x))))
```

## 4. Blanket implementations

A generic implementation applying to every type satisfying a constraint resembles Rust blanket
implementations.

```rust
trait Describe { fn describe(&self) -> String; }
impl<T: std::fmt::Display> Describe for T {
    fn describe(&self) -> String { self.to_string() }
}
```

```nieve
impl nv::op::describe for T
when T: Display {
    function describe(self) -> String { display(self) }
}
```

A blanket implementation is not automatically a fallback. It adds a generic candidate; a fallback
policy specifies what happens when a more specific candidate overlaps. Rust generally rejects
overlapping trait implementations. Nieve could initially reject equivalent/ambiguous overlap and
permit clearly more specific operation overloads under its normal ranking rules. Unrestricted
specialization and negative constraints remain open.

## 5. Traits referencing operations

A flexible operation does not guarantee a particular usable signature. Traits can require a
projection of an operation family:

```nieve
trait Reversible {
    operation nv::op::reverse(self) -> Self;
}
function reversed<T>(_ value: T) -> T
when T: Reversible {
    reverse(value)
}
```

The trait requirement is evidence for a particular callable shape and effect contract. Additional
overloads do not invalidate it. The witness must identify the selected implementation, and the
generic body uses that witness rather than re-resolving against ambient extensions at runtime.
Whether satisfaction is explicit, inferred, or mixed is open. A trait can require associated types
and relationships between multiple operations. This differs from ordinary traits that merely declare
a same-named method without linking a specific operation identity.

## 6. Traits and syntax-backed contracts

`for` uses the bundled traits in `nv::iter`. `Iterable<T>.iterator()` obtains a fresh
iterator through its associated type `Iter: Iterator<T>`. The loop advances the iterator
by calling `Iterator<T>.next(var self)`, which returns `Option<T>` and carries the
iterator's associated `Next` effect. A value that already implements `Iterator<T>` can be
used directly. See [loops](reference/syntax/loops.md#iterate-with-for) and
[traits and effects](reference/syntax/traits.md).

Operations select overloads by verb and provider. Traits supply named signatures and
associated items. The bundled `equals` operation links to `Equatable` through
`#[op::provided_by(Equatable)]`. Calls can use the equality method of a concrete receiver
or the method guaranteed by a type parameter’s `Equatable` bound. Hash-based storage
declares a `Hashable` bound and tree storage declares an `Ordered` bound.
See [operation calls](reference/syntax/operations.md) and
[collection initializers](reference/syntax/collection.md).

The compiler resolves loop lowering through the identities of the two bundled traits. A
same-named user declaration or a user operation named `iterate` has ordinary lookup rules.

## 7. Callable objects

A validator can be a stateful value storing a schema and exposing invocation. This is distinct from
calling an operation named validate.

```nieve
struct Validator {
    schema: Schema,
}
impl nv::op::call for Validator {
    function call(self, _ document: Document, strict: Bool = true)
        -> ValidatedDocument throws ValidationError { /* ... */ }
}
let validator = Validator(schema: schema);
let checked = validator(document, strict: true);
```

The compiler treats invocation of a non-function value as a call through its authorized `call`
implementation, preserving normal label/overload/effect rules. Construction syntax is schematic. A
callable object is not required to be a function closure; it can store state, expose multiple call
shapes and have ordinary members. A strict callable type contract can select one shape for
higher-order use. This resembles Swift `callAsFunction`, Python `__call__` and Lua `__call`:

```swift
struct Validator {
    let minimum: Int
    func callAsFunction(_ value: Int, strict: Bool = true) -> Bool {
        strict ? value > minimum : value >= minimum
    }
}
let check = Validator(minimum: 3)
let ok = check(5, strict: true)
```

```python
class Validator:
    def __init__(self, minimum): self.minimum = minimum
    def __call__(self, value, *, strict=True):
        return value > self.minimum if strict else value >= self.minimum
```

```lua
local v = setmetatable({min = 3}, {
  __call = function(self, n) return n > self.min end
})
print(v(5))
```

Take callable values and explicit protocol association; avoid magic names and untyped runtime
fallback. Rich callable types are specified separately in `signatures.md`.

## 8. Host and semantic infrastructure

The host may declare operation identities and contribute implementations, including for native
types. Conceptual Rust API (not a FuseVM API claim):

```rust
let draw = module.declare_operation("draw", DispatchPolicy::FirstArgument);
module.implement_operation(draw, sprite_type, sprite_draw_descriptor)?;
module.implement_operation(draw, mesh_type, mesh_draw_descriptor)?;
```

An OperationDescriptor records stable ID, module owner, semantic docs, dispatch policy, visibility
and optional contracts. A contribution links an operation ID, dispatch type pattern, callable ID and
origin. The callable descriptor owns the actual signature/effects/docs. CodeObjects expose these
declarations and materialized scope effects select visibility. Host registration follows the same
conflict and capability rules as guest source. Operation associations never grant authority. Static
resolution may lower directly to the selected callable; dynamic witnesses only where needed. Inlay
hints should show type, selected implementation, origin, error and capability effects.

## 9. Why named operations instead of operators

Python exposes an operator vocabulary as functions, but still retains symbolic expressions and
permits `+` to mean different things:

```python
from operator import add, concat
add(1, 2)
concat("a", "b")
```

Rust's Add and AddAssign distinguish value production and mutation, but each trait has a constrained
signature and symbolic syntax remains:

```rust
use std::ops::Add;
fn sum<T: Add<Output = T>>(a: T, b: T) -> T { a + b }
```

Swift allows user-defined operators and precedence groups:

```swift
precedencegroup CompositionPrecedence {
    associativity: left
    higherThan: AdditionPrecedence
}
infix operator >>>: CompositionPrecedence
```

Nieve deliberately rejects that grammar extensibility. Operations are discoverable, label-aware,
importable, reflectable and analyzable. Nested calls or pipelines express grouping explicitly. The
cost is more verbose mathematical notation, which is accepted as a design tradeoff. Strykelang
pipe-forward and OCaml function application inspire composition, but Nieve uses its own placeholder
and overload rules rather than adopting currying or special math syntax.

## 10. Open decisions

Declaration grammar for constrained operations and associated types; blanket fallback policy;
structural versus explicit trait satisfaction; dynamic operation references; callable objects and
constructor resolution; iterator representation and async iteration; mutation and lifetime rules;
syntax-backed operation contracts; standard vocabulary and semantic laws. No grammar privileges for
arbitrary user operations.

## References

- [Julia methods](https://docs.julialang.org/en/v1/manual/methods/)
- [Julia style guide: type piracy](https://docs.julialang.org/en/v1/manual/style-guide/)
- [Rust trait coherence](https://doc.rust-lang.org/reference/items/implementations.html)
- [Rust blanket implementations](https://doc.rust-lang.org/book/ch10-02-traits.html)
- [Clojure protocols](https://clojure.org/reference/protocols)
- [Swift declarations and call-as-function](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/declarations/)
- [Swift advanced operators](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/advancedoperators/)
- [Python operator module](https://docs.python.org/3/library/operator.html)
- [Lua metamethods](https://www.lua.org/manual/5.4/manual.html#2.4)
- [Strykelang reference](https://menketechnologies.github.io/strykelang/)

## 11. Logical operations and evaluation contracts

The decision to reject symbolic computational operators includes `&&`, `||`, `!`, arithmetic and
comparisons. Do not introduce infix keyword equivalents or precedence groups. Use named calls and
pipelines. `and`, `or`, `not` are Boolean logic, not truthiness, bitwise or set operations. Use
`bit_and`, `intersection`, etc. for separate meanings.

```nieve
function and(_ conditions: variadic lazy Bool) -> Bool {
    for condition in conditions {
        if not(condition()) { return false; }
    }
    true
}
function or(_ conditions: variadic lazy Bool) -> Bool {
    for condition in conditions {
        if condition() { return true; }
    }
    false
}
```

`and` and `or` evaluate left to right, stop at the first decisive result, and have empty identities
true and false respectively. `not` is eager; binary `xor` is a candidate. Collection `all`, `any`,
`none` are distinct predicate operations. These can be ordinary functions or constrained operation
implementations; exact dispatch of a zero-argument variadic operation is unresolved (a
first-argument dispatch policy cannot select a type for an empty call). Prefer ordinary Boolean
functions initially rather than inventing a special dispatch exception.

```nieve
if and(is<User>(value), value.active, has_permission(value.id)) {
    grant_access();
}
```

Lazy parameters provide evaluation behavior; verified short-circuit contracts provide flow facts for
each successive expression. Possible errors, suspension and requirements remain tracked even when
execution skips an expression. A pipeline evaluates its left operand once before passing it to a
stage; laziness of a later parameter does not retroactively defer that operand. See `contracts.md`
and `signatures.md`.

Scala by-name parameters and Swift autoclosures motivate this general facility; Lua's
operand-returning truthiness and Kotlin's distinction between eager named `and` and short-circuit
`&&` are not adopted. Named operations need stable semantic meanings; a Boolean `and` should not
double as bitwise logic. Host-provided lazy callables need a thunk-aware ABI with effect and
authority checks; they must not force arbitrary guest expressions outside their permitted execution
scope.

## 12. Effect-polymorphic operations and finalization

An operation's implementation can be generic over callback effects, preserving the existing
first-argument dispatch and ordinary overload selection. Example (generic impl grammar
illustrative):

```text
impl nv::op::map for List<T> {
    function map<U, effect E>(
        self,
        _ transform: function(_ value: T) -> U effects E,
    ) -> List<U>
    effects E {
        let output = List<U>();
        for value in self {
            output.append(transform(value));
        }
        output
    }
}
```

This assumes append is permitted by the future mutation model and infallible. Option<T> can
contribute a separate implementation returning Option<U>; no automatic unwrapping.
`try(map(ids, load_user))` captures traversal failure; `map(ids) { try(load_user(it)) }` returns
per-element results. Requirements and suspension remain in both cases.

```text
pub operation finalize;

trait Finalizable {
    operation nv::op::finalize(self, _ exit: ScopeExit) -> Unit;
}
```

Finalizable is a candidate shape: the contract must preserve effects of each implementation.
`using(resource)` invokes the selected recognized finalization contract on scope close, not on every
lexical exit. An operation with the same spelling in another package has no privilege. See
resources.md.

`optional(value)` and `optional<T>()` are candidate Some/None constructors.
`optional(requirement_identity)` is a different semantic-reference access contract. Prefer a closed
overloaded callable or a Context lookup API over forcing all three into first-argument dispatch or
introducing a runtime RequirementRef merely to unify names. Zero-argument operation dispatch and
macro syntax remain open. No commitment to optional as an operation yet.

## Numeric contracts and literal interpretation

Fixed-width types, Byte alias, recommended default aliases and extensible numeric contracts are
described in [numeric types](numeric_types.md). Numeric operations do not imply implicit operand
promotion. Literal dispatch is distinct from first-argument operation dispatch: `#:` explicitly
selects a named or type-associated literal family. Its source-aware signature controls
interpretation. `widen<T>` is a core intrinsic for type abstraction, not a numeric operation. See
[typed literals](typed_literals.md).
