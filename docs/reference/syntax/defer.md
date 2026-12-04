---
id: nv::syntax::defer
aliases: [defer, cleanup]
title: Deferred cleanup
description: Register cleanup that runs when a block exits.
---

A `defer` statement registers a cleanup block when execution reaches it. Cleanup runs when
the enclosing block exits. Defers in one block run in reverse registration order. When an
exit leaves several blocks, inner cleanups run first. A loop-body defer can run on each
iteration. A defer statement ends at `}` and takes no semicolon.

```nieve
function cleanup(_ close: function() -> Unit) -> Unit {
    defer { close(); }
}
```

Use `defer { exit -> ... }` to inspect the exit. The binding has type `Result<Unit, E>`,
where `E` is the union of errors that can escape the block after that registration. Errors
handled by `try` in the block do not reach the cleanup. If none can escape, `E` is `Never`.

```nieve
function cleanup(_ close: function() -> Unit) -> Unit {
    defer { exit ->
        match exit {
            .Ok(()) -> close(),
        };
    }
}
```

A block that finishes normally or leaves by `return`, `break`, `continue`, or `give` supplies
`.Ok(())` to its cleanup. An escaping typed error supplies `.Err(error)`. The original exit
continues after cleanup.

A jump that leaves the cleanup block produces `nv::semantic::jump_out_of_defer`. An error
that escapes cleanup produces `nv::semantic::throw_out_of_defer`. Handle cleanup errors
inside the block, for example with `try`.
