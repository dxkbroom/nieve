import { requestFunction, textFunction, type Guide } from './model.ts';

const timeout = `function timeout(_ base: Int, buffer: Int = 20, limit: Int = add(base, buffer)) -> Int {
    limit
}`;

const overloads = `function channel(name: String, priority: Int = 1) -> Int { priority }
function channel(name: String, retries: Int = 3) -> Int { retries }`;

const formatters = `function format(_ value: Int) -> Int { value }
function format(_ value: String) -> String { value }`;

const effects = `struct MissingTimeout {}

function required(_ value: Option<Int>) -> Int throws MissingTimeout {
    value.or_throw(MissingTimeout())
}`;

export const functions: Guide = {
  slug: 'functions',
  title: 'Functions',
  description: 'Declare and call functions, read a signature, and pass a function as a value.',
  walkthroughs: {
    requests: {
      summary: 'Give a request more time by passing a base timeout and a named buffer.',
      explanation: 'Read the call alongside the declaration. The caller supplies a value for `_ timeout` by position and says what the second number means with `by:`. In the body, that second number is called `extra`.',
      detail: 'The arrow gives the result type, `Int`. The last expression supplies the result. The local name `extra` can change without changing the caller’s label.',
      probe: {
        title: 'Read the declaration from the call',
        prompt: 'Which name belongs at the call site, `by` or `extra`?',
        examples: [
          {
            id: 'request-call',
            label: 'Use the label',
            code: `${requestFunction}

function request_timeout() -> Int {
    extend(250, by: 50)
}`,
            explanation: '`by:` selects the second parameter. The function body reads it as `extra`.',
            focus: '    extend(250, by: 50)',
            flow: ['250 → timeout', 'by: 50 → extra', 'add(timeout, extra) → Int'],
          },
          {
            id: 'request-binding-at-call',
            label: 'Use the local name',
            code: `${requestFunction}

function request_timeout() -> Int {
    extend(250, extra: 50)
}`,
            explanation: 'Use `by:` at the call. `extra` is the binding in the body.',
            diagnostics: ['nv::semantic::argument_label'],
          },
        ],
      },
    },
    text: {
      summary: 'Add a namespace prefix to a label used in an application log.',
      explanation: 'The label is positional. `with:` gives the prefix a name at the call site, so the two strings are easy to tell apart.',
      detail: 'The function uses the `concat` operation activated by the first line. The final call in the body supplies the result. The caller’s label is `with:`, and the binding inside the function is `prefix`.',
      probe: {
        title: 'Read the declaration from the call',
        prompt: 'Which name belongs at the call site, `with` or `prefix`?',
        examples: [
          {
            id: 'text-call',
            label: 'Use the label',
            code: `${textFunction}

function log_label() -> String {
    qualify("timeout", with: "http.")
}`,
            explanation: '`with:` selects the second parameter. The function body reads it as `prefix`.',
            focus: '    qualify("timeout", with: "http.")',
            flow: ['"timeout" → label', 'with: "http." → prefix', 'concat(prefix, label) → String'],
          },
          {
            id: 'text-binding-at-call',
            label: 'Use the local name',
            code: `${textFunction}

function log_label() -> String {
    qualify("timeout", prefix: "http.")
}`,
            explanation: 'Use `with:` at the call. `prefix` is the binding in the body.',
            diagnostics: ['nv::semantic::argument_label'],
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'declarations',
      title: 'Declarations and results',
      index: 'Read a signature and find its result.',
      summary: 'A declaration starts with `function`, a name, a parameter list, and `->` with the result type. The final expression of its block supplies the result. Use `()` for a parameterless declaration or call.',
      explanation: 'A semicolon turns an expression into a statement. A body without a final expression has type `Unit`, unless it diverges, for example by calling `throw`.',
      detail: 'A function is local to its module by default. Mark it `pub function` to make it available for explicit import. Ordinary source modules require a body. Host packages can declare functions with a terminating semicolon, and Nieve’s bundled compiler hooks have their own bodyless declarations.',
      probe: {
        title: 'A semicolon changes the result',
        prompt: 'What does the checker see when the final expression becomes a statement?',
        examples: [
          {
            id: 'tail-value', label: 'Tail expression',
            code: 'pub function retry_limit() -> Int { 3 }',
            explanation: 'The result of the block is the integer literal.',
          },
          {
            id: 'tail-unit-error', label: 'Add a semicolon',
            code: 'pub function retry_limit() -> Int { 3; }',
            explanation: 'The block now has type `Unit`. The signature still requires `Int`.',
            diagnostics: ['nv::semantic::return_type'],
          },
          {
            id: 'unit-body', label: 'Declare Unit',
            code: 'function finish() -> Unit {}',
            explanation: 'The empty block matches the declared result type.',
          },
        ],
      },
      reference: { label: 'Function declarations', path: 'syntax/function' },
    },
    {
      id: 'labels',
      title: 'Parameters and argument labels',
      index: 'Distinguish labels, local names, and positional slots.',
      summary: '`timeout: Int` uses `timeout` as both label and binding. `by extra: Int` gives the caller `by:` and the body `extra`. `_ value: Int` gives the caller a positional slot.',
      explanation: 'Supply arguments in declaration order. A labeled argument can skip earlier defaulted slots. A positional argument fills the next slot only when that slot is positional.',
      probe: {
        title: 'Match each argument to its slot',
        prompt: 'Read the three forms in one call.',
        examples: [{
          id: 'label-forms', label: 'All three forms',
          code: `function budget(base: Int, by extra: Int, _ retries: Int) -> Int {
    add(add(base, extra), retries)
}

function total() -> Int {
    budget(base: 200, by: 20, 3)
}`,
          explanation: '`base:` names the same binding on both sides. `by:` maps to `extra`. The last argument fills the positional `retries` slot.',
          focus: '    budget(base: 200, by: 20, 3)',
        }],
      },
      reference: { label: 'Function parameters', path: 'syntax/parameter' },
    },
    {
      id: 'defaults',
      title: 'Defaults and explicit default selection',
      index: 'Omit defaulted arguments or select them by label.',
      summary: 'Declare a default with `= expression`. Omit the argument, or write `label: default` to choose that parameter and request its default.',
      explanation: 'A default expression is checked where the function is declared. It may use earlier parameters and must be nonthrowing. Supplied arguments come first in source order, then omitted and explicitly selected defaults in parameter order.',
      detail: 'An explicit `default` carries the argument label for overload selection. Only explicit type arguments and supplied argument values participate in generic inference, so choosing a default contributes no type evidence.',
      probe: {
        title: 'Use defaults to choose the call you mean',
        prompt: 'How much information does the caller need to supply?',
        examples: [
          {
            id: 'dependent-default', label: 'Skip a default',
            code: `${timeout}

function request_timeout() -> Int {
    timeout(200, limit: 500)
}`,
            explanation: 'The call goes directly to the `limit:` slot. The omitted `buffer` still has a default, and the declaration’s default for `limit` can read earlier parameters.',
          },
          {
            id: 'ambiguous-default', label: 'Two matching defaults',
            code: `${overloads}

function select_channel() -> Int {
    channel(name: "jobs")
}`,
            explanation: 'Both overloads accept this call. Give the checker the label of the parameter you want.',
            diagnostics: ['nv::semantic::ambiguous_call'],
          },
          {
            id: 'selected-default', label: 'Request a default',
            code: `${overloads}

function select_channel() -> Int {
    channel(name: "jobs", retries: default)
}`,
            explanation: 'Only the retries overload has a `retries:` parameter, and the call requests its declared default.',
            focus: '    channel(name: "jobs", retries: default)',
          },
        ],
      },
      reference: { label: 'Function calls', path: 'syntax/call' },
    },
    {
      id: 'function-values',
      title: 'Functions as values',
      index: 'Store, pass, return, and call a callable.',
      summary: 'Use the name alone to take a function value. Use `()` with arguments to call it. Write the type as `function(...) -> ResultType` and use a type alias if the signature recurs.',
      explanation: 'Function-typed values can be stored, passed in, or returned. The function type includes external labels, argument types, the result, and allowed errors. Local parameter names can differ, and defaults are not part of the written type.',
      detail: 'A signature with `to:` requires that label when you call a value of that type. A positional function is a different type. Use a closure adapter when you need to change the shape. Calling the declaration directly can still use its defaults, while a bare function value has all slots in its signature required.',
      probe: {
        title: 'Return a callable and invoke it later',
        prompt: 'Where does the call happen?',
        examples: [{
          id: 'stored-function', label: 'A first-class function',
          code: `type Policy = function(to timeout: Int) -> Int;

function limit(to value: Int) -> Int { value }

function policy() -> Policy {
    limit
}

function apply(_ action: Policy, _ value: Int) -> Int {
    action(to: value)
}

function request_timeout() -> Int {
    let chosen = policy();
    apply(chosen, 400)
}`,
          explanation: '`policy()` returns the function value. `action(to: value)` calls it through a labeled signature.',
          focus: '    action(to: value)',
        }],
      },
      reference: { label: 'Function types', path: 'syntax/function#function-types' },
    },
    {
      id: 'generics',
      title: 'Generic functions',
      index: 'Infer or explicitly supply type arguments.',
      summary: 'Declare type parameters after the function name, as in `pick<T>`. The type argument can come from a supplied argument or from an explicit type list at the call.',
      explanation: 'Repeated uses of a type variable must agree. An empty initializer can need additional type information. Defaults and result annotations do not infer missing type arguments for the call.',
      probe: {
        title: 'Two ways to instantiate a function',
        prompt: 'See where the checker gets `T` on each line.',
        examples: [{
          id: 'generic-call', label: 'Inferred and explicit',
          code: `function pick<T>(_ preferred: T, fallback: T) -> T {
    preferred
}

function label() -> String {
    let preferred = pick("ready", fallback: "unknown");
    pick<String>(preferred, fallback: "unknown")
}`,
          explanation: 'The first call infers `String` from its arguments. The second call gives the checker `String` explicitly.',
        }],
      },
      reference: { label: 'Generics', path: 'syntax/generics' },
    },
    {
      id: 'overloads',
      title: 'Overload selection',
      index: 'Choose a declaration at a call or when taking a function value.',
      summary: 'When several declarations share a name, calls match argument shapes and types. A bare overloaded name can use an expected function type to select a member.',
      explanation: 'A call needs a unique applicable candidate. Extra type or label information can narrow the set. Two matches that differ only in which default they use can remain ambiguous.',
      detail: 'The declaration’s call shape includes its number of type parameters and its parameter labels and types. Local bindings, defaults, return types, and thrown errors alone cannot distinguish declarations of the same name.',
      probe: {
        title: 'Select a function by its full type',
        prompt: 'Compare an annotated function value and a bare overloaded name.',
        examples: [
          {
            id: 'overload-context', label: 'Give a type',
            code: `${formatters}

function selected() -> Int {
    let render: function(_ value: Int) -> Int = format;
    render(3)
}`,
            explanation: 'The expected function type selects the integer overload.',
            focus: '    let render: function(_ value: Int) -> Int = format;',
          },
          {
            id: 'overload-ambiguous', label: 'Leave it inferred',
            code: `${formatters}

function selected() -> Unit {
    let render = format;
}`,
            explanation: 'The name alone leaves two choices. Give the binding an expected function type or call an overload with a typed argument.',
            diagnostics: ['nv::semantic::ambiguous_call'],
          },
        ],
      },
      reference: { label: 'Partial application and composition', path: 'syntax/composition' },
    },
    {
      id: 'throws',
      title: 'Typed errors',
      index: 'Read a declared or inferred thrown set.',
      summary: 'A function can declare `throws ErrorType` or a union of error types after its result. A `throws` clause is a ceiling. Omit it to infer escaping errors, or use `throws Never` to require an empty set.',
      explanation: '`throw(value)` has type `Never`. A path that ends in `throw` can appear where a result of any type is required. A function value may be used where its errors fit the expected function type.',
      probe: {
        title: 'Trace an error through a call',
        prompt: 'Which signature can call a function that may throw `MissingTimeout`?',
        examples: [
          {
            id: 'throws-allowed', label: 'Allow the error',
            code: `${effects}

function configured(_ value: Option<Int>) -> Int throws MissingTimeout {
    required(value)
}`,
            explanation: 'The caller’s declared error set already includes `MissingTimeout`.',
          },
          {
            id: 'throws-ceiling', label: 'Require no errors',
            code: `${effects}

function configured(_ value: Option<Int>) -> Int throws Never {
    required(value)
}`,
            explanation: 'The error can escape from `required(value)`. The caller declared `throws Never`.',
            diagnostics: ['nv::semantic::escaping_error'],
          },
        ],
      },
      reference: { label: 'Errors and outcomes', path: 'syntax/errors' },
    },
    {
      id: 'methods',
      title: 'Functions with a receiver',
      index: 'Use a method on a value or select a method as a callable.',
      summary: 'An inherent method declares `self` first inside an `impl` block. Call it with `value.method(...)`. The receiver supplies `self` and the rest of the signature supplies the written arguments.',
      explanation: 'Dot syntax looks up members on the receiver’s type. A method can also be selected by an expected function type that takes the receiver positionally. Qualified calls and inherent members have their own reference.',
      probe: {
        title: 'Call a method through a value',
        prompt: 'Find the receiver and the labeled argument.',
        examples: [{
          id: 'method-call', label: 'Receiver call',
          code: `struct Request { timeout: Int }

impl Request {
    function extended(self, by buffer: Int) -> Int {
        add(self.timeout, buffer)
    }
}

function deadline(_ request: Request) -> Int {
    request.extended(by: 50)
}`,
          explanation: 'The value before the dot supplies `self`, and `by:` supplies `buffer`.',
        }],
      },
      reference: { label: 'Inherent methods', path: 'syntax/methods' },
    },
  ],
};
