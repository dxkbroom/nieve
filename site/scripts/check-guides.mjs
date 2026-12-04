import { spawnSync, execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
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
        const source = `${example.code}\n`;
        writeFileSync(join(scratch, 'example.nv'), source);
        const check = spawnSync(binary, ['check', 'example.nv', '--format', 'json'], {
          cwd: scratch,
          encoding: 'utf8',
        });
        if (check.error || check.signal || !check.stdout.trim()) {
          throw new Error(`${example.id}: nieve check failed to return JSON\n${check.error ?? check.stderr}`);
        }

        const diagnostics = JSON.parse(check.stdout);
        const expected = [...(example.diagnostics ?? [])].sort();
        const actual = diagnostics.map((diagnostic) => diagnostic.code).sort();
        const expectedStatus = diagnostics.some((diagnostic) => diagnostic.severity === 'error') ? 1 : 0;
        if (JSON.stringify(expected) !== JSON.stringify(actual) || check.status !== expectedStatus) {
          failures.push(`${example.id}: expected ${JSON.stringify(expected)}, got ${check.stdout.trim()}`);
          continue;
        }

        const sourceLines = example.code.split('\n');
        const displayLines = sourceLines.map((line) => ({ tokens: [], focused: line === example.focus }));
        if (example.focus && !displayLines.some((line) => line.focused)) {
          throw new Error(`${example.id}: the focused line is missing from the source`);
        }
        const captures = await highlightNieve(example.code);
        const utf8 = Buffer.from(source);
        const diagnosticLines = new Set(diagnostics.map(({ span }) =>
          utf8.subarray(0, span.start).toString('utf8').split('\n').length - 1));
        let offset = 0;
        for (const [index, line] of sourceLines.entries()) {
          let consumed = 0;
          const display = displayLines[index];
          for (const capture of captures) {
            if (capture.start >= offset + line.length) break;
            const start = Math.max(consumed, capture.start - offset);
            const end = Math.min(capture.end - offset, line.length);
            if (start >= end) continue;
            if (start > consumed) display.tokens.push({ text: line.slice(consumed, start) });
            display.tokens.push({ text: line.slice(start, end), className: capture.className });
            consumed = end;
          }
          display.tokens.push({ text: line.slice(consumed) });
          display.diagnostic = diagnosticLines.has(index);
          offset += line.length + 1;
        }
        results[example.id] = {
          lines: displayLines,
          diagnostics: diagnostics.map(({ code, message }) => ({ code, message })),
          output: JSON.stringify(diagnostics.map((diagnostic) => ({
            ...diagnostic,
            file: 'example.nv',
          })), null, 2),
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
