# Nieve

Nieve is a statically checked language for writing scripts and embedding them in Rust applications.
The CLI supplies the [`sys` copo](copos/sys) for scripts. An embedding application chooses which host operations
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
./target/debug/nieve docs ref try
./target/debug/nieve docs ref try --agent
```

The CLI embeds the [language reference](copos/nv/docs/reference/syntax/overview.md). In Neovim, the
[plugin](editors/nvim/) opens the same pages with `:NieveDocs try`.

Use `nieve docs ref --copo copos/nv try` to preview [authored pages](copos/nv/docs/reference/) from disk.

## Work on Nieve

- Check a script with `./target/debug/nieve check examples/run/src/echo.nv`.
- Explore the [embedding API](crates/nieve_embed/src/lib.rs) and
  [runnable scripts](examples/run/src/).
- Run `mise run test` for the Rust suite and `mise run test:cli` for CLI invocations.
- See the [site instructions](site/README.md) to preview the reference locally.

## License

[MIT](LICENSE)
