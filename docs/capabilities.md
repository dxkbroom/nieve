# Capabilities and host authority

Status: preferred Monty-inspired boundary. Capability declaration syntax, resource ABI and
authorization representation remain open. See [requirements](requirements.md),
[context](context.md), [embedding](embedding.md).

## Authority is not dependency injection

A named requirement describes a contextual dependency. Some dependencies (filesystem, network,
database, terminal) represent authority to request host operations; many (locale, preferences, guest
services) do not. Context membership never manufactures host authority. The analyzer verifies
declared requirements, while the host checks grants and actual requests independently. Imports only
expose semantic identities. A guest implementation of an interface cannot impersonate a host
capability.

```text
pub requirement primary_database: Database;
pub requirement replica_database: Database;
```

`Database` can be a compiler-described external interface. The previously proposed `capability`
declaration is optional syntax research, not a new committed keyword. Host-defined semantic types
and callable descriptors establish the request contract before analysis. Calling a host-backed
operation suspends the relevant computation and returns a typed request to Rust. A symbolic
interface identity is not a native object. Reading the contextual reference need not suspend if
resolved locally; fetching host data may require an explicit request.

## What crosses the boundary

Ordinary encoded values, structured data, stable callable/requirement identities, typed
errors/reports and request metadata may cross a validated boundary. Do not inject arbitrary Rust
objects, native pointers, native closures or database/terminal handles into the VM. Native resources
stay host-owned. If independently addressable resources are needed, explore a deliberate opaque,
scoped resource protocol; it must not become arbitrary host object injection. Monty is an
inspiration for request/response suspension, not a claim that its API forbids every kind of opaque
host object reference.

```text
function find_user(_ id: Int) -> Option<User> {
    let db = replica_database();
    db.find_user(id)
}

// Inferred:
// suspend function find_user(_ id: Int) -> Option<User>
// throws DatabaseError
// requires replica_database;
```

The native pool never enters guest memory. A conceptual request contains the trusted
execution/task/scope identity, requirement ID, callable ID, validated encoded arguments and source
provenance. Rust selects the correct database pool. The response is encoded user data or a typed
failure. No runtime reflection can recover a native pointer. Runtime and compile-time grants are
distinct.

## Declared requirement attribute

The bundled `nv::lang::capability` module declares `requires` so a module, function or method can
record the capability it expects. The checker validates the target and stores the value. Neither
the analyzer nor the host enforces it yet, and the string argument is a placeholder until the
requirement syntax above settles.

```nieve
#[meta::targets([.Module, .Function, .Method])]
pub attribute requires(_ capability: String);
```

## Grants and enforcement

The host should validate entrypoint contracts, then validate each actual call before execution:
identity, operation permission, scope/task liveness, phase, argument schema, resource ownership and
quotas. A preflight check is useful but insufficient on its own. Optional requirement access does
not bypass authority checks. Grant policies may constrain paths, targets, rows, request sizes,
operation types, concurrency and time. Trusted request metadata must be generated/validated by
runtime and host, not accepted as arbitrary guest claims. Denial classification (typed error, defect
or dedicated policy failure) remains open; do not silently convert denial into an optional absence.

Three separate layers: semantic registry (analyzable contracts), authorization policy (per
execution/operation), host dispatcher (native implementations and resources). Host registration does
not automatically give the VM arbitrary callable Rust function pointers. A host may choose a match
dispatcher, handler table, event loop or remote bridge. Each request and response should be
correlated and validated; reject duplicate, late or wrong-scope responses as specified by protocol.

## Resource ownership and cancellation

For transactions, sessions or other managed resources, prefer host scope association when practical.
Rust tracks resources by execution/lifetime and restricts access to the owning scope and permitted
descendants. Guest code may use a contextual service such as transaction_database; actual SQLx
transaction remains on host. Resource escape cannot extend authority. A scope closing while native
operations are outstanding must keep necessary resources alive until operations finish or
acknowledge cancellation. A running blocking operation may be nonabortable; abandoning a guest
continuation does not undo external effects. Host cleanup must survive guest termination where
possible; hard process kill cannot guarantee cleanup. Explicit resource identifiers, if adopted,
require unforgeability, lifetime enforcement, non-reuse and serialization policy.

## Observability

Audit host operation identity, grant decisions, source spans, trusted trace correlation, resource
lifetime and outcome. Reports exchanged with the guest must be redacted and encoded; no native error
object is injected. A guest's trace metadata is not an authorization token. Budgets include
instruction count, pending requests, tasks, memory, wall time and cleanup limits. Dispatchers convey
scheduling preferences, never new authority.

## Open decisions

Host/guest interface declaration syntax, ABI and encoding, grant representation/revocation, callback
reentrancy, opaque resource references, snapshot restoration authorization, scope-closing handshake,
cancellation races, trust policy for compile-time providers. No claim that FuseVM already exposes
the required protocol.

References: [Pydantic Monty](https://github.com/pydantic/monty),
[Monty docs](https://pydantic.dev/docs/monty/),
[FuseVM](https://github.com/MenkeTechnologies/fusevm).
