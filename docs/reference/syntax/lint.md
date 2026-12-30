---
id: nv::syntax::lint
aliases: [lint, lints, lint::allow, lint::warn, lint::deny, LintRef, diagnostic, diagnostic::level, nieve lint]
title: Lints and diagnostic codes
description: Change the level of a lint with lint attributes, run bundled rules with nieve lint, and declare diagnostic codes.
---

Every problem the checker reports has a code such as `nv::semantic::constant_name`. Each code has
a default level. A code at level `.Error` is a language error, and an unhandled error
fails the check. See [Expect a diagnostic](diagnostic_expect.md) for negative examples.
Any other level marks a lint, a style or hygiene rule you can turn up or down where it
applies. The diagnostic codes topic lists every code with its level.

## Change a lint's level

`lint::allow`, `lint::warn` and `lint::deny` take the lint's code as a `LintRef`. Attach one to a
declaration, a statement inside a block, or the whole module with `#![...]`.

```nieve
#[lint::allow(nv::semantic::constant_name, reason: #:md("Mirrors the wire format."))]
const max_retries = 3;

#[lint::deny(nv::semantic::constant_name)]
fn retries() -> Int {
    const backoff_steps = max_retries;
    backoff_steps
}
```

- `lint::allow` stops reporting the lint. It requires a `reason:` that says why.
- `lint::warn` reports the lint as a warning, which leaves `nieve check` passing.
- `lint::deny` reports the lint as an error.

When several lint attributes cover the same report, the innermost one decides. An annotation on a
statement covers that statement, an annotation on a declaration covers the declaration, and a
module annotation covers the file.

A `LintRef` names a declared code by its full path. Naming an unknown code reports
`nv::annotation::invalid_reference`. Naming a language error reports `nv::annotation::not_a_lint`,
because lint attributes cannot silence errors.

## Run bundled rules with `nieve lint`

`nieve lint` runs the checker and then the bundled rules under `nv::lint::*`. Configure them in
`nieve.jsonc`:

```jsonc
{
  "lint": {
    "rules": {
      "recommended": true,
      "nv": {
        "long_function": { "level": "warn", "options": { "max_statements": 40 } },
        "public_requires_explicit": "off"
      }
    },
    "categories": {
      "pedantic": "off"
    }
  }
}
```

Levels are `off`, `info`, `warn`, and `error`. Precedence, strongest first: an in-source
`#[lint::…]` attribute, then `overrides`, then `rules`, then `categories`, then `recommended`, then
the rule's default.

```text
nieve lint [paths] --only unused_import --skip long_function --tier file --format json
```

`--only` and `--skip` take a short name (`unused_import`) or `nv::unused_import`. `--tier` limits
rules to `syntax`, `file`, or `project`. Fixes and `--write` are not implemented yet.

## Declare a diagnostic

A `diagnostic` declaration names a code and carries its documentation and default level. The
bundled module `nv::lang::diagnostics::<domain>` declares the checker's codes. The checker reports
each one as `nv::<domain>::<name>`.

```nieve
#[meta::doc(#:md("A lookup took longer than its budget."))]
#[diagnostic::level(.Warn)]
pub diagnostic slow_lookup;
```

`diagnostic::level` takes a `nv::lang::diagnostic::Level`: `.Allow`, `.Warn`, `.Deny` or `.Error`.
A package may declare its own diagnostics. The checker stores their documentation and level, but
only reports and accepts as a `LintRef` the codes the bundled package declares.
