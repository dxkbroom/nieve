# Resuming an interrupted upload

After a connection drops, the server reports the byte range it already accepted.
The client uses a longer retry budget for the resumed request and raises its
retry delay after an unsuccessful attempt.

- [Retry policy](src/retry/policy.nv) defines the standard defaults. A request can
  derive its delay from the deadline, and a caller can override either setting.
- [Upload chunks](src/transport/chunk.nv) accept a byte offset and length or a
  start and exclusive end. The second initializer delegates to the first. Both
  report `InvalidRange` for invalid ranges. A new chunk starts at zero attempts.
- [Resume logic](src/resume.nv) uses the defaults, replaces the retry delay, and
  counts an attempt without changing the chunk's offset or length.

Run `nieve check examples/packages/upload_client` from the repository root.
In Neovim, try completion on `policy.` or hover over `UploadChunk` at the
resumption call site to see the selected initializer.
