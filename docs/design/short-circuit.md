# What does the next argument know?

Exploring. A call count alone says nothing about **which** path reaches the callback.

```text
and(is<String>(x), accepts_string(x))
or(not(is<String>(x)), accepts_string(x))
```

Both right sides should see a string if the left test refers to the same stable value. Today
[function contracts](../reference/syntax/contract.md) can describe a returned outcome.
Here we need evidence **before** the enclosing call returns.

## Two approaches to try

A dedicated short-circuit contract could specify Boolean operands, left-to-right order and the
stopping value. Easy to read, but would it also explain a user-defined guard?

A more general proof vocabulary could describe edges between evaluations. Start with these
obligations in plain language. Leave the syntax and whether attributes can express it open.

| Call | On entry to right | On return |
| --- | --- | --- |
| and | left was true | true implies both were true |
| or | left was false | false implies both were false |
| not | no right side | reverse the known outcomes |

For binary `and`, compare with `if left { right() } else { false }`. The false result might come
from either branch. Keep only facts common to both. To extend to a variadic call, prove each
operand runs at most once, in order, and only after every earlier operand permits it. The
[autoclosure](autoclosures.md) on its own proves none of that ordering.

## Try to break it

- A predicate promises only that success means string. Failure could still mean an empty string.
  Negating the predicate cannot manufacture a non-string proof.
- Insert a write through an alias between the test and use. Forget the old fact. Repeat across
  suspension and an unknown callback that might mutate captured state.
- Implement a dishonest guard that always calls the right side. It satisfies an at-most-once
  count. Reject its entry guarantee before a caller can rely on it.
- Make the skipped branch throw. Distinguish the effect of executing a branch from whether the
  expression must type-check. A proof must never silently discard an executable error path.

First compare the accepted programs and diagnostics for a built-in rule and a verified library
declaration. If both handle these cases, try a non-Boolean guard before designing a proof language.

Further reading —
[How much evidence does a branch carry?](../inspirations/language.md#how-much-evidence-does-a-branch-carry)
