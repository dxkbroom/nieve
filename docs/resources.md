# Managed resources and finalization

Status: contextual cleanup, managed lifetimes, and standardized finalization are preferred. Exact
lifecycle/effect contracts and ownership are open. See [effects](effects.md), [context](context.md),
[capabilities](capabilities.md).

## One lifetime foundation, specialized interfaces

The runtime maintains a tree of managed lifetimes; lexical blocks do not automatically allocate
managed scopes. Public core requirements are `resource_scope: ResourceScope` and
`coroutine_scope: CoroutineScope`. No public bare `scope` yet. The views are runtime-issued and may
share a lifetime, but have different responsibilities. ResourceScope registers finalizers and
coordinates acquisition; CoroutineScope owns child computations and supervision. A scope constructor
always generates a fresh lifetime. Context merely installs bindings and does not own the lifetime.
Memory reclamation is not deterministic resource finalization.

## Contextual defer

`defer` is an ordinary standard-library callable (not lexical syntax), backed by the resource_scope
requirement. It registers a callback with the currently provided resource scope. It resembles
try/finally at that scope's boundary, not necessarily at the end of the function that calls it.

```text
function temporary_file() -> File {
    let file = filesystem().create_temp();
    defer { file.close(); };
    file
}

// Inferred:
// suspend function temporary_file() -> File
// throws FileError
// requires filesystem, resource_scope;
// Pending finalization: CloseError, filesystem, possible suspension.
```

The file is still available after temporary_file returns, until the owning scope closes. This
example illustrates registration, not safe acquisition: use `using` for acquisition that could be
interrupted before registration. A lexical lifetime can be expressed with a local `scoped { ... }`
rather than a second defer mechanism. Register finalizers once, normally LIFO within their
dependency order; do not silently suppress body or cleanup failures. An outcome-aware defer overload
accepting ScopeExit is a useful candidate.

```text
function defer<effect E>(
    _ action: function() -> Unit effects E,
) -> Unit
requires resource_scope {
    resource_scope().add_finalizer(action);
}
```

This simplified signature omits the still-open pending-effect notation. Registering a callback is
not executing it. The captured environment must remain valid through finalization.

## using: acquire and register release

Acquisition is deferred (implicitly wrapped, explicitly invoked by callee) so the helper can
coordinate cancellation and acquisition-to-registration. A successful acquisition is registered
before returning the value; if registration fails, release must be attempted without losing the
original failure. Partial acquisition failures are the acquisition implementation's responsibility.
A finalizer may suspend or throw. Release effects are charged at the owning lifetime's completion,
not immediately at using's return.

Three preferred overload shapes, with schematic effect notation:

```text
function using<T, effect A>(
    _ acquire: deferred T effects A,
) -> T
effects A
requires resource_scope
when T: Finalizable;

function using<T, effect A, effect R>(
    _ acquire: deferred T effects A,
    _ release: function(_ resource: T) -> Unit effects R,
) -> T
effects A
requires resource_scope;

function using<T, effect A, effect R>(
    _ acquire: deferred T effects A,
    _ release: function(_ resource: T, _ exit: ScopeExit)
        -> Unit effects R,
) -> T
effects A
requires resource_scope;
```

All three register the relevant release effects; the first obtains them from the selected
finalization contract. The exact type-level notation for that obligation is not specified. Generic
Finalizable must admit effects, not accidentally require an infallible synchronous method. Overload
resolution needs to distinguish one- and two-parameter closures and implicit `it`; no magical
argument-bearing autoclosure syntax is required.

```text
let file = using(filesystem().open(path));
let custom = using(filesystem().open(path)) { it.close(); };
let tx = using(database().begin_transaction()) { transaction, exit ->
    match exit {
        .Success -> transaction.commit(),
        .Failure(_) -> transaction.rollback(),
    };
};
```

`ScopeExit` is a proposed outcome view (success or failure including cancellation), not necessarily
the generic Exit<T,E> containing the body result. Decide whether cleanup sees original body/child
exit, accumulated prior cleanup failures, or both; transaction policy must be explicit. No automatic
success conversion or failure suppression by a finalizer.

The frontend's [`defer` statement](reference/syntax/defer.md) registers block cleanup.
Its exit binding describes normal exits and typed errors through `Result<Unit, E>`.
`ScopeExit` above models a possible runtime resource scope with cancellation.

## Standardized finalize operation

```text
pub operation finalize;

trait Finalizable {
    function finalize(self, _ exit: ScopeExit) -> Unit;
}

impl nv::op::finalize for Transaction {
    function finalize(self, _ exit: ScopeExit) -> Unit {
        match exit {
            .Success -> self.commit(),
            .Failure(_) -> self.rollback(),
        };
    }
}
```

The trait example is a shape, not a complete effect-polymorphic contract. `using(resource)` resolves
the recognized operation identity and contract. It never closes every value just because its type
implements finalize. Borrowed resources are not automatically acquired/owned. Separate `dispose` or
`using let` syntax is not needed initially; earlier examples are exploratory. Host transactions
remain native on the host; symbolic access is explicitly scoped and validated.

## Scope helper implementation

The standard library can be written largely in Nieve over trusted lifetime primitives. `provide`
accepts a materialized Context only. Managed helpers construct that context inside the lifetime.

