# Running scripts

`nieve run` executes a detached script's entry function with the tree evaluator and a provisional
`sys` host package. There is no Nieve IR, FuseVM backend or suspension yet.

## Signature as CLI

An entry function's parameters are the script's CLI. Unlabeled parameters are positionals; labeled
parameters are flags. In this slice:

| Parameter | CLI |
| --- | --- |
| `_ name: String` | positional `<name>` |
| `flag: Bool = false` | `--flag` |
| `name: String` | `--name <name>` (required when there is no default) |
| `count: Int = 0` | `--count <count>` |
| unit enum | choices from the cases (`snake_case`) |
| `tag: Option<String> = .None` | optional `--tag <tag>` |
| `include: Vec<String> = []` | repeatable `--include <include>` |
| `#[cli::short("e")]` | short spelling (for example `-e`) |
| `#[meta::doc(..)]` | help text on the function or a parameter |

`nieve` projects those parameters to a [usage](https://usage.jdx.dev) spec, parses argv with usage's
parser, and converts bound values to typed Nieve arguments before the entry runs. Scripts may import
`cli::api` for the `cli::*` attributes and the `FromArg` trait declaration used by later slices.

```text
nieve run echo.nv -- hi --loud --times 2
nieve run echo.nv -- --help
nieve run deploy.nv -- api -e staging --include a --include b
nieve spec echo.nv
```

Argument errors exit 2 and print the synopsis. `--help` / `-h` on the script argv print help from
the projected spec and exit 0.

The earlier `main(args: List<String>)` form still works: every word after `--` arrives as one list.

## Shebang and completion

A first line that starts with `#!` is accepted. The runner rewrites those two bytes to `//` so the
line is a comment; the Tree-sitter grammar does not change.

```text
nieve complete echo.nv -- echo --l
```

`nieve complete` prints one candidate per line for a partial script command line, using the same
projected spec that parsing and help use.

## Host package

Scripts may import `sys::io`, `sys::env` and `sys::process`. `nieve run` implements their bodyless
functions for the current process.
