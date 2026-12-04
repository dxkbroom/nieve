import type { Guide } from './model.ts';

const job = `enum JobState {
    Queued,
    Failed(String),
    Retrying { attempt: Int, delay: Int },
}`;

const slot = 'enum Slot<T> { Empty, Filled(T) }';

export const enums: Guide = {
  slug: 'enums-and-variants',
  title: 'Enums and Variants',
  description: 'Model a closed set of alternatives and give each variant its own payload.',
  walkthroughs: {
    requests: {
      summary: 'Give each request job exactly one state. Store an error message only for a failure and retry details only for a retry.',
      explanation: '`Queued` needs no data. `Failed` carries one string. `Retrying` names two fields so callers can identify the numbers.',
      detail: 'The signature says all branches return `JobState`. That expected type allows leading-dot shorthand on either branch.',
      probe: {
        title: 'Construct a job state',
        prompt: 'How do the declarations of the variants change the call sites?',
        examples: [{
          id: 'enum-job-state',
          label: 'Model three states',
          code: `${job}

function state(_ retrying: Bool) -> JobState {
    if retrying { .Retrying(attempt: 2, delay: 250) } else { .Queued }
}

function failed() -> JobState { JobState::Failed("deadline exceeded") }`,
          explanation: 'Use labels for the named fields. The single message is positional, and the unit variant stands alone.',
          focus: '    if retrying { .Retrying(attempt: 2, delay: 250) } else { .Queued }',
        }],
      },
    },
    text: {
      summary: 'Classify a parsed log line as empty, plain text, or a namespaced label.',
      explanation: 'A return type tells the checker what the leading dot means. A qualified name supplies the enum directly.',
      detail: 'A record variant declares its fields in braces. Its value uses parentheses and labeled arguments.',
      probe: {
        title: 'Return alternatives from a classifier',
        prompt: 'Where does the checker learn which enum these variants belong to?',
        examples: [{
          id: 'enum-log-kind',
          label: 'Construct each alternative',
          code: `enum LogKind {
    Empty,
    Plain(String),
    Qualified { namespace: String, label: String },
}

function empty() -> LogKind { .Empty }
function plain(_ line: String) -> LogKind { .Plain(line) }

function timeout() -> LogKind {
    LogKind::Qualified(namespace: "http", label: "timeout")
}`,
          explanation: '`empty` and `plain` use their declared result type. `LogKind::Qualified` names the enum at the value site.',
        }],
      },
    },
  },
  sections: [
    {
      id: 'variant-shapes',
      title: 'Unit, positional, and named-field variants',
      index: 'Match a variant declaration to its construction syntax.',
      summary: 'Declare variants separated by commas. A unit variant has no arguments, a positional variant takes one unlabeled payload, and a record variant takes labeled field arguments.',
      explanation: 'Use `Type::Variant` to qualify the name. The type is the enum across all of its variants, so all three shapes can be passed to the same parameter.',
      detail: 'Use `pub enum` and an import with `types:` across modules. Add inherent methods in a separate `impl` block.',
      probe: {
        title: 'Pass different variants to the same function',
        prompt: 'Find what goes in each payload.',
        examples: [{
          id: 'enum-variant-shapes',
          label: 'Compare the three shapes',
          code: `${job}

function keep(_ state: JobState) -> JobState { state }

function current() -> JobState {
    keep(JobState::Queued);
    keep(JobState::Failed("offline"));
    keep(JobState::Retrying(attempt: 2, delay: 250))
}`,
          explanation: 'All three calls pass a `JobState`. Each variant sets the shape of the payload it carries.',
        }],
      },
      reference: { label: 'Enum declarations', path: 'syntax/enum' },
    },
    {
      id: 'expected-type',
      title: 'Leading-dot shorthand and context',
      index: 'Find the expected enum type or qualify the variant.',
      summary: 'A leading-dot variant such as `.Queued` needs an expected type. A return type, binding annotation, call argument, field, known thrown type, or contextual branch can supply it.',
      explanation: 'If the checker has no expected enum, qualify the variant with `JobState::` or annotate the binding.',
      probe: {
        title: 'Give the checker the enum name',
        prompt: 'Which expression supplies the type when the binding has no annotation?',
        examples: [
          {
            id: 'enum-context-qualified', label: 'Qualify the variant',
            code: `${job}

function current() -> JobState {
    let state = JobState::Queued;
    state
}`,
            explanation: 'The expression names the enum, so the binding can infer its type.',
          },
          {
            id: 'enum-context-lost', label: 'Use a bare leading dot',
            code: `${job}

function current() -> Unit {
    let state = .Queued;
}`,
            explanation: 'Give `state` a type annotation or use `JobState::Queued`.',
            diagnostics: ['nv::semantic::cannot_infer_variant'],
          },
        ],
      },
      reference: { label: 'Enum construction', path: 'syntax/enum#construction' },
    },
    {
      id: 'generic-variants',
      title: 'Generic variants and inference',
      index: 'Infer type arguments from payloads or supply them for empty cases.',
      summary: 'A generic enum can use its type parameters in its payloads. A qualified variant can infer those arguments from a payload, as in `Slot::Filled(7)`.',
      explanation: 'A unit variant has no payload to infer from. A concrete expected type such as `Slot<Int>` can supply the missing type argument.',
      probe: {
        title: 'Fill and empty a generic slot',
        prompt: 'Which occurrence of `Int` is inferred from the value?',
        examples: [{
          id: 'enum-generic-slot', label: 'Payload and annotation',
          code: `${slot}

function available() -> Slot<Int> {
    let value = Slot::Filled(7);
    value
}

function unavailable() -> Slot<Int> {
    let value: Slot<Int> = .Empty;
    value
}`,
          explanation: 'The number fixes the type of the first payload. The annotation supplies `Int` for the empty slot.',
        }],
      },
      reference: { label: 'Generics', path: 'syntax/generics' },
    },
  ],
};
