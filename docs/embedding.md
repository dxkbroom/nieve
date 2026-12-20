# Embedding and semantic tooling

Embedding is foundational. Hosts can supply functions, types, CodeObjects, attributes, searchers,
loaders, typed literal interpreters and effect consumers using the same contracts as standalone
Nieve programs.

```nieve
#![scope::import(engine::world, members: [spawn])]
#![scope::import(engine::entities, types: [Player])]

#[engine::on_event("player.joined")]
function player_joined(player: Player) {
    spawn(player)
}
```

The event parameter may be a host-defined `EventPattern` rather than a String. The host provides its
type and literal validation contract, available event metadata, the attribute signature and
materialized effect schema. Tooling can validate and complete event names without running the game
itself, when the necessary static data is provided.

```nieve
let texture: AssetPath = "textures/player.png"
let shortcut: KeyboardShortcut = "Ctrl+Shift+P"
```

## Host integration

The Rust embedding API registers host declarations before checking scripts. `Engine::call`
runs a checked entry on FuseVM and invokes the supplied Rust `Host` for bodyless operations.
Host calls are synchronous. The analyzer can inspect declarations independently of host
implementations. Runtime and compile-time capabilities are separate and host-controlled.

```rust
// Illustrative Nieve-facing embedding API, not an existing FuseVM API.
engine.register_module("engine::world", world_module)?;
engine.register_attribute("engine::events::on_event", descriptor, handler)?;
engine.register_searcher("engine::assets::find", searcher)?;
engine.register_loader("engine::assets::texture", loader)?;
```

### Host packages

The analyzer side of host integration exists today as host packages. A host package is a set of
ordinary `.nv` modules under a name the host chooses. Functions in it may leave out their bodies;
the host implements them. Every user package and detached script can import its modules as
`name::module` without declaring a dependency, and the bundled `nv` package cannot see them. A user
package cannot take a host package's name.

```nieve
// engine/world.nv, provided by the host
pub struct Player {
    name: String,
}

pub function spawn(_ player: Player) -> Int;
```

A registered host package can request compiler permissions in a top-level `package.nv`, with
the same name by which the host registers it. When constructing a host package in memory,
supply the manifest under the module path `package`.

```nieve
#![project::package(engine, permissions: [.Intrinsics])]
```

`nieve check script.nv --host path/to/engine` checks a script against the `.nv` files under a
directory, named after it. For a package, `nieve check` and the language server also read the
`hosts` map from `nieve.jsonc`. Its keys are host package import names, and its values are
directories relative to the configuration file. Explicit `--host` arguments replace the
configured hosts when checking. The editor uses each package's own host environment.
In Rust, `Session::set_host_api` replaces the whole host API with high
durability, and `Snapshot::host_calls` lists the host functions that a module's callables reach,
directly or through other callables, so a host can refuse a script before it runs. Reaching means
naming: a host function bound to a local, passed as an argument, returned or stored counts as much
as a call, because the value can be called later, and calls in code that cannot run count too. A
capability check must not under-report. The `nieve_embed` crate wraps this for embedders: an
`Engine` holds one session per VM, with `register_host`, `load`, `check` (diagnostics with spans,
lines and columns) and `host_calls`. A script reaches only what it imports: host packages are
ordinary-looking imports that the host provides instead of a manifest, the bundled `nv` package is
always in scope, and one loaded script never sees the declarations of another.
`crates/nieve_embed/examples/embed.rs` shows a complete host.

## Custom tooling

Custom analyzers and lint rules should query materialized effect schemas, target identities, type
information and provenance instead of parsing attribute text. A security lint could look for
sensitivity effects; a routing lint could verify authorization metadata for every endpoint. Multiple
attributes producing the same schema should be recognized by the same consumer.

The semantic database is shared conceptually across compiler, analyzer, linter, LSP, documentation
and host integration. Runtime metadata is a retained projection. Consumers should not need to repeat
compile-time evaluation independently. Incremental invalidation must account for resource, schema,
configuration and extension changes.

## Open decisions

Host registration ABI, descriptor format, native callback isolation, compile-time FuseVM
integration, memory management, runtime ownership, analyzer plugin execution, schema persistence and
security policies. These are requirements for future investigation, not claims that FuseVM already
implements Nieve's contracts.

## Monty-inspired request/response boundary (preferred)

The previous registration examples describe semantic discovery, not arbitrary native object
injection. Runtime native operations are described by descriptors, emitted as typed requests when a
guest task suspends, executed by Rust, and resumed with encoded responses. Native objects, pointers,
SQLx pools, terminal state and native closures stay host-owned. Requirements are named identities;
Context overlays guest bindings but is not an authority registry. Separate semantic registration,
grants and native dispatch. See [capabilities](capabilities.md), [requirements](requirements.md) and
[context](context.md).

```text
function find_user(_ id: Int) -> Option<User> {
    replica_database().find_user(id)
}

// Inferred:
// suspend function find_user(_ id: Int) -> Option<User>
// throws DatabaseError
// requires replica_database;
```

Illustrative Rust-facing protocol (not an implemented FuseVM or Monty API):

```rust
struct HostRequest {
    id: RequestId,
    execution: ExecutionId,
    task: TaskId,
    scope: ScopeId,
    requirement: RequirementId,
    callable: CallableId,
    arguments: Vec<Value>,
    dispatcher: DispatcherPolicy,
    source: SourceSpan,
}
enum HostResponse {
    Return(Value),
    Throw(EncodedReport),
    Denied(DenialReason),
}
```

