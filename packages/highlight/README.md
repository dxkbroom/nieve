# nieve-highlight

Tree-sitter syntax highlighting for Nieve source. The grammar comes from
`crates/tree-sitter-nieve` and the captures from
`editors/nvim/queries/nieve/highlights.scm`; this package only packages them for
JavaScript and TypeScript consumers.

The package returns **scopes** (`keyword`, `string.escape`, `entity.name.type`,
…), never colours. A consumer resolves them against its own theme.

## Usage

```ts
import { highlightNieve, init } from 'nieve-highlight';

await init();
const result = await highlightNieve('pub function main() -> Unit {}');

for (const line of result.lines) {
  for (const span of line.spans) {
    console.log(span.scope, line.text.slice(span.start, span.end));
  }
}
```

`span.start` and `span.end` are UTF-16 offsets into `line.text`, so they can be
used with `String.prototype.slice` directly. `result.hasError` is true when the
parse contains `ERROR` or missing nodes; `result.errors` lists their offsets and
positions, which is useful for checking examples.

### Browsers

`Parser.init()` normally finds web-tree-sitter's own wasm next to the
dependency. A bundler relocates it, so pass both wasm URLs:

```ts
import grammarWasm from 'nieve-highlight/nieve.wasm?url';
import runtimeWasm from 'web-tree-sitter/web-tree-sitter.wasm?url';

await init({ grammar: grammarWasm, runtime: runtimeWasm });
```

Node consumers can call `init()` with no options.

## API

```ts
init(options?: { grammar?: string | URL | Uint8Array; runtime?: string | URL }): Promise<void>
highlightNieve(code: string): Promise<Result>
highlight(code: string): Promise<Result>   // alias
```

```ts
interface Result {
  lines: { text: string; spans: Span[] }[];
  spans: Span[];
  hasError: boolean;
  errors: { start: number; end: number; line: number; column: number; message: string }[];
}
```

## Development

`dist/` and `src/generated/` are build outputs and are not committed. The build
regenerates the query and top-level node names, compiles the wasm, and runs
`tsc`:

```sh
npm run build
npm run test
```

Building the wasm needs the `tree-sitter` CLI and Docker (the CLI uses the
emscripten image when `emcc` is not installed).

## Releases

Publishing is tag-driven: bump the version, merge, then push a
`highlight-v<version>` tag. The workflow builds the wasm and publishes with npm
trusted publishing. `prepublishOnly` also runs the build, so a manual
`npm publish` ships artifacts from the current grammar and query.
