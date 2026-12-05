import { spawnSync, execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { guides } from '../content/guides/index.ts';
import { highlightNieve } from '../src/lib/nieve-highlight.ts';

const repo = fileURLToPath(new URL('../..', import.meta.url));
const artifacts = execFileSync(
  'cargo',
  ['build', '--locked', '--quiet', '--bin', 'nieve', '--message-format=json-render-diagnostics'],
  { cwd: repo, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
);
const binary = artifacts.trim().split('\n').map((line) => JSON.parse(line))
  .find((message) => message.target?.name === 'nieve' && message.executable)?.executable;
if (!binary) throw new Error('Cargo did not report a Nieve executable');

async function displayLines(code, focus, diagnosticSpans) {
  const captures = await highlightNieve(code);
  const utf8 = Buffer.from(code);
  const diagnosticLines = new Set(diagnosticSpans.map(({ start }) =>
    utf8.subarray(0, start).toString('utf8').split('\n').length - 1));
  let offset = 0;
  return code.split('\n').map((line, index) => {
    const tokens = [];
    let consumed = 0;
    for (const capture of captures) {
      if (capture.start >= offset + line.length) break;
      const start = Math.max(consumed, capture.start - offset);
      const end = Math.min(capture.end - offset, line.length);
      if (start >= end) continue;
      if (start > consumed) tokens.push({ text: line.slice(consumed, start) });
      tokens.push({ text: line.slice(start, end), className: capture.className });
      consumed = end;
    }
    tokens.push({ text: line.slice(consumed) });
    offset += line.length + 1;
    return { tokens, focused: line === focus, diagnostic: diagnosticLines.has(index) };
  });
}

const scratch = mkdtempSync(join(tmpdir(), 'nieve-guides-'));
const results = Object.create(null);
const failures = [];
const seen = new Set();
try {
  for (const guide of guides) {
    const probes = Object.values(guide.walkthroughs).map((walkthrough) => walkthrough.probe);
    const sectionIds = new Set();
    for (const section of guide.sections) {
      if (sectionIds.has(section.id)) throw new Error(`Duplicate section ${guide.slug}/${section.id}`);
      sectionIds.add(section.id);
      probes.push(section.probe);
    }
    for (const probe of probes) {
      for (const example of probe.examples) {
        if (seen.has(example.id)) throw new Error(`Duplicate guide example ${example.id}`);
        seen.add(example.id);
        const { target, files } = example.project ?? {
          target: 'example.nv',
          files: { 'example.nv': example.code },
        };
        const cwd = mkdtempSync(join(scratch, 'example-'));
        for (const [path, code] of Object.entries(files)) {
          const file = join(cwd, path);
          mkdirSync(dirname(file), { recursive: true });
          writeFileSync(file, `${code}\n`);
        }
        const check = spawnSync(binary, ['check', target, '--format', 'json'], {
          cwd,
          encoding: 'utf8',
        });
        if (check.error || check.signal || !check.stdout.trim()) {
          throw new Error(`${example.id}: nieve check failed to return JSON\n${check.error ?? check.stderr}`);
        }

        const diagnostics = JSON.parse(check.stdout).map((diagnostic) => ({
          ...diagnostic,
          file: relative(cwd, resolve(cwd, diagnostic.file)).split(sep).join('/'),
        }));
        const expected = [...(example.diagnostics ?? [])].sort();
        const actual = diagnostics.map((diagnostic) => diagnostic.code).sort();
        const expectedStatus = diagnostics.some((diagnostic) => diagnostic.severity === 'error') ? 1 : 0;
        if (JSON.stringify(expected) !== JSON.stringify(actual) || check.status !== expectedStatus) {
          failures.push(`${example.id}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(diagnostics)}`);
          continue;
        }

        const displayed = [];
        for (const [path, code] of Object.entries(files)) {
          const spans = diagnostics.filter((diagnostic) => diagnostic.file === path)
            .map((diagnostic) => diagnostic.span);
          displayed.push({ path, lines: await displayLines(code, example.focus, spans) });
        }
        if (example.focus && !displayed.some(({ lines }) => lines.some((line) => line.focused))) {
          throw new Error(`${example.id}: the focused line is missing from the source`);
        }
        results[example.id] = {
          files: displayed,
          target,
          diagnostics: diagnostics.map(({ code, file, message }) => ({ code, file, message })),
          output: JSON.stringify(diagnostics, null, 2),
        };
      }
    }
  }
} finally {
  rmSync(scratch, { recursive: true, force: true });
}

if (failures.length > 0) throw new Error(failures.join('\n'));
const output = new URL('../.generated/guide-results.json', import.meta.url);
mkdirSync(new URL('.', output), { recursive: true });
writeFileSync(output, JSON.stringify(results));
console.log(`Checked ${seen.size} Nieve guide examples.`);
