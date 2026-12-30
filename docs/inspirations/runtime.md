# Runtime and embedding

## What does the host let a program see?

Anomaly's [Psychoscript](https://github.com/anomalyco/psychoscript) makes host functions the
boundary of a JavaScript program's access to the outside world. We use it in
[the MDX compiler](../../crates/nieve_docgen/src/queries.rs). A page can ask for
`declaration('try')` and map over `files('try')`. The host decides which package those names
refer to. What is the smallest interface that would also let a page inspect overloads?

Compare [Monty](https://github.com/pydantic/monty) and
[Lua's C API](https://www.lua.org/manual/5.4/manual.html#4) when designing host calls.
If a script pauses while waiting for a host response, which permissions should be checked again
when it resumes?

## Which work belongs in the VM?

[Zshrs](https://github.com/MenkeTechnologies/zshrs) and
[Strykelang](https://github.com/MenkeTechnologies/strykelang) offer other language implementations
to compare with [our FuseVM fork](../../crates/fusevm/FORK.md). Trace one loop through lowering.
Where can the host interrupt it without teaching the VM about Nieve syntax?

## Who releases the resource?

Compare
[Python's ExitStack](https://docs.python.org/3/library/contextlib.html#contextlib.ExitStack),
[ZIO scopes](https://zio.dev/reference/resource/scope/) and [Effect](https://effect.website/).
Picture a child task still using a connection when its parent exits. Which part of the program
supplies the connection, which owns it and which can wait for the child?

[Koka](https://koka-lang.github.io/koka/doc/book.html) offers another angle. Can a caller see
the effects of acquiring the connection separately from those of its eventual cleanup?
