---
id: nv::syntax::methods
aliases: [methods, impl, inherent]
title: Inherent methods
description: Declare methods and associated functions on a type in an inherent impl.
---

A struct or enum declaration holds fields, variants, and initializers. Methods live in a separate
`impl` block. The receiver is bare `self`. A function without `self` is an associated function.

## Example

```nieve
pub struct User {
    name: String,
}

impl User {
    function new(_ name: String) -> User {
        User(name: name)
    }

    function display_name(self) -> String {
        self.name
    }
}

function show(_ user: User) -> String {
    user.display_name()
}

function created() -> User {
    User::new("snow")
}
```

`user.display_name()` and `User::display_name(user)` are the same method. `User::new("snow")` is the
associated function. Effects and `throws` attach the same way they do for a free function.

A type's own package may declare any number of inherent `impl` blocks, in any module of that
package. A script or another package cannot add methods to a type it does not own.

Use [`var self`](mutation.md#writable-receivers) for a method that writes through the receiver.
Call it as `value.method()` with a writable receiver, or as `Type::method(&value)`.

## Call a method

Write `value.method(args)` for an instance method. The name after the dot is a method, not a stored
field. `value.method` without `()` is a method used as a function value when the expected type is a
`function(...)` type; otherwise it is an error.

Only the type's own methods use the dot. A free function used as `user.label("guest")` is
`nv::semantic::unknown_method`. A field used with `()` is not a method.

UFCS was considered and rejected. Free functions cannot be called with a dot. Extensions are the
future way to add more dot members; they are not part of this syntax.

## Contrast with operations

An operation `impl` names a verb and a receiver with `impl Op for Type`, the same form a trait
implementation uses. An inherent `impl` names only the type: `impl Type { ... }`. Operation calls go
through the verb or a pipeline. Inherent methods go through `.` or `Type::method(...)`.

See [operations](operations.md), [function declarations](function.md), and
[partial application and composition](composition.md) for using a method as a function value.