Each request is authorized and validated before dispatch. Response validation includes request
identity, schema and lifetime. A suspended execution is not an Exit. An explicit guest Err returned
as data is successful completion; uncaught expected errors/defects/cancellation are represented in
Exit::Failure(Cause). A structured report crosses as encoded data, not a Rust error object. Host
redaction and budgets apply.

## Concurrent sessions and host scheduling (provisional)

Prefer cooperative single-threaded guest execution initially, with independently suspendable tasks
and multiple outstanding native requests. The host may handle nonblocking IO on an asynchronous
reactor, blocking IO on worker threads, and UI operations on the main event loop. This permits
concurrent native IO without a shared multithreaded guest heap. Parallel guest execution (e.g.
isolated VMs) is future work. Dispatchers are host-configured policies, not arbitrary thread
constructors or authority. Candidate Default/Io/Blocking/Main policies; native handler requirements
and host limits override guest preferences. Parallelism, outstanding operations and rate limits are
distinct. No mandatory Tokio runtime.

```rust
// Schematic: real session API and shutdown protocol are not yet designed.
async fn drive(mut session: Session, host: &Host) -> Result<Exit<Value>> {
    let mut pending = HostOperations::new();
    loop {
        let progress = session.poll(ExecutionBudget::instructions(10_000))?;
        for event in progress.events {
            match event {
                VmEvent::HostCall(req) => pending.start(host, req)?,
                VmEvent::CancelHostCall(id) => pending.cancel(id),
                VmEvent::ScopeOpened(id, parent) => host.open_scope(id, parent)?,
                VmEvent::ScopeClosing(id) => pending.begin_scope_close(host, id)?,
                VmEvent::Completed(exit) => return Ok(exit),
            }
        }
        for event in pending.drain_ready() {
            session.deliver(event)?;
        }
        if !progress.has_runnable_tasks {
            // Must also handle timers, cancellation, closure acknowledgements
            // and no-progress/deadlock detection in the real implementation.
            session.deliver(pending.next_event().await?)?;
        } else {
            host.yield_now().await;
        }
    }
}
```

Do not block unrelated guest tasks while one awaits native work. The runtime must correlate
responses to task/request, and include a closing/acknowledgement protocol before publishing
completion. The actual driver needs fair scheduling, timers, shutdown, cancellation, budgets and
deadlock detection; the pseudocode deliberately omits implementation details. A nonabortable
blocking operation may continue after guest cancellation, so host resources must remain valid until
it finishes or is safely abandoned. No promise of undoing external effects. Snapshots are
exploratory: live native resources cannot be blindly serialized; restoration requires compatible
program/ABI, authority revalidation and explicit resource policy.

## Checking a host iterator

A bodyless method in a host `Iterator<T>` implementation can declare its associated `Next`
effect. A script that loops over that iterator inherits the effect, and the embedding checker
includes the host method in the script's reachable calls. The complete route-loading fixture
checks by passing the host directory alongside the script.

```sh
nieve check examples/host/scripts/routes.nv --host examples/host/net
```

## Integration shapes

### Ratatui: host owns terminal

Guest-driven loop: a Nieve entrypoint emits draw(View) and next_event() requests, Rust renders with
Ratatui and reads events, returns encoded values. The guest retains logical state in its
continuation.

```text
function main() -> Unit {
    var count = 0;
    while true {
        terminal().draw(counter_view(count));
        match terminal().next_event() {
            .Key(.Up) -> { count = add(count, 1); },
            .Key(.Text("q")) -> break,
            _ -> {},
        };
    }
}

// With a suspending terminal descriptor, main infers effects suspend throws TerminalError.
// A contextual terminal requirement is part of the proposed requirements system.
```

Host-driven alternative: Rust owns event loop and invokes guest init/update/view pure functions with
encoded state and event data. Such functions need no terminal authority. Native UI widgets are
constructed from guest View data. Ratatui initialization, restoration and thread affinity remain
Rust responsibilities.

### Axum: one guest execution per HTTP request

Rust owns sockets, middleware, request authentication, SQLx pools and scheduling. Register
descriptors before compile; provide per-request grants and start an independent execution with
encoded ID. A request to replica_database.find_user routes to the replica pool. Return Option<User>
or an encoded DatabaseError report. Map Exit success to HTTP response; map expected domain errors to
appropriate statuses and redact internal failures. No Axum request or pool enters guest memory.

```rust
// Architectural pseudocode; adapter helpers and Nieve APIs are illustrative.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let state = build_host_state().await?; // native pools, semantic program, policy
    let app = axum::Router::new()
        .route("/users/{id}", axum::routing::get(handle_user))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    axum::serve(listener, app).await?;
    Ok(())
}
```

The handler starts and drives an authorized session; it must keep cancellation and cleanup linked to
request lifetime. If guest VM is not Send, place it on a compatible local executor or dedicated
guest worker and communicate with encoded events. Rust-side IO workers need not share guest memory.
These integration examples are not compilable full programs.

## Implementation work still required

FuseVM remains the intended execution foundation. Verify support or necessary extensions for
independent continuations, instruction budgets, multiple pending requests, task scheduling,
lifecycle events and snapshots before choosing concrete integration. No claims of verified FuseVM
capabilities. Keep compiler/semantic descriptor registration independent of native request dispatch.
Runtime-issued scope views, atomic acquisition/registration and cancellation are trusted primitives;
user-facing scope/operation helpers may be Nieve library code.

References: [Monty](https://github.com/pydantic/monty), [Ratatui](https://ratatui.rs/),
[Axum](https://docs.rs/axum/latest/axum/),
[Tokio spawn_blocking](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html),
[FuseVM](https://github.com/MenkeTechnologies/fusevm).
