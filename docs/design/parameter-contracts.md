# Which guarantees belong on a parameter?

Exploring. Today the [contract declarations](../../crates/nieve_core_lib/nv/src/lang/contract.nv)
attach a call count to a function, method or function type by naming a slot. The
[attribute system](../reference/syntax/attribute.md) already supports `.Parameter` targets.

```text
Today
#[contract::calls_in_place(action, count: .ExactlyOnce)]
fn run(_ action: fn() -> Unit) -> Unit { action() }

Candidate
fn run(#[contract::calls_in_place(.ExactlyOnce)] _ action: fn() -> Unit) -> Unit { action() }
```

The nearby annotation survives a parameter rename and drops a redundant label. Compare a function
type with three decorated callbacks before committing to the extra noise. A relationship between
two parameters still needs a home on the callable.

## Can one attribute imply another?

Try expanding `#[autoclosure]` into an in-place guarantee with a default bound. Separate the
calling convention from what the implementation must prove.

| Annotation on a zero-argument callback | Obligation |
| --- | --- |
| Autoclosure alone | Non-escaping, zero or one call |
| Plus ExactlyOnce | Prove exactly one call on every normal path |
| Plus AtMostOnce | Same guarantee as the default |
| Plus Unknown or AtLeastOnce | Reject the weaker upper bound |
| Explicit callback without autoclosure | Allow repetition according to its own contract |

An implementation that stores the callback or calls it twice must fail at the declaration.
An implication cannot turn an unverified claim into evidence. Check target compatibility and
cycles, report conflicts at the written attributes, and show the effective promise in hover.
Would a general implication mechanism justify its complexity if only autoclosure needs it?

## Stress the boundary

- Pass a function through a generic wrapper. Can it preserve the count while discarding implicit
  wrapping? Calling convention and subtyping may need different rules.
- Put a `return` inside two nested callbacks. Today every crossed boundary must permit the jump.
  Compare an explicit block, an inserted thunk and a stored callback. Keep `give` local to its
  lambda. Does an invisible lambda accidentally change the target?
- Give a package-defined attribute access to its subject. What can it validate without compiler
  privileges? Start with reading a parameter's type and reporting an error at its declaration.
  Test an imported alias, an overloaded function and a cyclic implication.
