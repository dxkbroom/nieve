# How much of the source can an extension see?

Exploring. Use a package-defined SQL literal with interpolation as a test. Start with
[custom text literals](../reference/syntax/string.md#custom-text-literals). A checker, formatter
and editor all need to agree which bytes belong to SQL and which belong to Nieve.

- Map a reported column through an escape, a multibyte character and a hole. If a fix crosses
  an interpolation, can the editor preserve the expression exactly? Try two adjacent holes.
- Compare a formatter over the concrete tree with one over the AST. Require a second formatting
  pass to leave the result unchanged. Preserve comments, malformed input and suppression regions.
  Who owns whitespace at the edge of an embedded fragment?
- Try a versioned schema file as an explicit input. Editing it should invalidate dependent
  queries. Opening an untrusted package must not implicitly authorize execution or network access.
  Compare a data-only schema with a compiler service that runs under a budget.
- Let a generated declaration refer back to the literal. What is its identity after an edit?
  Detect a cycle when finding the interpreter itself requires generating that declaration.

A useful first experiment is a diagnostic and a safe rename through one escaped literal. Keep the
provider API, macro expansion order and compile-time execution permissions open until that works.

Further reading —
[Where should a diagnostic point?](../inspirations/tools.md#where-should-a-diagnostic-point)