```text
pub function scoped<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects satisfy(complete_scope(E, resource_scope), resource_scope) {
    runtime::managed_scope { |lifetime|
        let context = Context().add(resource_scope, lifetime.resources());
        provide(context, action)
    }
}
```

The helper's signature is illustrative; complete_scope must account for actual lifetime ownership
and finalization. Runtime primitives must preserve the installed cleanup environment and enforce
cancellation/liveness. A normal lexical return is not equivalent to closing all inherited scopes.

```text
function read_config(_ path: Path) -> Buffer {
    scoped {
        let file = using(filesystem().open(path));
        file.read()
    }
}

// Inferred:
// suspend function read_config(_ path: Path) -> Buffer
// throws OpenError | ReadError | CloseError
// requires filesystem;
```

Assumes corresponding file contracts. An outer try_report observes expected errors during scope
completion, an inner one around acquisition observes acquisition only. A resource must not escape
its lifetime in usable form; compile-time escape rules and runtime safeguards are open.

## Scope closure and failure

On normal completion of a structured scope, join finite children before releasing resources they can
use. On failure/cancellation, cancel then join relevant children before release. Long-lived service
workers need an explicit shutdown phase (signal/cancel before joining); blindly joining before a
finalizer that stops the worker deadlocks. Distinguish shutdown hooks from final release, or use
finer service-owned scopes; exact API remains open. Disallow new work from extending a closing scope
indefinitely. Ensure dependency-aware release, attempt remaining finalizers after errors, aggregate
failures in Cause::Sequential or Cause::Parallel as appropriate. Cancellation-resistant cleanup is
bounded by host policy, not guaranteed after process kill or arbitrary runtime corruption. Host
scope closure may require acknowledgement of outstanding native operations. See errors.md and
embedding.md.

## Concurrency connection (provisional)

`coroutine_scoped` and `supervisor_scoped` can be Nieve wrappers around runtime::managed_scope with
fail-fast and supervisor policies, constructing Context().add(coroutine_scope,
lifetime.coroutines()). A combined helper (candidate `managed`) provides both views from one
lifetime. Explicit nested calls create child lifetimes. `launch` and `async` consume
coroutine_scope; Job exposes cancel/join, Deferred<T,E> exposes a memoized concurrent outcome
through invocation. These are not a finalized concurrency API. Child completion effects must be
included in scope completion. Supervisors isolate sibling failure but do not swallow cancellation or
unobserved errors. Dispatcher policies and native work are host-controlled; see embedding.md.

### Standard-library coroutine wrappers (illustrative)

```text
pub suspend function coroutine_scoped<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects satisfy(
    complete_scope(E, coroutine_scope),
    coroutine_scope,
) {
    runtime::managed_scope(supervision: .FailFast) { |lifetime|
        let context = Context().add(coroutine_scope, lifetime.coroutines());
        provide(context, action)
    }
}

pub suspend function supervisor_scoped<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects satisfy(
    complete_scope(E, coroutine_scope),
    coroutine_scope,
) {
    runtime::managed_scope(supervision: .Supervisor) { |lifetime|
        let context = Context().add(coroutine_scope, lifetime.coroutines());
        provide(context, action)
    }
}

pub suspend function managed<T, effect E>(
    _ action: function() -> T effects E,
) -> T
effects satisfy(
    complete_scope(E, resource_scope, coroutine_scope),
    resource_scope, coroutine_scope,
) {
    runtime::managed_scope { |lifetime|
        let context = Context()
            .add(resource_scope, lifetime.resources())
            .add(coroutine_scope, lifetime.coroutines());
        provide(context, action)
    }
}
```

The effects algebra is schematic and must distinguish supervisor observation from fail-fast
propagation, and represent pending effects by owning lifetime. The signatures do not establish that
any closure can safely escape or that cancellation can be recovered. These helpers demonstrate the
preferred standard-library/native split, not an implemented scheduler.

```text
function load_dashboard(_ id: UserId) -> Dashboard {
    coroutine_scoped {
        let profile = async { load_profile(id) };
        let activity = async { load_activity(id) };
        Dashboard(profile: profile(), activity: activity())
    }
}

// Inferred (assuming the two loaders suspend and throw indicated errors):
// suspend function load_dashboard(_ id: UserId) -> Dashboard
// throws ProfileError | ActivityError
// requires profiles, activities;
```

## Open questions

Effect-polymorphic finalization trait, lifetime-indexed obligations, scope exit representation,
cancellation shielding and deadlines, cleanup order, shutdown phases, escape checks, concurrent
resource access, partial initialization, host resource protocol. Full coroutine/stream/layer specs
await further discussion.

References: [Effect resource management](https://effect.website/docs/),
[ZIO Scope](https://zio.dev/reference/resource/scope/),
[Cats Effect Resource](https://typelevel.org/cats-effect/docs/std/resource),
[Python contextlib](https://docs.python.org/3/library/contextlib.html),
[TypeScript using declarations](https://www.typescriptlang.org/docs/handbook/variable-declarations.html#using-declarations),
[Lua 5.4 to-be-closed variables](https://www.lua.org/manual/5.4/manual.html#3.3.8).
