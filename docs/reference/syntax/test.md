---
id: nv::syntax::test
aliases: [test, fixture, each, nv::test, nieve test]
title: Tests
description: Declare tests and fixtures with attributes, and list them with nieve test --list.
---

A test is an ordinary function marked with `#[test]` from `nv::test`. Import the attributes, then
attach them to functions. Discovery finds every `#[test]` in the loaded files; file names such as
`*_test.nv` only matter because those files hold tests.

```nieve
#![scope::import(nv::test, members: [test, each])]
#![scope::import(nv::test, types: [Duration])]

#[test]
function parses_a_port() -> Unit {
    ()
}

#[test(name: "rejects garbage", timeout: Duration(millis: 500))]
function rejects_garbage() -> Unit {
    ()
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
- `skip:` reason string; the test is listed but not run later
- `todo:`, `only:`, `fails:`, `concurrent:` booleans
- `retry:` integer
- `timeout:` a `Duration` value (`Duration(millis: …)`)

`only: true` reports the lint `nv::test::only`. Remove the flag before committing.

## Cases and fixtures

`#[each(cases)]` expands a test once per value from a case-list function. `#[fixture]` marks a
function that later tests will request by parameter name. Fixture resolution and running are not
in this release.

## Listing tests

```text
nieve test --list
nieve test examples/test --list --format json
```

Text output prints one stable id per line: `<file>::<group>::<function>`. JSON includes `id`,
`function`, optional `name` and `group`, `file`, and the `only` / `skip` / `todo` / `fails` flags.
Running tests is not implemented yet; omit `--list` and the command exits with that message.

## Companion files

A `foo_test.nv` file can later share private items with `foo.nv` through
`#![test::companion(foo)]`. The design spelling is `#![test::for(foo)]`; `for` is reserved today,
so the shipped attribute is `companion` until attribute names can use that word.
