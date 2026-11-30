import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';

mkdirSync('.generated', { recursive: true });
execFileSync(
  'tree-sitter',
  ['build', '--wasm', '--output', '.generated/nieve.wasm', '../crates/tree-sitter-nieve'],
  { stdio: 'inherit' },
);
