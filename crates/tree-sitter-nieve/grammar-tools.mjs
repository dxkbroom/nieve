import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(fileURLToPath(import.meta.url));

// Each consumer gets an independent generated grammar, including the external scanner.
export function withGeneratedParser(action) {
  const directory = mkdtempSync(join(tmpdir(), 'nieve-grammar-'));
  try {
    mkdirSync(join(directory, 'src'));
    copyFileSync(join(root, 'grammar.js'), join(directory, 'grammar.js'));
    copyFileSync(join(root, 'src/scanner.c'), join(directory, 'src/scanner.c'));
    execFileSync('tree-sitter', ['generate', '--abi', '14', '--js-runtime', 'native'], {
      cwd: directory,
      stdio: 'inherit',
    });
    return action(directory);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, output] = process.argv.slice(2);
  if (command === 'test') {
    withGeneratedParser(directory => {
      cpSync(join(root, 'test'), join(directory, 'test'), { recursive: true });
      execFileSync('tree-sitter', ['test'], { cwd: directory, stdio: 'inherit' });
    });
  } else if (command === 'build-native' && output) {
    const destination = resolve(output);
    mkdirSync(dirname(destination), { recursive: true });
    withGeneratedParser(directory => {
      execFileSync('tree-sitter', ['build', '--output', destination, directory], {
        cwd: directory,
        stdio: 'inherit',
      });
    });
  } else {
    throw new Error('Usage: node grammar-tools.mjs test | build-native <output>');
  }
}
