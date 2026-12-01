# Numeric types

Status: preferred language-level direction; exact arithmetic contracts remain open. This document deliberately does not specify VM representation, memory layout, native ABI or implementation.

## 1. Numeric vocabulary

Use spelled-out PascalCase names. Fixed-width integer types are distinct nominal numeric types; signedness and width are semantic properties, not subtype relationships.

| Width | Signed | Unsigned |
| --- | --- | --- |
| 8 | `Int8` | `UInt8` |
| 16 | `Int16` | `UInt16` |
| 32 | `Int32` | `UInt32` |
| 64 | `Int64` | `UInt64` |
| 128 | `Int128` | `UInt128` |

Binary floating-point types are `Float32` and `Float64`. Additional widths are not committed. `Byte` is an alias of `UInt8`, not a separate nominal type.

Preferred portable defaults (64-bit defaults were recommended, not explicitly finalized):

```
type Int = Int64;
type UInt = UInt64;
type Float = Float64;
type Byte = UInt8;
```

These aliases would not depend on host architecture. Aliases denote the same type, so an overload on `Int` and one on `Int64` would be duplicate signatures. Portability is a language semantic guarantee, not a statement about how values are stored. If the defaults change, the default literal policy must be reconciled accordingly.

## 2. BigInt and Decimal

Preferred recommendation: `BigInt` and `Decimal` are core library types under `nv`, not necessarily compiler primitive types. Their integration should exercise the same extensible literal and operation contracts as userland numeric types.

- `BigInt`: arbitrary-precision integers, subject to execution resource limits.
- `Decimal`: base-10 arithmetic; scale, precision, rounding, division and overflow policy remain open. Exact finite decimal input must not pass through binary floating point first.
- `Rational`, `Complex`, fixed-point numbers and other specialized types can be ecosystem types. No commitment to a built-in hierarchy of object implementations.

```
let population = #:BigInt(8000000000);
let balance = #:Decimal(149.95);
let port = #:UInt16(8080);
let opacity = #:Float32(0.75);
let byte = #:Byte(255);
```

## 3. Literal typing and explicit conversion

Ordinary integer and fractional literals have their own default types (`Int` and `Float` under the preferred defaults). An annotation does not reinterpret a literal. There are no implicit numeric conversions, including constant values that happen to fit the destination type.

```
let count = 42;                  // Int
let ratio = 0.75;                // Float
let port: UInt16 = 8080;         // Error: incompatible types
let port = #:UInt16(8080);       // UInt16
let port: UInt16 = #:UInt16(8080); // Error: annotation on a direct typed literal
```

Use `#:` for explicit compile-time literal interpretation; the selected interpreter receives the exact source representation when its signature requests a source-aware literal. Range diagnostics can be emitted during `nieve check` and in the LSP, even for numbers too large for the default integer type.

```
let limit = #:UInt8(256);        // Error: range 0 through 255
let huge = #:BigInt(999999999999999999999999999999);
let amount = #:Decimal(0.1);     // Interprets the decimal source directly
```

A quick fix may suggest an appropriate type or interpreter but must never silently change the numeric value. Ordinary integer overflow at literal construction should be diagnosed, not implicitly switch to BigInt. Base prefixes (`0xff`, `0b1010`), digit separators (`1_000_000`), exponent notation and negative literal syntax have been discussed; exact lexical grammar remains open. In particular, a signed numeric literal is distinct from a general symbolic arithmetic operator.

Runtime parsing, explicit conversion and literal interpretation remain separate. `convert<T>(value)` is a candidate API; its failure, rounding and range contracts are not finalized.

## 4. Widening is not conversion

`widen<Target>(value)` is an accepted intrinsic callable for statically guaranteed type abstraction. The value and its concrete type are preserved. Widening cannot fail due to type incompatibility at runtime; invalid subtype relationships are rejected during analysis. Exact subtyping rules remain to be designed.

```
let port = #:UInt16(8080);
var address = widen<UInt16 | String>(port);
address = "localhost";

let small = #:UInt8(42);
let invalid = widen<UInt64>(small);       // Error: no numeric subtyping implied
let union = widen<UInt8 | UInt64>(small); // Valid under proposed union rules
```

Conceptual signature (constraint spelling illustrative):

```
function widen<Target, Source>(_ value: Source) -> Target
when Source: SubtypeOf<Target>;
```

The target is explicit and source inferred. `narrow<T>`, `convert<T>` and `is<T>` serve different purposes and need separate contracts. Widening is not an assertion, unchecked cast or arithmetic promotion. This specification does not promise that widening is representation-free.

## 5. Numeric contracts and operations

Use named operations, not symbolic arithmetic or comparison operators. Numeric types can conform to extensible traits; trait refinement does not require class, prototype or multiple implementation inheritance. The illustrative hierarchy (`Number`, `Integer`, `SignedInteger`, `UnsignedInteger`, `FloatingPoint`, `DecimalNumber`) is not a settled trait inventory.

```
trait Number {
    operation nv::op::add(self, _ other: Self) -> Self;
}

trait Integer: Number {
    operation nv::op::remainder(self, _ other: Self) -> Self;
}
```

These are illustrative contracts only; error and overflow effects are deliberately omitted pending arithmetic design. Do not assume that all numbers are ordered, that all divisions return the receiver type or that every numeric type has identical operations. User-defined types should be able to participate without inheriting storage or implementation from a numeric base class.

```
let sum = add(10, 20);
let price = #:Decimal(19.99);
let tax = #:Decimal(0.15);
let total = add(price, multiply(price, tax));
```

Mixed-width, signed/unsigned and mixed numeric-category arithmetic should not silently convert operands. Explicit overloads may define meaningful mixed-type operations; their signatures and result types must state the contract rather than rely on a promotion lattice.

## 6. Open decisions

- Confirm default aliases and primitive/core-library boundary.
- Finalize numeric lexical grammar, sign syntax, rounding of literal input, float exceptional values and diagnostics.
- Design arithmetic result types, division, remainder, overflow, checked/wrapping/saturating behavior and effects.
- Specify explicit conversion, comparison, equality, numeric contracts and generic literal construction.
- Defer memory representation, performance, ABI, serialization encoding and VM implementation until language semantics are established.

See [typed literals](typed_literals.md), [operations](operations.md), [callable signatures](signatures.md) and [compile-time facilities](comptime.md).
