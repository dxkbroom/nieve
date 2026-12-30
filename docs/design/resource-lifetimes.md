# Who owns cleanup when work outlives a block?

Exploring. [Lexical defer](../reference/syntax/defer.md) already handles block exit. Imagine
opening a connection, starting a child that uses it, then leaving the block before the child
finishes. Which owner can safely close it?

Compare borrowing only until block exit with a managed lifetime that owns both the child and
the connection. For the latter, try the following order in a host test.

1. Stop admitting new children. Cancel and join the existing ones.
2. Run finalizers in reverse acquisition order, including after partial initialization.
3. If work and cleanup both failed, preserve both causes. Can `try_report` expose them without
   changing the original typed failure? What happens if cleanup also suspends?

Keep dependency lookup distinct from ownership. Two database requirements can have the same
type. Rebinding one in a child context should neither close the parent's handle nor grant a
revoked host permission. Test cancellation racing a host callback and restoration of a saved
handle after revocation. Decide where authority is checked before choosing a context API.

A factory can return immediately while its finalizer needs a service later. Should the factory's
signature expose that future obligation or capture the service now? Compare the lifetime of
the captured service with the lifetime of the resource. A deadline during cleanup is the hard case.

Further reading — [Who releases the resource?](../inspirations/runtime.md#who-releases-the-resource)
