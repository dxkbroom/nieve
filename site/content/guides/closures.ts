import { requestFunction, textFunction, type Guide } from './model.ts';

const unary = 'type Policy = function(_ value: Int) -> Int;';
const receiver = `struct Request { timeout: Int }

impl Request {
    function transform(self, _ policy: function(_ value: Int) -> Int) -> Int {
        policy(self.timeout)
    }
}`;

const throwingClosure = `struct MissingTimeout {}
type Policy = function(_ timeout: Int) -> Int throws MissingTimeout;`;

export const closures: Guide = {
  slug: 'closures',
  title: 'Closures',
  description: 'Write anonymous function values, capture a setting, and learn where the checker gets their types.',
  walkthroughs: {
    requests: {
      summary: 'Make a timeout policy once by capturing the extra time to give each request.',
      explanation: 'A closure is a function value that can use names from the place where it was written. When the closure is later called with a timeout, it also has access to the `extra` parameter of its enclosing function.',
      detail: 'The `Policy` result type of `with_buffer` gives the closure its expected signature. `timeout` is a parameter of the closure. `extra` is resolved in the surrounding lexical scope.',
      probe: {
        title: 'Follow the two inputs',
        prompt: 'Which value comes from creating the policy and which comes from calling it?',
        examples: [
          {
            id: 'request-capture', label: 'Named parameter',
            code: `${requestFunction}

${unary}

function with_buffer(_ extra: Int) -> Policy {
    { timeout -> extend(timeout, by: extra) }
}

function request_timeout() -> Int {
    let policy = with_buffer(50);
    policy(250)
}`,
            explanation: '`with_buffer(50)` supplies the captured `extra`. `policy(250)` supplies the lambda parameter.',
            focus: '    { timeout -> extend(timeout, by: extra) }',
            flow: ['with_buffer(50) → extra', 'policy(250) → timeout', 'extend(timeout, by: extra) → Int'],
          },
          {
            id: 'request-capture-short', label: 'Implicit parameter',
            code: `${requestFunction}

${unary}

function with_buffer(_ extra: Int) -> Policy {
    { extend($0, by: extra) }
}

function request_timeout() -> Int {
    let policy = with_buffer(50);
    policy(250)
}`,
            explanation: '`$0` means the timeout this closure receives. `extra` still names the enclosing function’s parameter.',
            focus: '    { extend($0, by: extra) }',
            flow: ['with_buffer(50) → extra', 'policy(250) → $0', 'extend($0, by: extra) → Int'],
          },
        ],
      },
    },
    text: {
      summary: 'Create a formatter that remembers the log namespace when you call it with different labels.',
      explanation: 'The closure receives each label as an argument. The namespace is already in scope when the closure is written, so the closure can use it directly.',
      detail: 'The formatter is returned from `in_namespace` as a function value. The checker uses the declared `Formatter` result to type the lambda, and resolves `prefix` in the enclosing function.',
      probe: {
        title: 'Follow the two inputs',
        prompt: 'Which string belongs to the formatter and which string belongs to an individual call?',
        examples: [
          {
            id: 'text-capture', label: 'Named parameter',
            code: `${textFunction}

type Formatter = function(_ label: String) -> String;

function in_namespace(_ prefix: String) -> Formatter {
    { label -> qualify(label, with: prefix) }
}

function log_label() -> String {
    let format = in_namespace("http.");
    format("timeout")
}`,
            explanation: '`in_namespace("http.")` supplies the captured prefix. `format("timeout")` supplies the label for this call.',
            focus: '    { label -> qualify(label, with: prefix) }',
            flow: ['in_namespace("http.") → prefix', 'format("timeout") → label', 'qualify(label, with: prefix) → String'],
          },
          {
            id: 'text-capture-short', label: 'Implicit parameter',
            code: `${textFunction}

type Formatter = function(_ label: String) -> String;

function in_namespace(_ prefix: String) -> Formatter {
    { qualify($0, with: prefix) }
}

function log_label() -> String {
    let format = in_namespace("http.");
    format("timeout")
}`,
            explanation: '`$0` is the label for this call. `prefix` still comes from the surrounding function.',
            focus: '    { qualify($0, with: prefix) }',
            flow: ['in_namespace("http.") → prefix', 'format("timeout") → $0', 'qualify($0, with: prefix) → String'],
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'capture',
      title: 'Lexical capture',
      index: 'Find the declaration a closure reads.',
      summary: 'A lambda can read bindings in its enclosing lexical scope. It can be passed to another function or returned as a value while referring to those bindings.',
      explanation: 'In the walkthrough, the policy’s input comes from the later call and the buffer or prefix comes from the scope that created it. In a nested closure, a named outer parameter can be visible alongside the inner closure’s own implicit parameters.',
      detail: 'A pipeline topic has its own scope. Inside a nested lambda, use a lexical binding to carry an outer value, and reserve `$0` for the new lambda’s first parameter.',
      probe: {
        title: 'Read an outer name from an inner lambda',
        prompt: 'Find the declaration of each input to `add`.',
        examples: [{
          id: 'nested-capture', label: 'Capture the outer parameter',
          code: `type Policy = function(_ value: Int) -> Int;

function apply(_ action: Policy, _ value: Int) -> Int {
    action(value)
}

function request_timeout() -> Int {
    apply({ base -> apply({ add(base, $0) }, 50) }, 250)
}`,
          explanation: '`base` is bound by the outer lambda. `$0` belongs to the inner lambda and gets its input from the inner `apply` call.',
          focus: '    apply({ base -> apply({ add(base, $0) }, 50) }, 250)',
        }],
      },
      reference: { label: 'Lambdas', path: 'syntax/lambda' },
    },
    {
      id: 'expected-type',
      title: 'Expected function type',
      index: 'See where parameter and result types come from.',
      summary: 'A lambda needs an expected `function(...) -> ...` type. A typed binding, the result of a function, or a function-typed argument can provide it.',
      explanation: 'The checker assigns the parameter types from that signature and checks the body against its result type. A standalone lambda with a header or numbered parameters produces `nv::semantic::untyped_lambda` when it lacks that context. Plain braces without either form can be an ordinary expression block.',
      detail: 'An explicit parameter header can contain parameter types and labels syntactically. The current checker takes the lambda’s signature from the expected function type, including the argument labels at its call site. Header annotations alone give a standalone lambda no expected type.',
      probe: {
        title: 'Give a closure its signature',
        prompt: 'Try removing the expected type or changing the final expression.',
        examples: [
          {
            id: 'lambda-context', label: 'Typed binding',
            code: `${unary}

function request_timeout() -> Int {
    let policy: Policy = { value -> add(value, 50) };
    policy(250)
}`,
            explanation: '`Policy` supplies the `Int` input and result.',
            focus: '    let policy: Policy = { value -> add(value, 50) };',
          },
          {
            id: 'lambda-untyped', label: 'Remove the type',
            code: `function request_timeout() -> Unit {
    let policy = { value -> add(value, 50) };
}`,
            explanation: 'Give the binding an annotation, or put the lambda in an argument or result position with a function type.',
            diagnostics: ['nv::semantic::untyped_lambda'],
          },
          {
            id: 'lambda-wrong-result', label: 'Change the result',
            code: `${unary}

function policy() -> Policy {
    { value -> "timeout" }
}`,
            explanation: 'The function type requires `Int`. The body supplies a `String`.',
            diagnostics: ['nv::semantic::return_type'],
          },
          {
            id: 'lambda-header-context', label: 'Compare header and type',
            code: `type Policy = function(at value: Int) -> Int;

function policy() -> Policy {
    { using timeout: String -> add(timeout, 1) }
}

function request_timeout() -> Int {
    let apply = policy();
    apply(at: 250)
}`,
            explanation: 'This passes today. The annotation in the lambda header says `String`, but the checker types `timeout` as `Int` from `Policy`. The call uses `at:` from the same expected signature.',
            focus: '    { using timeout: String -> add(timeout, 1) }',
          },
        ],
      },
      reference: { label: 'Function types', path: 'syntax/function#function-types' },
    },
    {
      id: 'lambda-parameters',
      title: 'Named and implicit parameters',
      index: 'Use an explicit header or the nearest lambda’s numbered arguments.',
      summary: 'Write a header like `{ first, second -> first }`, or use `$0`, `$1`, and so on. The forms are exclusive within one lambda.',
      explanation: 'An explicit header must match the expected arity. Numbered parameters are zero-indexed. They can be repeated, reordered, or left unused, and the highest index still has to fit the expected arity.',
      detail: 'Each nested lambda gets its own numbered parameters. Name an outer parameter explicitly if an inner lambda needs to read it. With a zero-parameter expected type, braces alone can hold the deferred body.',
      probe: {
        title: 'Change the lambda’s parameters',
        prompt: 'The signature expects one argument. Which bodies fit?',
        examples: [
          {
            id: 'lambda-implicit-repeat', label: 'Repeat $0',
            code: `${unary}

function double() -> Policy {
    { add($0, $0) }
}`,
            explanation: 'Both occurrences read the same first argument.',
          },
          {
            id: 'lambda-mixed', label: 'Mix the forms',
            code: `${unary}

function double() -> Policy {
    { value -> add(value, $0) }
}`,
            explanation: 'Use the named parameter twice, or remove the header and use `$0` twice.',
            diagnostics: ['nv::semantic::mixed_lambda_parameters', 'nv::semantic::implicit_parameter'],
          },
          {
            id: 'lambda-arity', label: 'Use $1',
            code: `${unary}

function double() -> Policy {
    { $1 }
}`,
            explanation: 'A unary closure has only `$0`. The checker reports the out-of-range parameter.',
            diagnostics: ['nv::semantic::lambda_arity', 'nv::semantic::implicit_parameter'],
          },
        ],
      },
      reference: { label: 'Lambda parameters', path: 'syntax/lambda#implicit-parameters' },
    },
    {
      id: 'trailing-lambda',
      title: 'Trailing lambdas and deferred blocks',
      index: 'Move the last lambda argument outside the call.',
      summary: 'One trailing lambda fills the last written argument. `request.transform { add($0, 50) }` is the same call shape as `request.transform({ add($0, 50) })`.',
      explanation: 'You can put a trailing lambda after earlier arguments, on a free or method call. It needs an available positional function-typed slot. To supply a labeled lambda argument, put it inside the parentheses with its label.',
      detail: 'An `if` condition still uses braces for the then-block. A zero-argument action such as the one passed to `try` can use a trailing block with no numbered parameters.',
      probe: {
        title: 'Move the same body inside or outside',
        prompt: 'Watch the lambda slot stay the same.',
        examples: [
          {
            id: 'lambda-trailing', label: 'Trailing',
            code: `${receiver}

function deadline(_ request: Request) -> Int {
    request.transform { add($0, 50) }
}`,
            explanation: 'The braces are the last argument to the method.',
            focus: '    request.transform { add($0, 50) }',
          },
          {
            id: 'lambda-in-call', label: 'Parenthesized',
            code: `${receiver}

function deadline(_ request: Request) -> Int {
    request.transform({ add($0, 50) })
}`,
            explanation: 'The receiver and callable argument are unchanged.',
            focus: '    request.transform({ add($0, 50) })',
          },
          {
            id: 'lambda-zero', label: 'Zero arguments',
            code: `type Task = function() -> Int;

function run(_ task: Task) -> Int { task() }

function request_timeout() -> Int {
    run { 250 }
}`,
            explanation: '`Task` expects no parameters. The block supplies its result when the task is called.',
            focus: '    run { 250 }',
          },
        ],
      },
      reference: { label: 'Trailing lambdas', path: 'syntax/lambda#trailing-lambda' },
    },
    {
      id: 'lambda-errors',
      title: 'Results and thrown errors',
      index: 'Check the body against the expected callable contract.',
      summary: 'The lambda’s final expression supplies the result. The expected function type can include a `throws` clause.',
      explanation: 'When the action is passed to `try`, the checker describes the deferred action’s error as the error type of a `Result`. Without that handling, the callable’s error set applies when it is called.',
      detail: 'For an ordinary lambda, the current checker also checks a throw in the body against the enclosing declaration’s `throws` ceiling. Compare the last two variants to see that rule independently of the lambda’s expected type.',
      probe: {
        title: 'Catch the error from a deferred action',
        prompt: 'Which part of the type accounts for a missing timeout?',
        examples: [
          {
            id: 'lambda-try', label: 'Collect the error',
            code: `struct MissingTimeout {}

function deadline(_ value: Option<Int>) -> Result<Int, MissingTimeout> {
    try { value.or_throw(MissingTimeout()) }
}`,
            explanation: 'The trailing block can throw `MissingTimeout`. The surrounding function returns that possibility as the error side of `Result`.',
            focus: '    try { value.or_throw(MissingTimeout()) }',
          },
          {
            id: 'lambda-throws-declaration', label: 'Allow an escaping error',
            code: `${throwingClosure}

function policy() -> Policy throws MissingTimeout {
    { timeout -> if less_than(timeout, 1) { throw(MissingTimeout()) } else { timeout } }
}`,
            explanation: 'Both the expected function type and the enclosing declaration allow `MissingTimeout`.',
          },
          {
            id: 'lambda-throws-ceiling', label: 'Set the outer ceiling to Never',
            code: `${throwingClosure}

function policy() -> Policy throws Never {
    { timeout -> if less_than(timeout, 1) { throw(MissingTimeout()) } else { timeout } }
}`,
            explanation: 'The expected `Policy` still allows the error. The checker flags the throw against the outer declaration’s `throws Never`.',
            diagnostics: ['nv::semantic::escaping_error'],
          },
        ],
      },
      reference: { label: 'try and try_report', path: 'syntax/errors#try-and-try_report' },
    },
  ],
};
