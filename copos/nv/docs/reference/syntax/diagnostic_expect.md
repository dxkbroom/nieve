---
id: nv::syntax::diagnostic_expect
aliases: [diagnostic::expect, DiagnosticRef]
title: Expect a diagnostic
description: Check that a negative example still produces a specific diagnostic.
---

Use `#[diagnostic::expect(...)]` before a statement or declaration that should fail a check.
Pass the full built-in code as a `DiagnosticRef`, without quotes.

## Example

```nieve
fn example() -> Unit {
    #[diagnostic::expect(nv::semantic::unknown_function)]
    missing();
}
```

`nieve check` succeeds while the call produces the expected error. Define `missing` and the
checker reports `nv::annotation::unmet_expectation` at the attribute. A different diagnostic,
another occurrence of the same code, or an error in the next statement still appears.

A declaration can cover its whole body. The narrowest expectation gets the first match.
The checker matches diagnostics after applying lint levels. Rules run separately by
`nieve lint` are outside this check.

Expected errors still prevent execution. Use the attribute for examples and checker tests.
