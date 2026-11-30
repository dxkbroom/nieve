import { mkdirSync, symlinkSync, existsSync, lstatSync, rmSync } from 'node:fs';
import { resolve } from 'node:path';

const target = resolve('content/docs');
const source = resolve('../docs/reference');
mkdirSync('content', { recursive: true });
if (existsSync(target)) {
  const stats = lstatSync(target);
  if (!stats.isSymbolicLink()) {
    throw new Error(`${target} exists and is not a symlink to the shared reference`);
  }
  rmSync(target);
}
symlinkSync(source, target);
