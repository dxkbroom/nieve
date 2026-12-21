# Running scripts

`nieve run` checks a script, compiles the entry and its reachable functions to FuseVM chunks,
and executes them. The CLI provides the `sys` host package. Constants, literal hooks, and
attributes use the same VM and intrinsic implementations with a compiler-service environment.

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

## Subcommands

A `#[cli::subcommands]` enum parameter of `main` becomes the command tree: each variant is a
`cmd`, `#[cli::args]` structs and inline fields become that command's flags and positionals,
`#[cli::subcommand]` nests another group (`Option<E>` optional, bare `E` required),
`#[cli::default]` sets the root `default_subcommand`, and `#[cli::flatten]` /
`#[cli::global]` splice shared flags. Dispatch is an ordinary exhaustive `match` on the bound
enum value.

```text
nieve run tool.nv -- status --verbose
nieve run tool.nv -- sw main --create
nieve run nested.nv -- -q config -f a.toml --long
nieve run nested.nv -- sync apply
nieve spec tool.nv
```

`#[cli::command]` functions are flat sugar: with a parameterless `main`, sibling command functions
project as the root tree and `nieve run` dispatches to the selected function.

## Entry points and exits

| Entry | How |
| --- | --- |
| Script | `nieve run file.nv` |
| Package default | `nieve run` with `src/main.nv` in the package |
| Package binary | `nieve run --bin NAME` reading `#![project::bin(name: "…", entry: "…")]` from `package.nv` |
| One-liner | `nieve run -e 'println(1)'` |
| Task | `nieve task build` over `tasks.nv` (`#[cli::command]` sugar) |

| Outcome | Status |
| --- | --- |
| `Unit` / `true` / `0` | 0 |
| `false` / `1` / typed run failure | 1 |
| Argument error | 2 |
| Unsupported construct / defect | 70 |
| SIGINT (reserved) | 130 |
| Missing host operation at preflight | 69 |
| Denial (reserved, host/07) | 77 |

`--json-errors` prints `{ "error": … }` on stderr for run failures. The `cli::api` host package
declares `ExitStatus` for `Int` and `Bool`; `nieve run` maps those return shapes today.

## Host package

Scripts may import `sys::io`, `sys::env`, `sys::fs`, `sys::process`, `sys::time`, `sys::random`,
`sys::term`, `sys::permissions` and `sys::signal`. Bodyless functions there are host operations.
Each carries a stable identity with `#[host::op(name:, since:)]` (from `nv::lang::host`). Before
the entry runs, `nieve run` collects the operations the entry reaches (`required_ops`) and refuses
to start with exit 69 if any are missing from the host's implementation list. Scripts that use
`cli::*` attributes also import `cli::api`.

The runnable examples form a package under `examples/run`. Its `nieve.jsonc` supplies the
`sys` and `cli` host declarations from this checkout, so `nieve check examples/run` checks all
of them. Run a particular example with `nieve run examples/run/src/echo.nv -- hello`.

`sys::env` keeps an overlay: `set` / `unset` change this execution's view and what children
inherit, never the host process environment. `sys::process.run` takes argv as data and IO modes
(`.Pipe`, `.Inherit`, `.Null`, `.File`, `.Bytes`); a nonzero child exit is a `status`, not an
error. `sys::fs` covers read/write/list/stat/mkdir/remove/rename/copy/temp_dir/walk/glob (paths as
strings; open/stream forms wait for host/05). `sys::term` exposes `is_tty`, `size`, and
whole-value stdin/stdout/stderr reads and writes. `sys::permissions.query` always returns
`.Granted` until host/07. `sys::signal` is declared and unimplemented (exit 69 when reached).
`sys::time` and `sys::random` cover clocks, sleep, and a seedable PRNG.

```text
nieve run examples/run/src/missing_host_op.nv   # exits 69: process.missing
nieve run examples/run/src/missing_signal.nv    # exits 69: signal.signals
nieve run examples/host/ops/declared.nv     # runs implemented ops
nieve run examples/run/src/env_overlay.nv
nieve run examples/run/src/process_run.nv
nieve run examples/run/src/time_random.nv
nieve run examples/run/src/fs_roundtrip.nv
nieve run examples/run/src/term_permissions.nv
```
