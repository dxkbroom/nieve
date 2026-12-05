import { requestFunction, textFunction, type Guide, type Walkthrough } from './model.ts';

function flowExample({
  id, setup, type, call, labeledCall, wrongStage, repairedStage, buildFlow, pipeFlow,
}: {
  id: string;
  setup: string;
  type: string;
  call: string;
  labeledCall: string;
  wrongStage: string;
  repairedStage: string;
  buildFlow: string[];
  pipeFlow: string[];
}): Walkthrough['probe'] {
  return {
    title: 'Build a callable or pass a value',
    prompt: 'Switch forms and follow the type from the first stage to the result.',
    examples: [
      {
        id: `${id}-build`, label: 'Compose with >>',
        code: `${setup}

function policy() -> Transform {
    ${repairedStage}
}`,
        explanation: 'Each side of `>>` is a callable. The result is the `Transform` value that a caller can apply later.',
        focus: `    ${repairedStage}`,
        flow: buildFlow,
      },
      {
        id: `${id}-pipe`, label: 'Pipe with |>',
        code: `${setup}

function process(_ input: ${type}) -> ${type} {
    input |> ${call} |> ${labeledCall}
}`,
        explanation: 'The first call receives the piped input in its first, positional slot. The second call uses `$$` to put the intermediate value in a labeled slot.',
        focus: `    input |> ${call} |> ${labeledCall}`,
        flow: pipeFlow,
      },
      {
        id: `${id}-bad-stage`, label: 'Pass a labeled stage directly',
        code: `${setup}

function policy() -> Transform {
    ${wrongStage}
}`,
        explanation: 'The next stage receives one positional argument. Use an adapter that accepts it and supplies the required label, or use a pipeline stage that names the slot with `$$`.',
        diagnostics: ['nv::semantic::composition_stage'],
        flow: buildFlow.slice(0, 1).concat('Labeled stage → needs an adapter'),
      },
    ],
  };
}

const partials = `function connect(host: String, port: Int = 443) -> Int {
    port
}`;

const factories = `struct MissingToken {}

function token(_ cached: Option<String>) -> String throws MissingToken {
    cached.or_throw(MissingToken())
}

function with_token(_ body: String, using token: String) -> String { body }

type Sender = function(_ body: String) -> String;`;

const stageDefaults = `${requestFunction}

function base(using route: String) -> Int { 250 }

function with_slack(_ timeout: Int, extra: Int = 50) -> Int {
    extend(timeout, by: extra)
}`;

const soften = `${requestFunction}

function soften(_ timeout: Int) -> Int { extend(timeout, by: 30) }`;

