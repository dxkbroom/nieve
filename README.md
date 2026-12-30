# Nieve

Nieve is a statically checked language for writing scripts and embedding them in Rust applications.
The CLI supplies a `sys` package for scripts. An embedding application chooses which host operations
its scripts can call.

Nieve is in early development. Expect breaking changes.

## Run your first script

Install [mise](https://mise.jdx.dev/), then run these commands from the checkout.

```sh
mise install
mise run build
./target/debug/nieve run examples/run/src/echo.nv -- hello --loud
```

The [echo script](examples/run/src/echo.nv) prints `hello!` and `1`. Its entry function declares
the command line interface.

```nieve
fn main(_ message: String, loud: Bool = false, times: Int = 1) -> Unit {
    let text = if loud {
        concat(message, "!")
    } else {
        message
    };
    println(text);
    println(times);
}
```

The unlabeled `message` takes a positional argument. The named parameters become flags.
Try `--times 3` or pass `--help` after the separator to inspect the generated interface.

## Read the reference offline

```sh
./target/debug/nieve docs list
./target/debug/nieve docs search pipeline
./target/debug/nieve docs show try
./target/debug/nieve docs show try --agent
```

The CLI embeds the [language reference](docs/reference/syntax/overview.md). In Neovim, the
[plugin](editors/nvim/) opens the same pages with `:NieveDocs try`.

## Work on Nieve

- Check a script with `./target/debug/nieve check examples/run/src/echo.nv`.
- Explore the [embedding API](crates/nieve_embed/src/lib.rs) and
  [runnable scripts](examples/run/src/).
- Run `mise run test` for the Rust suite and `mise run test:cli` for CLI invocations.
- See the [site instructions](site/README.md) to preview the reference locally.

## Inspirations

- **Languages** — [Blood](https://github.com/anomalyco/blood), JavaScript, Koka, Kotlin, Lua, PHP,
  Python, Rust, Scala, Swift and TypeScript.
- **Runtimes and interpreters** — FuseVM, Pydantic Monty,
  [Psychoscript](https://github.com/anomalyco/psychoscript), Strykelang and Zshrs.
- **Libraries** — Cats Effect, Effect, error-stack, Kotlin Coroutines, miette, OpenTelemetry,
  Tokio, tracing and ZIO.
- **Developer tools** — Biome, EmmyLua, Mago, Oxc, Oxfmt, Oxlint, Tree-sitter and TypeScript Go.

[Explore the inspirations behind Nieve](docs/inspirations/README.md).

## License

[MIT](LICENSE)
