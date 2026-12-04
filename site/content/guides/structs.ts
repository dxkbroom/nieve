import type { Guide } from './model.ts';

const retry = `struct RetryPolicy {
    let attempts: Int = 3,
    var delay: Int = 100,
}`;

const upload = `struct UploadChunk {
    offset: Int,
    length: Int,

    init(start: Int, end: Int) {
        Self { offset: start, length: subtract(end, start) }
    }
}`;

export const structs: Guide = {
  slug: 'structs-and-methods',
  title: 'Structs and Methods',
  description: 'Build named records, control construction, and give values their own methods.',
  walkthroughs: {
    requests: {
      summary: 'Keep retry settings together in a record and supply just the fields a caller wants to change.',
      explanation: '`attempts` has a default of `3`. The call overrides `delay:` and uses the default for `attempts:`.',
      detail: 'A declaration with no custom initializer supplies a memberwise initializer. Its argument labels come from the field names.',
      probe: {
        title: 'Build a retry policy',
        prompt: 'Which field comes from the caller and which comes from the declaration?',
        examples: [
          {
            id: 'struct-retry-defaults',
            label: 'Override the delay',
            code: `${retry}

function network_policy() -> RetryPolicy {
    RetryPolicy(delay: 250)
}`,
            explanation: 'The caller supplies `delay:`. The declaration supplies the other field.',
            focus: '    RetryPolicy(delay: 250)',
          },
          {
            id: 'struct-retry-read',
            label: 'Read the policy',
            code: `${retry}

function attempts(_ policy: RetryPolicy) -> Int {
    policy.attempts
}`,
            explanation: 'Dot syntax reads the stored field. The type of `policy` tells the checker where to look.',
          },
        ],
      },
    },
    text: {
      summary: 'Group a log label and its namespace, then put rendering in an inherent method.',
      explanation: 'The initializer gathers the two strings. The method receives the record as `self` and can read both fields.',
      detail: 'The `impl LogLabel` block is separate from the stored fields. The call `label.render()` supplies the same receiver as `LogLabel::render(label)`.',
      probe: {
        title: 'Render a namespaced label',
        prompt: 'How does the record reach the method?',
        examples: [
          {
            id: 'struct-label-render',
            label: 'Receiver call',
            code: `#![scope::import(nv::op, members: [concat])]

struct LogLabel {
    namespace: String = "http.",
    name: String,
}

impl LogLabel {
    function render(self) -> String { concat(self.namespace, self.name) }
}

function format() -> String {
    let label = LogLabel(name: "timeout");
    label.render()
}`,
            explanation: '`label` supplies `self`. The method reads the namespace that construction stored.',
            focus: '    label.render()',
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'stored-fields',
      title: 'Stored fields and writable places',
      index: 'Read fields and see what makes a field assignment legal.',
      summary: 'A bare field or a `let` field stays fixed after construction. A `var` field can change through a writable place such as a local `var`.',
      explanation: 'The checker looks at both the field and the expression holding the record. Declaring a field `var` allows assignment through a writable binding.',
      probe: {
        title: 'Adjust a policy in place',
        prompt: 'Can this binding be used to update the delay?',
        examples: [
          {
            id: 'struct-write-var',
            label: 'Use a writable binding',
            code: `${retry}

function adjusted() -> Int {
    var policy = RetryPolicy();
    policy.delay = 200;
    policy.delay
}`,
            explanation: 'Both the binding and the field allow assignment.',
            focus: '    policy.delay = 200;',
          },
          {
            id: 'struct-write-let',
            label: 'Use a fixed binding',
            code: `${retry}

function adjusted() -> Int {
    let policy = RetryPolicy();
    policy.delay = 200;
    policy.delay
}`,
            explanation: 'Assign through a local `var` to update a mutable field.',
            diagnostics: ['nv::semantic::immutable_assignment'],
          },
        ],
      },
      reference: { label: 'Struct declarations', path: 'syntax/struct' },
    },
    {
      id: 'memberwise',
      title: 'Memberwise construction and defaults',
      index: 'Fill required slots by name and omit fields with defaults.',
      summary: 'A struct without a custom `init` can be called with labeled field arguments. A field with `= expression` can be omitted or overridden.',
      explanation: 'Field defaults belong to the declaration scope. The construction order is the supplied arguments first, then defaults in field order.',
      probe: {
        title: 'Specify the required field',
        prompt: 'Which fields can this call leave out?',
        examples: [
          {
            id: 'struct-memberwise',
            label: 'Supply the field',
            code: `struct Label { namespace: String = "http.", name: String }

function label() -> Label { Label(name: "deadline") }`,
            explanation: '`name:` is required. `namespace:` has a fallback.',
          },
          {
            id: 'struct-missing-required',
            label: 'Omit the field',
            code: `struct Label { namespace: String = "http.", name: String }

function label() -> Label { Label() }`,
            explanation: 'Supply a value for `name:` to complete the record.',
            diagnostics: ['nv::semantic::missing_field'],
          },
        ],
      },
    },
    {
      id: 'initializers',
      title: 'Custom initializers and delegation',
      index: 'Choose a public call shape and finish construction with Self.',
      summary: 'Declaring `init` replaces the generated memberwise initializer. `Self { ... }` fills the stored fields. `Self(...)` calls another initializer on the type.',
      explanation: 'Keep the derived fields in one initializer, and have other call shapes delegate to it. Every field without a default needs a value in a `Self { ... }` construction.',
      detail: 'Declare `pub struct` and import it with `types:` in another module. Mark custom initializers `pub` when callers in other modules should be able to use them.',
      probe: {
        title: 'Separate the call shape from the record shape',
        prompt: 'Can a caller still pass the stored field names after you add `init`?',
        examples: [
          {
            id: 'struct-custom-init',
            label: 'Use the initializer',
            code: `${upload}

function first_chunk() -> UploadChunk { UploadChunk(start: 0, end: 16) }`,
            explanation: '`start:` and `end:` are the labels on the initializer. It derives `length` before constructing the value.',
          },
          {
            id: 'struct-replaced-memberwise',
            label: 'Call by field names',
            code: `${upload}

function first_chunk() -> UploadChunk { UploadChunk(offset: 0, length: 16) }`,
            explanation: 'The call needs to match a declared initializer once the struct has one.',
            diagnostics: ['nv::semantic::argument_label', 'nv::semantic::argument_label'],
          },
          {
            id: 'struct-init-delegation',
            label: 'Add a delegating initializer',
            code: `${upload.replace('    init(start:', '    init(length: Int) { Self(start: 0, end: length) }\n\n    init(start:')}

function first_chunk() -> UploadChunk { UploadChunk(length: 16) }`,
            explanation: '`Self(start: 0, end: length)` calls the other initializer. That initializer still fills all fields.',
            focus: '    init(length: Int) { Self(start: 0, end: length) }',
          },
        ],
      },
      reference: { label: 'Custom initialization', path: 'syntax/struct#custom-initialization' },
    },
    {
      id: 'methods',
      title: 'Inherent methods and associated functions',
      index: 'Distinguish receiver calls from qualified calls and factories.',
      summary: '`impl Type { ... }` declares inherent members. A method starts with bare `self`. A function in the block without `self` is an associated function.',
      explanation: '`value.method(args)` supplies the receiver automatically. `Type::method(value, args)` spells it out. Use `Type::new(...)` for an associated function.',
      detail: 'The type’s package owns its inherent implementations. Dot lookup finds inherent methods on that type. Shared verbs with independently contributed implementations use operations.',
      probe: {
        title: 'Read a record through its own API',
        prompt: 'Which call supplies a receiver explicitly?',
        examples: [{
          id: 'struct-associated-function',
          label: 'Associated and receiver calls',
          code: `struct Retry { delay: Int }

impl Retry {
    function standard() -> Retry { Retry(delay: 100) }
    function extended(self, by extra: Int) -> Int { add(self.delay, extra) }
}

function next_wait() -> Int {
    let policy = Retry::standard();
    policy.extended(by: 10);
    Retry::extended(policy, by: 20)
}`,
          explanation: '`standard` needs no receiver. The two forms of `extended` supply the same `self` slot.',
          focus: '    Retry::extended(policy, by: 20)',
        }],
      },
      reference: { label: 'Inherent methods', path: 'syntax/methods' },
    },
  ],
};