export const composition: Guide = {
  slug: 'composition',
  title: 'Function Composition',
  description: 'Build reusable callables with >> and $, and send values through stages with |> and $$.',
  walkthroughs: {
    requests: {
      summary: 'Add a timeout buffer and then enforce a cap. Build that policy once or pass a timeout through the stages directly.',
      explanation: 'The buffer stage wants a timeout and an extra amount. Binding the amount with `$` in the timeout slot leaves a callable that accepts one input. The cap’s `at:` label means a positional lambda adapter is needed for composition.',
      detail: 'In the value pipeline, the first stage can use insertion because `extend` starts with a positional slot. The cap stage uses `$$` because `at:` is labeled. In both forms, the intermediate type is `Int`.',
      probe: flowExample({
        id: 'request-flow',
        type: 'Int',
        setup: `${requestFunction}

type Transform = function(_ timeout: Int) -> Int;

function cap(at timeout: Int) -> Int {
    if less_than(500, timeout) { 500 } else { timeout }
}`,
        call: 'extend(by: 50)',
        labeledCall: 'cap(at: $$)',
        wrongStage: 'extend($, by: 50) >> cap',
        repairedStage: 'extend($, by: 50) >> { value -> cap(at: value) }',
        buildFlow: ['Bind extra → function(_ value: Int) → Int', 'Adapt cap(at:) → function(_ value: Int) → Int', 'Compose → Transform'],
        pipeFlow: ['input: Int → extend', 'extended timeout: Int → cap(at:)', 'capped timeout: Int'],
      }),
    },
    text: {
      summary: 'Qualify a label with its namespace, then turn it into a log line. Build a formatter or format one label directly.',
      explanation: 'Bind the namespace by putting `$` where the label will go. The second function expects a labeled argument, so an adapter accepts the first stage’s positional result and calls it by name.',
      detail: 'The pipeline uses the input as `qualify`’s first argument, then names `message:` explicitly using `$$`. The composition expression produces a formatter, with every stage joining a `String` result to a `String` input.',
      probe: flowExample({
        id: 'text-flow',
        type: 'String',
        setup: `${textFunction}

type Transform = function(_ label: String) -> String;

function log_line(message label: String) -> String {
    concat("event: ", label)
}`,
        call: 'qualify(with: "http.")',
        labeledCall: 'log_line(message: $$)',
        wrongStage: 'qualify($, with: "http.") >> log_line',
        repairedStage: 'qualify($, with: "http.") >> { label -> log_line(message: label) }',
        buildFlow: ['Bind prefix → function(_ value: String) → String', 'Adapt log_line(message:) → function(_ value: String) → String', 'Compose → Transform'],
        pipeFlow: ['input: String → qualify', 'qualified label: String → log_line(message:)', 'log line: String'],
      }),
    },
  },
  sections: [
    {
      id: 'partial-application',
      title: 'Partial application with $',
      index: 'Bind arguments and keep holes for a later call.',
      summary: 'Put `$` in an argument slot to specialize a call into a function value. Each hole is a distinct parameter of the derived callable.',
      explanation: 'The holes keep their parameter order, labels, types, and any defaults on those remaining parameters. A labeled hole stays labeled. To use the same incoming value twice, write a lambda and repeat its parameter, for example `{ add($0, $0) }`.',
      detail: 'A normal call still requires all nondefaulted arguments. A call with two holes produces a binary callable. A bare hole outside an argument produces `nv::semantic::partial_hole`.',
      probe: {
        title: 'Keep a label and a default',
        prompt: 'What can a caller still omit after the host has been bound?',
        examples: [
          {
            id: 'hole-default', label: 'Leave port open',
            code: `${partials}

function local() -> Int {
    let connect_local = connect(host: "localhost", port: $);
    connect_local()
}`,
            explanation: '`connect_local` keeps the default for `port:`. A caller can leave it out.',
            focus: '    let connect_local = connect(host: "localhost", port: $);',
          },
          {
            id: 'hole-label', label: 'Supply port later',
            code: `${partials}

function local() -> Int {
    let connect_local = connect(host: "localhost", port: $);
    connect_local(port: 8080)
}`,
            explanation: 'The remaining parameter keeps its `port:` label.',
            focus: '    connect_local(port: 8080)',
          },
          {
            id: 'two-holes', label: 'Keep two holes',
            code: `${partials}

function connect_to() -> Int {
    let connect_with = connect(host: $, port: $);
    connect_with(host: "localhost", port: 8080)
}`,
            explanation: 'Each occurrence of `$` leaves its own slot. The callable still accepts both arguments.',
          },
          {
            id: 'hole-outside-call', label: 'Use a bare hole',
            code: 'function local() -> Int { $ }',
            explanation: 'Put the hole in the argument list of the call you want to specialize.',
            diagnostics: ['nv::semantic::partial_hole'],
          },
        ],
      },
      reference: { label: 'Partial application', path: 'syntax/composition#partial-application' },
    },
    {
      id: 'composition-stages',
      title: 'Callable chains with >>',
      index: 'Follow the first signature, stage compatibility, and final result.',
      summary: '`first >> next` produces a callable. It keeps the first stage’s parameters, including labels, and the final stage’s result type. More stages associate from the left.',
      explanation: 'Each later stage must accept the preceding result in its first, positional slot. Further slots are allowed when the callable value preserves their defaults, as partial application does for a defaulted hole. A bare function name taken as a value drops its declaration defaults. If the stage expects a label, takes another required argument, or needs a different input type, use an adapter or bind the missing arguments.',
      detail: 'The expected result signature can supply context for a lambda adapter on the right. For an adapter in a binding with no expected result, annotate the binding or use a named function. Both sides of `>>` must resolve to callables.',
      probe: {
        title: 'Keep the first label and the final result',
        prompt: 'Can the right-hand stage take an additional parameter?',
        examples: [
          {
            id: 'stage-default', label: 'Preserve a default with $',
            code: `${stageDefaults}

function policy() -> function(using route: String) -> Int {
    base >> with_slack($, extra: $)
}`,
            explanation: '`with_slack` accepts the previous result and defaults its second slot. The composed policy keeps `using:` from `base`.',
            focus: '    base >> with_slack($, extra: $)',
          },
          {
            id: 'stage-required', label: 'Use a bare function value',
            code: `${stageDefaults}

function policy() -> function(using route: String) -> Int {
    base >> with_slack
}`,
            explanation: 'The bare function value has two required arguments. The preceding stage supplies only the timeout. Bind the second slot with `with_slack($, extra: 50)` or write an adapter.',
            diagnostics: ['nv::semantic::composition_stage'],
          },
          {
            id: 'stage-final-result', label: 'Change the result type',
            code: `${stageDefaults}

function has_timeout(_ timeout: Int) -> Bool {
    less_than(0, timeout)
}

function policy() -> function(using route: String) -> Bool {
    base >> with_slack($, extra: 50) >> has_timeout
}`,
            explanation: 'The intermediate stages pass an `Int`. The callable still takes `using:` and now returns `Bool`.',
            focus: '    base >> with_slack($, extra: 50) >> has_timeout',
          },
        ],
      },
      reference: { label: 'Composition', path: 'syntax/composition#composition' },
    },
    {
      id: 'pipeline-insertion',
      title: 'Value pipelines with |>',
      index: 'Use implicit insertion with bare names and calls.',
      summary: '`|>` threads a value through its stages. A bare callable name or a call without `$$` receives the current value as the first argument.',
      explanation: 'The first slot must be positional. The checker reports `nv::semantic::pipeline_insertion` for a labeled slot. Use `$$` to place the input by name or in a different position.',
      detail: 'Bare stage names and ordinary stage calls use lexical or qualified lookup. Use a receiver expression such as `$$.method()` for method lookup. A stage without `$$` also needs a form that accepts the automatic insertion.',
      probe: {
        title: 'Trace an inserted argument',
        prompt: 'Which slot gets the value on the left of the pipe?',
        examples: [
          {
            id: 'pipeline-bare-call', label: 'Name and call stages',
            code: `${requestFunction}

function buffered(_ timeout: Int) -> Int {
    timeout |> extend(by: 50)
}

function process(_ timeout: Int) -> Int {
    timeout |> buffered |> extend(by: 20)
}`,
            explanation: 'Both `buffered` and the written call accept a positional first argument.',
            focus: '    timeout |> buffered |> extend(by: 20)',
          },
          {
            id: 'pipeline-labeled-first', label: 'Try a labeled slot',
            code: `function clamp(at timeout: Int) -> Int { timeout }

function process(_ timeout: Int) -> Int {
    timeout |> clamp
}`,
            explanation: '`clamp` needs the `at:` label. Write `clamp(at: $$)` to pass the stage input there.',
            diagnostics: ['nv::semantic::pipeline_insertion'],
          },
          {
            id: 'pipeline-unusable-stage', label: 'Try a literal stage',
            code: 'function process(_ timeout: Int) -> Int { timeout |> 250 }',
            explanation: 'The literal has nowhere to receive the inserted argument. Use a callable or an expression that explicitly reads `$$`.',
            diagnostics: ['nv::semantic::pipeline_stage'],
          },
        ],
      },
      reference: { label: 'Pipelines', path: 'syntax/pipeline' },
    },
    {
      id: 'pipeline-topic',
      title: 'Explicit pipeline input with $$',
      index: 'Choose where a stage receives the current value.',
      summary: '`$$` is the value from the preceding stage. Use it for a labeled slot, a nested argument, or an expression such as `$$.field` or `$$.method()`. A stage with its own explicit topic use skips automatic insertion.',
      explanation: 'A pipeline input is evaluated once. Repeating `$$` reads that same value. For example, `input |> compare($$, $$)` passes the input twice.',
      detail: 'A nested pipeline binds its own topic. A lambda inside a call stage has its own parameters and does not inherit the outer topic. Bind a local before constructing the lambda when it needs the surrounding value.',
      probe: {
        title: 'Place the input explicitly',
        prompt: 'Follow the receiver, field, and next argument.',
        examples: [
          {
            id: 'topic-receiver', label: 'Read a method and field',
            code: `struct Request { timeout: Int }

impl Request {
    function buffered(self) -> Request {
        Request(timeout: add(self.timeout, 50))
    }
}

function deadline(_ input: Request) -> Int {
    input |> $$.buffered() |> $$.timeout
}`,
            explanation: 'The first topic is the original request. The second topic is the request produced by `buffered()`.',
            focus: '    input |> $$.buffered() |> $$.timeout',
          },
          {
            id: 'topic-repeated', label: 'Use the value twice',
            code: `function configured() -> Int { 250 }

function doubled() -> Int {
    configured() |> add($$, $$)
}`,
            explanation: 'The first expression supplies one value. The two topic occurrences each refer to it.',
            focus: '    configured() |> add($$, $$)',
          },
          {
            id: 'topic-nested-pipe', label: 'Nest a pipeline',
            code: `function process(_ timeout: Int) -> Int {
    timeout |> add($$, { 50 |> add($$, 20) })
}`,
            explanation: 'The outer topic is `timeout`. The nested pipeline has its own input, `50`.',
            focus: '    timeout |> add($$, { 50 |> add($$, 20) })',
          },
          {
            id: 'topic-lambda', label: 'Try it in a lambda',
            code: `function apply(_ input: Int, _ action: function(_ value: Int) -> Int) -> Int {
    action(input)
}

function process(_ timeout: Int) -> Int {
    timeout |> apply { $$ }
}`,
            explanation: 'The lambda has a parameter of its own. Use `$0` to read the argument supplied by `apply`.',
            diagnostics: ['nv::semantic::pipeline_topic'],
          },
        ],
      },
      reference: { label: 'Pipeline topic and insertion', path: 'syntax/pipeline' },
    },
    {
      id: 'grouping',
      title: 'Connect a pipeline and a callable chain',
      index: 'Name the intermediate callable or group one chain in a block.',
      summary: '`>>` and `|>` share a chaining layer and use separate chains. Build a callable in a binding and pass a value through it, or group a chain inside a block.',
      explanation: 'A pipeline can produce a function value, such as the result of a factory. A composition expression can also be grouped so you can name the resulting callable and invoke it with the pipeline topic.',
      probe: {
        title: 'Group the chains',
        prompt: 'Where is the new callable built, and where does it receive an input?',
        examples: [
          {
            id: 'chain-binding', label: 'Name the callable',
            code: `${soften}

function process(_ timeout: Int) -> Int {
    let policy = extend($, by: 50) >> soften;
    timeout |> policy
}`,
            explanation: '`policy` names the callable built by `>>`. The next line supplies its input through `|>`.',
            focus: '    timeout |> policy',
          },
          {
            id: 'chain-block', label: 'Group in a block',
            code: `${soften}

function process(_ timeout: Int) -> Int {
    timeout |> {
        let policy = extend($, by: 50) >> soften;
        policy($$)
    }
}`,
            explanation: 'The block uses its stage’s input explicitly. Its inner binding uses a separate composition chain.',
            focus: '        policy($$)',
          },
          {
            id: 'chain-factory', label: 'Pipe into a factory',
            code: `${soften}

type Policy = function(_ timeout: Int) -> Int;

function buffered(_ extra: Int) -> Policy { extend($, by: extra) }

function policy() -> Policy {
    { 50 |> buffered } >> soften
}`,
            explanation: 'Inside the block, the pipeline gives `buffered` its configuration. Outside the block, `>>` takes the resulting callable as its first stage.',
            focus: '    { 50 |> buffered } >> soften',
          },
          {
            id: 'chain-mixed', label: 'Mix the operators directly',
            code: `${soften}

function process(_ timeout: Int) -> Int {
    timeout |> soften >> soften
}`,
            explanation: 'The syntax requires separate chains. Use a block or a binding to give each operator its own operands.',
            diagnostics: ['nv::syntax::unexpected_input'],
          },
        ],
      },
      reference: { label: 'Composition and pipeline grouping', path: 'syntax/composition#composition' },
    },
    {
      id: 'construction-and-effects',
      title: 'Construction, invocation, and effects',
      index: 'Track when arguments, factories, and callable errors matter.',
      summary: 'Bound arguments and stage factories belong to construction. Errors the callable itself can throw belong to its later invocation. Composed stages contribute a union of their thrown types.',
      explanation: 'In `send($, token: load_token())`, `load_token()` is part of building the callable. Inside a lambda body, the same call is deferred to invocation. A factory used as a stage is an ordinary call whose result supplies the stage.',
      detail: 'The first stage’s parameter list, the last stage’s return type, and the combined effects determine the derived signature. Hover and inlay hints can show the inferred callable type on a binding.',
      probe: {
        title: 'Find the phase that owns the error',
        prompt: 'Does the token error belong to the factory or the callable it returns?',
        examples: [
          {
            id: 'construction-effect', label: 'Bind now',
            code: `${factories}

function build(_ cached: Option<String>) -> Sender throws MissingToken {
    with_token($, using: token(cached))
}`,
            explanation: '`token(cached)` is part of the bound argument expression. The factory’s `throws` accounts for it.',
            focus: '    with_token($, using: token(cached))',
          },
          {
            id: 'composed-effects', label: 'Combine two errors',
            code: `struct MissingTimeout {}
struct InvalidTimeout {}

function read(_ value: Int) -> Int throws MissingTimeout {
    if less_than(value, 1) { throw(MissingTimeout()) } else { value }
}

function validate(_ timeout: Int) -> Int throws InvalidTimeout {
    if less_than(timeout, 0) { throw(InvalidTimeout()) } else { timeout }
}

type TimeoutErrors = MissingTimeout | InvalidTimeout;
type Policy = function(_ value: Int) -> Int throws TimeoutErrors;

function policy() -> Policy {
    read >> validate
}`,
            explanation: 'The derived callable can propagate either error. Constructing it only assembles the two stages.',
            focus: '    read >> validate',
          },
          {
            id: 'composition-factory', label: 'Call a stage factory',
            code: `${requestFunction}

type Policy = function(_ timeout: Int) -> Int;

function buffered(_ extra: Int) -> Policy {
    extend($, by: extra)
}

function soften(_ timeout: Int) -> Int { extend(timeout, by: 30) }

function policy() -> Policy {
    buffered(50) >> soften
}`,
            explanation: '`buffered(50)` produces the first callable during construction. It would be a stage even if its construction had effects.',
            focus: '    buffered(50) >> soften',
          },
        ],
      },
      reference: { label: 'Typed errors', path: 'syntax/errors' },
    },
  ],
};
