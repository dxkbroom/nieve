---
id: nv::host::operations
aliases: [host::op, host operation, required_ops]
title: Host operations
description: Declare stable host-package operations and fail missing implementations at start.
---

A **host operation** is a bodyless function in a host package. Its signature is the contract the
analyzer checks; the host implements the body. Pin a stable wire name with `host::op` so renames
do not break long-lived protocols:

```nieve
#[host::op(name: "io.println", since: 1)]
pub function println<T>(_ value: T) -> Unit;
```

`name` is the identity a host lists as implemented. `since` is a protocol version (default `1`).
When the attribute is omitted, the default name is `<module>.<function>` with the package prefix
stripped (`sys::io` / `println` → `io.println`).

## Preflight

Before the CLI starts a FuseVM entry, it computes the operations that entry can reach
(`required_ops`, from the same reachability as `host_calls`) and compares them to the host's
implemented list. Any missing name fails the start with exit status **69**
(`EX_UNAVAILABLE`), listing the names. Grants and prompts are a later slice; this check is only
"does this host implement the operation at all".

`host::resource` marks an opaque host-owned struct type for later resource handles.

## `nieve run` sys packages

The CLI host implements call-kind operations in `sys::io`, `sys::env`, `sys::fs`,
`sys::process`, `sys::time`, `sys::random`, `sys::term` and `sys::permissions`. Environment
mutations stay in an execution overlay. `process.run` reports child exit codes in
`RunResult.status` rather than throwing. `sys::fs` answers whole-value path ops;
resource/stream forms (`open`, `reader`, `writer`) wait for later slices. `sys::term` covers
TTY probes and whole-value stdin/stdout/stderr. `permissions.query` always returns `.Granted`
until host/07. `sys::signal` is declared so an unimplemented host fails preflight (exit 69).
