---
id: nv::syntax::numeric
aliases: [numbers, numeric, integer, float]
title: Numeric literals
description: Write integers, floating-point literals, and explicitly typed numeric literals.
---

An integer literal has type `Int`, an alias of `Int64`. A decimal fraction or a decimal number with
an exponent has type `Float`, an alias of `Float64`. The same value has the same type on every host.

```nieve
const BATCH_SIZE = 1_024;
const MASK = 0xff;
const FLAGS = 0b1010;
const MODE = 0o755;
const MIN = -9_223_372_036_854_775_808;
const WEIGHT = 0.75;
const SCALE = 2e-3;
```

A minus sign belongs immediately before the digits or base prefix. Use underscores between digits.
Decimal fractions require digits on both sides of the point. Decimal exponents accept an optional
sign.

Use `#:` to select a numeric literal callable explicitly. The bundled integer callables check
their signedness and range. The bundled floating-point callables accept decimal integers and
decimal fractions or exponents, round to the target precision, and diagnose overflow.

```nieve
const PORT = #:UInt16(8080);
const HIGHEST_BYTE = #:Byte(0xff);
const OPACITY = #:Float32(0.75);
const LOW_PORT = #:nv::num::UInt16(80);
```

The integer types are `Int8`, `Int16`, `Int32`, `Int64`, `Int128` and their unsigned `UInt`
counterparts. `UInt` aliases `UInt64` and `Byte` aliases `UInt8`. The floating-point types are
`Float32` and `Float64`.

## Arithmetic overflow

Default `add`, `subtract`, and `multiply` on `Int` (and on `UInt` / `Byte`) trap on overflow: a
defect at compile time and a run failure in the interpreter. Division by zero is the same kind of
defect. Import `wrapping_add`, `wrapping_subtract`, and `wrapping_multiply` from `nv::op` when
two's-complement wrap is intended, or `checked_add` / `checked_subtract` / `checked_multiply` when
the result should be `Option` (`.None` on overflow). `Float` arithmetic follows IEEE rules and does
not trap on overflow.

FuseVM chunk lowering must emit the same trap, wrap, and checked checks; that work lands with
`vm/04-chunks` (see the ship plan's D5 range checks).

A custom literal can accept an `IntegerLiteral` for integer tokens or a `NumberLiteral` for
integer and fractional tokens. The source token is passed to that callable with its original
spelling, including radix prefixes and digit separators. For example, `integer_fits` checks a
source integer against two exact bounds.

```nieve
literal fits_mask(_ source: nv::lang::literals::IntegerLiteral) -> Bool {
    nv::lang::literals::integer_fits(source, "0", "255")
}

const VALID_MASK = #:fits_mask(0xff);
```

An annotation checks compatibility with the literal's own type. For example,
`let port: UInt16 = 8080;` is a type error. Write `let port = #:UInt16(8080);` and let the typed
literal determine the binding type.

## Numbers in text

Every bundled number type implements `Display` and `Debug`, so `"\(count)"` works for any of them.
Integers take `radix`, `prefix`, `sign`, `width`, `fill` and `align` in a hole, and floats take
`places`. A float shows the shortest text that reads back as the same value; `Display` writes `1`
for `1.0` and `Debug` keeps the `.0`. See [text types](text.md#formatting-labels).
