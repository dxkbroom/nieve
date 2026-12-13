---
id: nv::syntax::test
aliases: [test, fixture, each, nv::test, nieve test, assert, assert_eq, assert_ne, check, check_eq, check_ne, fail, expect_throws]
title: Tests
description: Declare tests with attributes, assert with nv::test, and run them with nieve test.
---

A test is an ordinary function marked with `#[test]` from `nv::test`. Import the attributes and
assertions, then attach `#[test]` to functions. Discovery finds every `#[test]` in the loaded
files; file names such as `*_test.nv` only matter because those files hold tests.

```nieve
#![scope::import(nv::test, members: [test, assert_eq, expect_throws])]
#![scope::import(nv::test, types: [Duration])]
#![scope::import(nv::op, members: [equals])]

pub struct ParseError {
    offset: Int,
}

function parse_port(text: String) -> Int throws ParseError {
    if equals(text, "8080") {
        8080
    } else {
        throw(ParseError(offset: 0))
    }
}

#[test]
function parses_a_port() -> Unit {
    assert_eq(parse_port("8080"), 8080)
}

#[test(name: "rejects garbage", timeout: Duration(millis: 500))]
function rejects_garbage() -> Unit {
    let err = expect_throws { parse_port("x") };
    assert_eq(err.offset, 0)
}

#[test(skip: "needs a tty")]
function interactive() -> Unit {
    ()
}
```

## Options

`#[test]` takes labeled options:

- `name:` display name for reporters
- `group:` a path such as `"strings > escapes"` shown as a nested suite; the id uses `::`
  between segments
- `skip:` reason string; the test is listed but not run
- `todo:`, `only:`, `fails:`, `concurrent:` booleans
- `retry:` integer
- `timeout:` a `Duration` value (`Duration(millis: …)`)

`only: true` reports the lint `nv::test::only`. Remove the flag before committing. Pass `--only`
to run only those tests.

## Assertions

Boolean forms need no trait bounds:

- `assert(condition)` / `assert(condition, message)` — hard failure; the reporter prints the
  condition's source, file and line, and for a call each operand's `Debug` form
- `check(condition)` / `check(condition, message)` — soft failure; the test continues and fails at
  the end
- `fail(message)` — hard failure with a message
- `expect_throws { body }` — runs `body`, returns the typed error, and fails when nothing is thrown

Equality forms need `Equatable` and `Debug` on the shared operand type:

- `assert_eq(actual, expected)` / `assert_ne(actual, expected)` — hard failure
- `check_eq(actual, expected)` / `check_ne(actual, expected)` — soft failure

On failure the reporter prints both operands' source text and `Debug` values, then a Vitest-style
`- Expected` / `+ Received` line diff for long strings, lists, maps and records.

## Cases and fixtures

`#[each(cases)]` expands a test once per value from a case-list function. `#[fixture]` marks a
function that later tests will request by parameter name. Fixture resolution and case expansion
are not in this release; a test that takes parameters fails when run.

## Listing and running

```text
nieve test
nieve test --list
nieve test examples/test --list --format json
nieve test -t parses_a_port
nieve test --exact -t parser_test.nv::parses_a_port
nieve test examples/test/parser_test.nv:21
```

Text `--list` prints one stable id per line: `<file>::<group>::<function>` relative to the loaded
root. JSON includes `id`, `function`, optional `name` and `group`, `file`, and the `only` / `skip` /
`todo` / `fails` flags.

The default reporter prints each test's name, status and duration, then a summary. Exit status is
`0` on success, `1` when tests fail or none are found, `2` for bad invocation or analysis failure,
and `70` when the runner itself fails. A fuel or depth budget stop fails that test; it does not
abort the run.

## Companion files

A `foo_test.nv` file can later share private items with `foo.nv` through
`#![test::companion(foo)]`. The design spelling is `#![test::for(foo)]`; `for` is reserved today,
so the shipped attribute is `companion` until attribute names can use that word.
