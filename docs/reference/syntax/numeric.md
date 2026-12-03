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

Use `#:` to select a built-in numeric type explicitly. Integer targets accept integers and check the
target's signedness and range. Floating-point targets accept decimal integers and decimal fractions
or exponents. The checker rounds decimal input to the target precision and diagnoses overflow.

```nieve
const PORT = #:UInt16(8080);
const HIGHEST_BYTE = #:Byte(0xff);
const OPACITY = #:Float32(0.75);
```

The integer types are `Int8`, `Int16`, `Int32`, `Int64`, `Int128` and their unsigned `UInt`
counterparts. `UInt` aliases `UInt64` and `Byte` aliases `UInt8`. The floating-point types are
`Float32` and `Float64`.

An annotation checks compatibility with the literal's own type. For example,
`let port: UInt16 = 8080;` is a type error. Write `let port = #:UInt16(8080);` and let the typed
literal determine the binding type.
