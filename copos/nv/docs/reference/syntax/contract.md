---
id: nv::syntax::contract
aliases: [contract, contracts, contract::calls_in_place, contract::implies]
title: Function contracts
description: Check how often callbacks run and which type facts a caller can rely on.
---

## Calls in place

A calls-in-place contract identifies a callback parameter by its binding name and promises
that the callable invokes it synchronously without letting it escape. Use `.ExactlyOnce`,
`.AtMostOnce`, `.AtLeastOnce`, or `.Unknown` to state the count on normal completion.

```nieve
#[contract::calls_in_place(action, count: .AtMostOnce)]
fn when_ready(_ ready: Bool, _ action: fn() -> Unit) -> Unit {
    if ready { action(); };
}
```

The checker reports `nv::contract::invocation_count` when a normal path violates the count
and `nv::contract::escaping_callback` when the callback can escape. The same attribute can
appear before a function type. A value used for that type must provide the promised guarantee,
so an exactly-once callable can satisfy a type that requires at most one invocation.

## Implications

An implication describes a type guarantee on a normal return or on a particular boolean result.
Write `when: .ReturnedNormally`, `when: .Returned(true)`, or `when: .Returned(false)`.
The condition names a parameter in the form `condition: is<T>(parameter)`. The checker reports
`nv::contract::unverified` when it cannot prove the declared guarantee.

```nieve
#[contract::implies(when: .Returned(true), condition: is<String>(value))]
fn is_text(_ value: Any) -> Bool {
    is<String>(value)
}
```

When this function returns true the caller can treat a stable argument as a string. The
declaration makes no promise about false. A later write can invalidate the earlier fact.
See [lambda exits](lambda.md#exiting-a-lambda) for jumps across in-place callbacks.
