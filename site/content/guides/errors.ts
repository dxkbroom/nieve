import type { Guide } from './model.ts';

const missingPort = `struct MissingPort {}

function require_port(_ port: Option<Int>) -> Int throws MissingPort {
    port.or_throw(MissingPort())
}`;

const missingLabel = `struct MissingLabel {}

function require_label(_ label: Option<String>) -> String throws MissingLabel {
    label.or_throw(MissingLabel())
}`;

const validation = `struct InvalidPort { value: Int }

function validate_port(_ port: Int) -> Int throws InvalidPort {
    if less_than(port, 1) { throw(InvalidPort(value: port)) } else { port }
}`;

export const errors: Guide = {
  slug: 'errors-and-outcomes',
  title: 'Errors and Outcomes',
  description: 'Handle missing values, declare typed errors, and turn thrown errors into result values.',
  walkthroughs: {
    requests: {
      summary: 'Decide what a missing port means to each caller. Supply a default, let an error escape, or return a result that carries the error.',
      explanation: '`Option<Int>` describes whether configuration supplied a port. The same input can lead to different contracts at different boundaries.',
      detail: 'Only the second contract lets `MissingPort` escape as a typed effect. The last contract declares it in the return type.',
      probe: {
        title: 'Choose a contract for a missing port',
        prompt: 'Where does the possibility of failure appear in each signature?',
        examples: [
          {
            id: 'outcome-port-fallback', label: 'Use a default',
            code: `function configured(_ port: Option<Int>) -> Int {
    port.unwrap_or(443)
}`,
            explanation: 'The contract returns an `Int`. The fallback supplies a value for `.None`.',
            flow: ['Option<Int>', 'unwrap_or(443)', 'Int'],
          },
          {
            id: 'outcome-port-required', label: 'Propagate the error',
            code: `${missingPort}

function configured(_ port: Option<Int>) -> Int throws MissingPort {
    require_port(port)
}`,
            explanation: 'A value comes back as an `Int`. A missing value can escape as a `MissingPort` error.',
            flow: ['Option<Int>', 'require_port', 'Int throws MissingPort'],
          },
          {
            id: 'outcome-port-result', label: 'Return a Result',
            code: `${missingPort}

function configured(_ port: Option<Int>) -> Result<Int, MissingPort> {
    try { require_port(port) }
}`,
            explanation: '`try` takes the deferred action and puts its error in the result type.',
            flow: ['Option<Int>', 'try { require_port(port) }', 'Result<Int, MissingPort>'],
          },
        ],
      },
    },
    text: {
      summary: 'Choose how a formatting boundary should handle a missing label.',
      explanation: 'A display might need a fallback label. A caller that requires a label can propagate a typed error. A boundary that hands the decision to another caller can return a result.',
      detail: 'The expected return type of the last example exposes the error arm as `MissingLabel`. The action inside the braces is checked as deferred.',
      probe: {
        title: 'Choose a contract for a missing label',
        prompt: 'Which version can hand the failure to the caller as a value?',
        examples: [
          {
            id: 'outcome-label-fallback', label: 'Use a default',
            code: `function display(_ label: Option<String>) -> String {
    label.unwrap_or("unknown")
}`,
            explanation: 'The fallback handles the absent label at this boundary.',
            flow: ['Option<String>', 'unwrap_or("unknown")', 'String'],
          },
          {
            id: 'outcome-label-required', label: 'Propagate the error',
            code: `${missingLabel}

function display(_ label: Option<String>) -> String throws MissingLabel {
    require_label(label)
}`,
            explanation: '`MissingLabel` is part of the function’s thrown set.',
            flow: ['Option<String>', 'require_label', 'String throws MissingLabel'],
          },
          {
            id: 'outcome-label-result', label: 'Return a Result',
            code: `${missingLabel}

function display(_ label: Option<String>) -> Result<String, MissingLabel> {
    try(require_label(label))
}`,
            explanation: 'The special `try` form defers the call and puts its error in the result.',
            flow: ['Option<String>', 'try(require_label(label))', 'Result<String, MissingLabel>'],
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'throw-and-never',
      title: 'Throw an error and end a path',
      index: 'See why a throwing branch can sit beside a returning branch.',
      summary: '`throw(error)` is a call with type `Never`. A path that diverges this way can sit where the surrounding expression expects a value.',
      explanation: 'In the example, one branch produces an `Int`. The other ends with an `InvalidPort` error, so it needs no integer result.',
      probe: {
        title: 'Read the two branches',
        prompt: 'Which branch determines the result type of the `if`?',
        examples: [{
          id: 'outcome-never-branch', label: 'Return or throw',
          code: validation,
          explanation: 'The successful branch supplies the integer. The throwing branch contributes the typed effect.',
        }],
      },
      reference: { label: 'Errors and outcomes', path: 'syntax/errors' },
    },
    {
      id: 'throws-sets',
      title: 'Inferred and declared thrown sets',
      index: 'Infer errors, allow a union, or forbid escaping errors.',
      summary: 'Omit `throws` to infer the escaping types. A declared `throws` clause permits a type or a union as a ceiling. `throws Never` requires an empty escaping set.',
      explanation: 'A body can throw fewer types than the clause permits. A call can add its callee’s error types to the caller’s inferred set.',
      detail: 'Constant and default expressions must be nonthrowing. For a function value, its expected function type describes the allowed errors when the value is invoked.',
      probe: {
        title: 'Change the caller’s ceiling',
        prompt: 'What happens to the same call when the signature requires an empty thrown set?',
        examples: [
          {
            id: 'outcome-throws-inferred', label: 'Infer the error',
            code: `${validation}

function configured(_ port: Int) -> Int {
    validate_port(port)
}`,
            explanation: 'The checker infers `InvalidPort` from the call.',
          },
          {
            id: 'outcome-throws-union', label: 'Allow two error types',
            code: `${validation}

struct MissingPort {}

function configured(_ port: Option<Int>) -> Int throws InvalidPort | MissingPort {
    validate_port(port.or_throw(MissingPort()))
}`,
            explanation: 'One operation can throw for an absent value and the other for an invalid value. The union permits both.',
          },
          {
            id: 'outcome-throws-never', label: 'Require no escaping errors',
            code: `${validation}

function configured(_ port: Int) -> Int throws Never {
    validate_port(port)
}`,
            explanation: '`validate_port` can throw `InvalidPort`. Either let that type escape or handle it before returning.',
            diagnostics: ['nv::semantic::escaping_error'],
          },
        ],
      },
      reference: { label: 'Declared throws', path: 'syntax/function#function-types' },
    },
    {
      id: 'options-and-results',
      title: 'Work with Option and Result values',
      index: 'Inspect, default, transform, and convert stored outcomes.',
      summary: '`Option<T>` has `.Some(value)` and `.None`. `Result<T, E>` has `.Ok(value)` and `.Err(error)`.',
      explanation: '`is_some` and `is_none` inspect an option. Both types have `unwrap_or` and `map`. Use `map_err` to transform a result’s error payload.',
      detail: '`Option.or_throw(error)` supplies the error for the missing case. `Result.or_throw()` uses the error already stored in the result.',
      probe: {
        title: 'Transform or propagate a result',
        prompt: 'Which version changes the success type and which one lets the error escape?',
        examples: [
          {
            id: 'outcome-result-map', label: 'Map the success value',
            code: `struct MissingPort {}

function label(_ port: Int) -> String {
    if less_than(port, 1024) { "system" } else { "user" }
}

function classified(_ value: Result<Int, MissingPort>) -> Result<String, MissingPort> {
    value.map(label)
}`,
            explanation: '`map` changes the success payload from `Int` to `String`. The error type stays `MissingPort`.',
          },
          {
            id: 'outcome-result-map-err', label: 'Map the error value',
            code: `struct MissingPort {}
struct LoadFailed { reason: String }

function translate(_ error: MissingPort) -> LoadFailed {
    LoadFailed(reason: "port is missing")
}

function reported(_ value: Result<Int, MissingPort>) -> Result<Int, LoadFailed> {
    value.map_err(translate)
}`,
            explanation: '`map_err` changes the error type while preserving the integer success type.',
          },
          {
            id: 'outcome-result-throw', label: 'Propagate the stored error',
            code: `struct MissingPort {}

function require(_ value: Result<Int, MissingPort>) -> Int throws MissingPort {
    value.or_throw()
}`,
            explanation: 'The error that was in the result becomes a typed effect of the caller.',
          },
        ],
      },
      reference: { label: 'Option, Result, and Report', path: 'syntax/errors#option-result-and-report' },
    },
    {
      id: 'try-and-reports',
      title: 'Capture errors with try and try_report',
      index: 'Choose a plain error value or a report with context.',
      summary: '`try` turns a deferred action into `Result<T, E>`. `try_report` wraps the error in `Report<E>` inside the result.',
      explanation: 'Both forms accept a call expression or a trailing block. A report provides `attach` for a string, `attach_opaque` for a typed attachment, and `change_context` to give it a new error context.',
      probe: {
        title: 'Choose the error arm crossing a boundary',
        prompt: 'Compare the declared return types.',
        examples: [
          {
            id: 'outcome-capture-plain', label: 'Collect the error',
            code: `${validation}

function checked(_ port: Int) -> Result<Int, InvalidPort> {
    try(validate_port(port))
}`,
            explanation: 'The result carries the original `InvalidPort` value on its error side.',
          },
          {
            id: 'outcome-capture-report', label: 'Collect a report',
            code: `${validation}

struct StartupFailed {}

function checked(_ port: Int) -> Result<Int, Report<InvalidPort>> {
    try_report { validate_port(port) }
}

function startup(_ report: Report<InvalidPort>) -> Report<StartupFailed> {
    report.attach("loading configuration").change_context(StartupFailed())
}`,
            explanation: 'The error side is a `Report<InvalidPort>`. The next boundary can attach detail and change its context.',
          },
        ],
      },
      reference: { label: 'try and try_report', path: 'syntax/errors#try-and-try_report' },
    },
  ],
};
