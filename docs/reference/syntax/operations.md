---
id: nv::syntax::operations
aliases: [operations, operation]
title: Operations
description: Declare shared verbs and add overloads for a receiver type.
---

An operation gives a verb a declaration that several modules can contribute to. Each overload
defines its own arguments, defaults, result type, and effects. This is not an inherent `impl`:
write `impl Op for Type` for an operation, and `impl Type { ... }` for that type's own methods.
Operations and traits share the `impl ... for` form. See [inherent methods](methods.md).

## Example

The bundled `nv::op` module provides the core operations. Import a verb and call it like a function.
A pipeline supplies its left-hand value as the first unlabeled argument. See
[pipelines](pipeline.md).

```nieve
#![scope::import(nv::op, members: [concat, get])]

function join(_ left: String, _ right: String) -> String {
    left |> concat(right)
}

function first(_ values: List<Int>) -> Option<Int> {
    values |> get(at: 0)
}
```

## Declare an operation

Use `pub operation resize;` in `imaging/src/ops.nv` to make the verb public across modules. A
declaration may have documentation. It needs no parameters or return type.

```nieve
#[meta::doc(#:md("Changes an image's dimensions."))]
pub operation resize;
```

Add one or more overloads in `imaging/src/pixels.nv`. The first parameter is `self`, whose type
comes from the `impl` header. Publish the block with `pub` to make its overloads available outside
the file.

```nieve
pub struct Image {
    width: Int,
    height: Int,
    dpi: Int
}

pub impl imaging::ops::resize for Image {
    function resize(self, width: Int, height: Int = 600) -> Image {
        Image(width: width, height: height, dpi: self.dpi)
    }

    function resize(self, square size: Int) -> Image {
        Image(width: size, height: size, dpi: self.dpi)
    }
}

pub function with_print_density(_ image: Image, dpi: Int) -> Image {
    Image(width: image.width, height: image.height, dpi: dpi)
}
```

## One form for operations and traits

`impl Subject for Type { ... }` is the same syntax for an operation and for a
[trait](traits.md). The checker resolves the subject: a trait gets a trait implementation, and an
operation gets overloads. The subject's spelling does not matter, so `impl nv::op::add for Money`
and `impl Equatable for Point` differ only in what their paths name.

```nieve
struct Money {
    cents: Int,
}

impl nv::op::add for Money {
    function add(self, _ rhs: Money) -> Money {
        Money(cents: add(self.cents, rhs.cents))
    }
}
```

A subject that is neither a trait nor an operation, such as a function or a struct, reports
`nv::semantic::impl_subject`. Each function in an operation block is named after the verb and takes
`self` first; otherwise the checker reports `nv::semantic::operation_name` or
`nv::semantic::operation_receiver`.

## Select another provider

The receiver type's package supplies its public overloads automatically. Another package can
contribute via the same `impl` syntax. Here is `printing/src/press.nv`.

```nieve
#![scope::import(imaging::pixels, as: Pixels)]

pub impl imaging::ops::resize for Pixels::Image {
    function resize(self, width: Int, dpi: Int = 300) -> Pixels::Image {
        self
            |> Pixels::resize(width: width)
            |> Pixels::with_print_density(dpi: dpi)
    }
}
```

In `app/src/main.nv`, import the operation and give each provider a short module alias. Use
`scope::operations` to add a provider to lookup for the imported verb in this file. You can also
select a provider for a single call with `Provider::verb(...)` without activating it.

```nieve
#![scope::import(imaging::ops, members: [resize])]
#![scope::import(imaging::pixels, as: Pixels)]
#![scope::import(printing::press, as: Press)]
#![scope::operations(Press, members: [resize])]

function for_screen(_ image: Pixels::Image) -> Pixels::Image {
    image |> Pixels::resize(width: 800)
}

function for_print(_ image: Pixels::Image) -> Pixels::Image {
    image |> Press::resize(width: 800)
}

function by_label(_ image: Pixels::Image) -> Pixels::Image {
    image |> resize(width: 800, dpi: default)
}

function thumbnail(_ image: Pixels::Image) -> Pixels::Image {
    image |> resize(square: 512)
}
```

