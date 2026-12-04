import { ArrowRight, CircleAlert, CircleCheck } from 'lucide-react';
import { Fragment, useId, useState } from 'react';
import { type Probe, type Verbosity } from '../../content/guides/model';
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
    : <code key={index} className="rounded bg-fd-muted px-1 py-0.5 text-[0.9em]">{part}</code>);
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
    <div className="mt-3 max-w-3xl space-y-3 leading-relaxed">
      <p><InlineCode text={summary} /></p>
      {explanation && verbosity !== 'Quick' && <p><InlineCode text={explanation} /></p>}
      {detail && verbosity === 'Detailed' && <p><InlineCode text={detail} /></p>}
    </div>
  );
}

export function GuideProbe({ probe, verbosity }: { probe: Probe; verbosity: Verbosity }) {
  const name = useId();
  const [selected, select] = useState(0);
  const example = probe.examples[selected];
  const result = results[example.id];
  const hasDiagnostics = result.diagnostics.length > 0;

  return (
    <figure className="mt-5 overflow-hidden rounded-xl border bg-fd-card">
      <figcaption className="px-4 pt-4 sm:px-5">
        <h3 id={name} className="font-semibold">{probe.title}</h3>
        {verbosity !== 'Quick' && (
          <p className="mt-1 text-sm leading-relaxed text-fd-muted-foreground"><InlineCode text={probe.prompt} /></p>
        )}
      </figcaption>

      {probe.examples.length > 1 && (
        <fieldset className="flex min-w-0 flex-wrap gap-2 px-4 py-4 sm:px-5" aria-labelledby={name}>
          {probe.examples.map((variant, index) => (
            <label key={variant.id} className="cursor-pointer text-sm">
              <input
                className="peer sr-only"
                type="radio"
                name={name}
                checked={selected === index}
                onChange={() => select(index)}
              />
              <span className="block rounded-md border px-3 py-1.5 text-fd-muted-foreground hover:bg-fd-accent peer-checked:border-fd-primary peer-checked:bg-fd-primary peer-checked:text-fd-primary-foreground peer-checked:hover:bg-fd-primary peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-fd-ring">
                {variant.label}
              </span>
            </label>
          ))}
        </fieldset>
      )}

      {example.flow && (
        <ol aria-label="Flow of inputs and types" className="mb-3 flex flex-wrap items-center gap-1.5 px-4 text-xs font-medium sm:px-5">
          {example.flow.map((step, index) => (
            <li key={step} className="flex items-center gap-1.5">
              {index > 0 && <ArrowRight aria-hidden className="size-3 shrink-0 text-fd-muted-foreground" />}
              <span className="rounded border bg-fd-background px-2 py-1.5">{step}</span>
            </li>
          ))}
        </ol>
      )}

      <pre
        tabIndex={0}
        aria-label="Nieve source code"
        className={`overflow-x-auto border-y bg-fd-background py-3 text-sm leading-6 focus-visible:outline-2 focus-visible:outline-inset focus-visible:outline-fd-ring ${probe.examples.length === 1 ? 'mt-4' : ''}`}
      ><code className="guide-code">
        {result.lines.map((line, index) => (
          <Fragment key={index}>
            {index > 0 && '\n'}
            <span
              className={`guide-code-line ${line.diagnostic ? 'guide-code-diagnostic' : line.focused ? 'guide-code-focus' : ''}`}
            >
              <span aria-hidden="true" className="guide-line-number">{index + 1}</span>
              {line.tokens.map(({ text, className }, tokenIndex) => (
                className ? <span key={tokenIndex} className={className}>{text}</span> : text
              ))}
            </span>
          </Fragment>
        ))}
      </code></pre>

      <div className="px-4 py-4 text-sm sm:px-5">
        <div aria-live="polite" aria-atomic="true">
          <p className={`flex items-center gap-2 font-semibold ${hasDiagnostics ? 'text-red-700 dark:text-red-300' : 'text-emerald-700 dark:text-emerald-300'}`}>
            {hasDiagnostics ? <CircleAlert aria-hidden className="size-4" /> : <CircleCheck aria-hidden className="size-4" />}
            {hasDiagnostics
              ? `${result.diagnostics.length} checker ${result.diagnostics.length === 1 ? 'diagnostic' : 'diagnostics'}`
              : 'Check passed'}
          </p>
          <p className="mt-2 leading-relaxed"><InlineCode text={example.explanation} /></p>
          {hasDiagnostics && (
            <ul className="mt-2 space-y-2">
              {result.diagnostics.map(({ code, message }, index) => (
                <li key={`${code}-${index}`} className="border-l-2 border-red-500/50 pl-3 leading-relaxed">
                  <code className="block break-words text-xs text-fd-muted-foreground">{code}</code>
                  {message}
                </li>
              ))}
            </ul>
          )}
        </div>

        <details className="mt-3">
          <summary className="w-fit cursor-pointer rounded-sm text-fd-muted-foreground underline-offset-4 hover:underline focus-visible:outline-2 focus-visible:outline-fd-ring">
            Show <code>nieve check</code> output
          </summary>
          <pre className="mt-2 overflow-x-auto rounded-lg border bg-fd-background p-3 text-xs" tabIndex={0}>
            <code>{`$ nieve check example.nv --format json\n${result.output}`}</code>
          </pre>
        </details>
      </div>
    </figure>
  );
}
