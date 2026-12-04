import { Accordion, Accordions } from 'fumadocs-ui/components/accordion';
import { Callout } from 'fumadocs-ui/components/callout';
import { CodeBlock, Pre } from 'fumadocs-ui/components/codeblock';
import { Files, Folder } from 'fumadocs-ui/components/files';
import { Tabs, TabsContent, TabsList, TabsTrigger } from 'fumadocs-ui/components/tabs';
import { ArrowRight, FileIcon } from 'lucide-react';
import { Fragment, useState } from 'react';
import { type Example, type Probe, type Verbosity } from '~/guides/model';
import checkedExamples from '@generated/guide-results.json';

interface CheckedFile {
  path: string;
  lines: {
    tokens: { text: string; className?: string }[];
    focused: boolean;
    diagnostic: boolean;
  }[];
}

interface CheckResult {
  files: CheckedFile[];
  target: string;
  diagnostics: { code: string; file: string; message: string }[];
  output: string;
}

const results: Record<string, CheckResult> = checkedExamples;

function InlineCode({ text }: { text: string }) {
  return text.split('`').map((part, index) => index % 2 === 0
    ? <Fragment key={index}>{part}</Fragment>
    : <code key={index}>{part}</code>);
}

export function GuideProse({
  summary,
  explanation,
  detail,
  verbosity,
}: {
  summary: string;
  explanation?: string;
  detail?: string;
  verbosity: Verbosity;
}) {
  return (
    <>
      <p><InlineCode text={summary} /></p>
      {explanation && verbosity !== 'Quick' && <p><InlineCode text={explanation} /></p>}
      {detail && verbosity === 'Detailed' && <p><InlineCode text={detail} /></p>}
    </>
  );
}

function GuideCode({ file, className }: { file: CheckedFile; className?: string }) {
  return (
    <CodeBlock title={file.path} className={className} data-line-numbers viewportProps={{ 'aria-label': 'Nieve source code' }}>
      <Pre><code>
        {file.lines.map((line, index) => (
          <Fragment key={index}>
            {index > 0 && '\n'}
            <span className={line.diagnostic ? 'line guide-code-diagnostic' : line.focused ? 'line highlighted' : 'line'}>
              {line.tokens.map(({ text, className }, tokenIndex) => (
                className ? <span key={tokenIndex} className={className}>{text}</span> : text
              ))}
            </span>
          </Fragment>
        ))}
      </code></Pre>
    </CodeBlock>
  );
}

function FileTree({
  paths,
  prefix = '',
  selected,
  select,
}: {
  paths: string[];
  prefix?: string;
  selected: string;
  select: (path: string) => void;
}) {
  const folders = new Map<string, string[]>();
  const files: string[] = [];
  for (const path of paths) {
    const slash = path.indexOf('/');
    if (slash === -1) {
      files.push(path);
      continue;
    }
    const name = path.slice(0, slash);
    const children = folders.get(name) ?? [];
    children.push(path.slice(slash + 1));
    folders.set(name, children);
  }

  return (
    <>
      {files.map((name) => (
        <button
          key={name}
          type="button"
          aria-label={prefix + name}
          aria-pressed={selected === prefix + name}
          onClick={() => select(prefix + name)}
          className="flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-start text-sm hover:bg-fd-accent focus-visible:outline-2 focus-visible:outline-fd-ring aria-pressed:bg-fd-accent aria-pressed:font-medium"
        >
          <FileIcon aria-hidden className="size-4 shrink-0" /> {name}
        </button>
      ))}
      {Array.from(folders, ([name, children]) => (
        <Folder key={name} name={name} defaultOpen>
          <FileTree paths={children} prefix={prefix + name + '/'} selected={selected} select={select} />
        </Folder>
      ))}
    </>
  );
}

function GuideProject({ files, diagnosticFile }: { files: CheckedFile[]; diagnosticFile?: string }) {
  const [selected, select] = useState(diagnosticFile ?? files[0].path);
  const file = files.find(({ path }) => path === selected) ?? files[0];

  return (
    <div className="my-4 grid gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
      <Files aria-label="Project files" role="group" className="max-h-60 overflow-auto">
        <FileTree paths={files.map(({ path }) => path)} selected={file.path} select={select} />
      </Files>
      <GuideCode file={file} className="my-0 self-start" />
    </div>
  );
}

function CheckedExample({ example }: { example: Example }) {
  const { files, target, diagnostics, output } = results[example.id];
  const hasDiagnostics = diagnostics.length > 0;

  return (
    <>
      {example.flow && (
        <ol aria-label="Flow of inputs and types" className="not-prose flex flex-wrap items-center gap-1.5 text-xs font-medium">
          {example.flow.map((step, index) => (
            <li key={step} className="flex items-center gap-1.5">
              {index > 0 && <ArrowRight aria-hidden className="size-3 shrink-0 text-fd-muted-foreground" />}
              <span className="rounded border bg-fd-background px-2 py-1.5">{step}</span>
            </li>
          ))}
        </ol>
      )}

      {files.length === 1
        ? <GuideCode file={files[0]} />
        : <GuideProject files={files} diagnosticFile={diagnostics[0]?.file} />}

      <Callout
        type={hasDiagnostics ? 'error' : 'success'}
        title={hasDiagnostics
          ? `${diagnostics.length} checker ${diagnostics.length === 1 ? 'diagnostic' : 'diagnostics'}`
          : 'Check passed'}
      >
        <p><InlineCode text={example.explanation} /></p>
        {hasDiagnostics && (
          <ul className="mt-2 list-none space-y-2 ps-0">
            {diagnostics.map(({ code, file, message }, index) => (
              <li key={`${code}-${index}`}>
                <code className="block break-words text-xs">{code}</code>
                {files.length > 1 && <span className="block break-words text-xs">{file}</span>}
                {message}
              </li>
            ))}
          </ul>
        )}
      </Callout>

      <Accordions>
        <Accordion title={<>Show <code>nieve check</code> output</>}>
          <CodeBlock title={`nieve check ${target} --format json`}>
            <Pre><code>{output}</code></Pre>
          </CodeBlock>
        </Accordion>
      </Accordions>
    </>
  );
}

export function GuideProbe({ probe, verbosity }: { probe: Probe; verbosity: Verbosity }) {
  return (
    <>
      <h3>{probe.title}</h3>
      {verbosity !== 'Quick' && <p><InlineCode text={probe.prompt} /></p>}
      {probe.examples.length === 1 ? <CheckedExample example={probe.examples[0]} /> : (
        <Tabs defaultValue={probe.examples[0].id}>
          <TabsList aria-label={probe.title} className="flex-wrap gap-y-0">
            {probe.examples.map((example) => (
              <TabsTrigger key={example.id} value={example.id}>{example.label}</TabsTrigger>
            ))}
          </TabsList>
          {probe.examples.map((example) => (
            <TabsContent key={example.id} value={example.id}>
              <CheckedExample example={example} />
            </TabsContent>
          ))}
        </Tabs>
      )}
    </>
  );
}