Run `nieve check examples/workspaces/resize/packages/app` from the repository to check this
workspace example.

## Resolve an ambiguous call

With both providers available, `resize(image, width: 800)` can use a default height or a default
DPI. Use a provider qualifier to restrict lookup, or add a distinguishing argument. `dpi: default`
selects the overload that accepts that label while keeping its declared default. Within one
provider, duplicate signatures are an error. Distinct overloads inside a provider can still tie on a
call that omits a distinguishing label.

A more specific matching parameter type wins. When the matches have equivalent specificity, the
checker prefers the overload that needs fewer defaults. A tie reports the candidates and their
providers. [Function calls](call.md) explains explicit defaults.

## Who may add an overload

A package may add an overload to an operation when it owns the operation, or when it owns the type
of a non-generic parameter of the overload. A package that declares `Money` can add
`interpolate(var self: StringBuilder, _ value: Money, ...)` even though it owns neither
`interpolate` nor `StringBuilder`.

## Bundled operations

- The prelude includes `add`, `subtract`, `divide`, and `less_than` for `Int64`, also known as
  `Int`. The same verbs also cover `Float` (`Float64`), `UInt` (`UInt64`), and `Byte` (`UInt8`).
- Import `multiply` and `equals` for those widths, plus `Bool` and `String`, from `nv::op`. The
  numeric providers live in `nv::num`, the `Bool` provider in `nv::core`, and the `String`
  providers in `nv::text`.
- Integer overflow traps by default. Import `wrapping_add` / `wrapping_subtract` /
  `wrapping_multiply` for wraparound, or `checked_add` / `checked_subtract` /
  `checked_multiply` for `Option` results. See [numeric literals](numeric.md#arithmetic-overflow).
- Compound updates are inherent methods (`add_assign`, `Bool.toggle`), not symbolic `+=`.
  See [mutation](mutation.md#compound-updates).
- `concat` joins two strings or two lists of the same element type. Three or more `concat`
  calls on strings report `nv::semantic::concat_chain`; write one interpolated literal instead.
- `interpolate` is the operation behind `\(value)` in a string. Its receiver is the literal's
  builder, such as `nv::text::StringBuilder`. The bundled overloads cover every `Display` type and
  add formatting labels for numbers and text; see [text types](text.md#formatting-labels).
- `get(list, at: index)` returns `Option<T>` for a `List<T>` or its storage types. List indices
  start at zero. Negative and out-of-range indices produce an empty option.

The frontend checks these signatures. See [numeric literals](numeric.md) for the built-in numeric
types and aliases.

The bundled `equals(left, right)` operation uses the receiver’s `nv::op::Equatable`
conformance via `#[op::provided_by(Equatable)]`. `less_than` links to `Ordered` the same way.
A `Hashable` value writes the parts its equality compares into a hasher with
`value.hash(into: &hasher)`, and `nv::op::hash_of(value)` returns a hash that agrees with its
equality. Hash-based [collections](collection.md) declare a `Hashable` bound on keys or
elements.

## Bounds

A type-parameter constraint can name either a trait or an operation:

- `when T: nv::op::Ordered` (or `Equatable`) makes that trait’s methods available on `T`, and
  operations linked with `#[op::provided_by(...)]` resolve for `T` as well (`less_than`,
  `equals`).
- `when T: add` names the operation itself. Free `add(a, b)` and the method spelling `a.add(b)`
  both type-check for `T`; a concrete call such as `add(1, 2)` still uses the `Int` overload.

```nieve
function max_of<T>(_ a: T, _ b: T) -> T when T: nv::op::Ordered {
    if less_than(a, b) { b } else { a }
}

function sum_of<T>(_ a: T, _ b: T) -> T when T: add {
    a.add(b)
}
```
