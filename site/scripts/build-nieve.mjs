import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const output = execFileSync(
  'cargo',
  ['build', '--locked', '--quiet', '--bin', 'nieve', '--message-format=json-render-diagnostics'],
  { cwd: repo, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
);
const messages = output.trim().split('\n').map(line => JSON.parse(line));
const cli = messages.find(message => message.target?.name === 'nieve' && message.executable);
if (!cli) throw new Error('Cargo did not report a Nieve executable');
const build = messages.find(message =>
  message.reason === 'build-script-executed' && message.package_id === cli.package_id);
if (!build) throw new Error('Cargo did not report the Nieve build directory');

export const catalog = join(build.out_dir, 'reference.json');
export const navigation = join(build.out_dir, 'navigation.json');
