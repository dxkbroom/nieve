# Can a literal select an overload without guessing?

Exploring. Start from [numeric types](../reference/syntax/numeric.md) and
[operations](../reference/syntax/operations.md). Give a call two viable integer overloads,
then replace its literal argument with a binding or a partially applied argument.

- Should a literal that fits both widths choose the default width, prefer a narrower match,
  or require a type? Compare the same call after a new overload is imported.
- Can a user-defined literal interpreter participate in ranking without executing arbitrary
  code for every candidate? Separate checking the spelling from computing its value.
- Should an operation constrained by a trait outrank a blanket implementation? Test two
  incomparable constraints and show both candidates in the diagnostic.
- Compare constant evaluation with runtime execution at overflow, underflow and conversion
  boundaries. Which cases warrant an explicit checked, wrapping or saturating operation?

Try an integer just outside the smaller type's range and a generic function forwarding that
integer. A ranking rule that depends on a hidden conversion needs an explanation in hover.
