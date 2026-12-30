# Language

## When can a call hide work?

[Swift closures](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/closures/)
inspired the spelling of a call like `try(read())`. Compare
[Scala by-name parameters](https://docs.scala-lang.org/tour/by-name-parameters.html).
Read `repeat(times: 3) { send_request() }` aloud, then replace the block with an ordinary argument.
Which spelling tells you how many requests to expect?

[Kotlin contracts](https://kotlinlang.org/api/core/kotlin-stdlib/kotlin.contracts/-contract-builder/calls-in-place.html)
give us a different question. What can a caller rely on about a callback's lifetime and
invocation count, regardless of how the caller wrote it?

## How much evidence does a branch carry?

[TypeScript narrowing](https://www.typescriptlang.org/docs/handbook/2/narrowing.html) is a
starting point for following a fact through an expression. Try moving `is<String>(x)` from an
`if` into the first argument of a call. What would justify treating `x` as a string in the second?

Anomaly's [Blood](https://github.com/anomalyco/blood) makes the distinction between sampling
and exhaustive exploration worth studying. Its
[verify library](https://github.com/anomalyco/blood/tree/dev/pkg/verify) suggests an experiment.
Model a guard with three possible actions — skip, invoke and mutate. Can we find the smallest
trace that invalidates a proposed narrowing rule? Keep the limits of the model visible when
deciding which guarantees belong in the compiler.

## What information should a call preserve?

Compare [Rust's Result](https://doc.rust-lang.org/std/result/enum.Result.html) with
[Nieve's outcome methods](../../crates/nieve_core_lib/nv/src/outcome.nv). A fallback for an absent
value needs no input. Recovery from failure may need the error itself. Would combining two
method names make that difference harder to see?

[PHP attributes](https://www.php.net/manual/en/language.attributes.php) and
[Python decorators](https://docs.python.org/3/reference/compound_stmts.html#function-definitions)
offer different mental models for a mark on a declaration. When a reader sees a Nieve attribute,
how can they tell whether it describes, validates or transforms the subject?
