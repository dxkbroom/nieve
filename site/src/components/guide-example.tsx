import { Accordion, Accordions } from 'fumadocs-ui/components/accordion';
import { Callout } from 'fumadocs-ui/components/callout';
import { CodeBlock, Pre } from 'fumadocs-ui/components/codeblock';
import { Tabs, TabsContent, TabsList, TabsTrigger } from 'fumadocs-ui/components/tabs';
import { ArrowRight } from 'lucide-react';
import { Fragment } from 'react';
import { type Example, type Probe, type Verbosity } from '../../content/guides/model';
import checkedExamples from '../../.generated/guide-results.json';

interface CheckResult {
  lines: {
    tokens: { text: string; className?: string }[];
    focused: boolean;
    diagnostic: boolean;
  }[];
  diagnostics: { code: string; message: string }[];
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

function CheckedExample({ example }: { example: Example }) {
  const { lines, diagnostics, output } = results[example.id];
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

      <CodeBlock title="example.nv" data-line-numbers viewportProps={{ 'aria-label': 'Nieve source code' }}>
        <Pre><code>
          {lines.map((line, index) => (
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

      <Callout
        type={hasDiagnostics ? 'error' : 'success'}
        title={hasDiagnostics
          ? `${diagnostics.length} checker ${diagnostics.length === 1 ? 'diagnostic' : 'diagnostics'}`
          : 'Check passed'}
      >
        <p><InlineCode text={example.explanation} /></p>
        {hasDiagnostics && (
          <ul className="mt-2 list-none space-y-2 ps-0">
            {diagnostics.map(({ code, message }, index) => (
              <li key={`${code}-${index}`}>
                <code className="block break-words text-xs">{code}</code>
                {message}
              </li>
            ))}
          </ul>
        )}
      </Callout>

      <Accordions>
        <Accordion title={<>Show <code>nieve check</code> output</>}>
          <CodeBlock title="nieve check example.nv --format json">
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
