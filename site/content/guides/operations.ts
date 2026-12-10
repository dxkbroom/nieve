import type { Guide } from './model.ts';

const operationImports = `#![scope::import(network::ops, members: [adjust])]
#![scope::import(network::budget, as: Budgets)]
#![scope::import(edge::gateway, as: Edge)]`;

const activateEdge = '#![scope::operations(Edge, members: [adjust])]';

const providers = {
  'packages/app/package.nv': `#![project::package(app)]
#![project::dependency(network, source: workspace())]
#![project::dependency(edge, source: workspace())]`,
  'packages/network/src/ops.nv': 'pub operation adjust;',
  'packages/network/src/budget.nv': `pub struct Budget {
    timeout: Int,
    reserve: Int,
    buffer: Int,
}

pub impl network::ops::adjust for Budget {
    function adjust(self, timeout: Int, reserve: Int = 10) -> Budget {
        Budget(timeout: timeout, reserve: reserve, buffer: self.buffer)
    }
}`,
  'packages/network/package.nv': '#![project::package(network)]',
  'packages/edge/src/gateway.nv': `#![scope::import(network::budget, as: Budgets)]

pub impl network::ops::adjust for Budgets::Budget {
    function adjust(self, timeout: Int, buffer: Int = 30) -> Budgets::Budget {
        Budgets::Budget(timeout: timeout, reserve: self.reserve, buffer: buffer)
    }
}`,
  'packages/edge/package.nv': `#![project::package(edge)]
#![project::dependency(network, source: workspace())]`,
  'workspace.nv': '// This file marks the workspace root.',
};

function providerExample(expression: string, activated = false) {
  return {
    target: 'packages/app',
    files: {
      'packages/app/src/main.nv': `${operationImports}${activated ? '\n' + activateEdge : ''}

function configure(_ budget: Budgets::Budget) -> Budgets::Budget {
    ${expression}
}`,
      ...providers,
    },
  };
}

const customVerb = `pub operation caption;

struct LogLabel {
    value: String,
}

pub impl caption for LogLabel {
    function caption(self) -> String { self.value }
}`;

export const operations: Guide = {
  slug: 'operations-and-providers',
  title: 'Operations and Providers',
  description: 'Use shared verbs, add receiver-specific overloads, and resolve competing providers.',
  walkthroughs: {
    requests: {
      summary: 'Give two packages a way to adjust a request budget through the same verb. The owner can set a reserve, and a gateway provider can set a buffer.',
      explanation: 'The receiver package supplies its public overloads automatically. The caller can opt into the gateway overload for ordinary lookup, or pick it for just one call.',
      detail: 'Both overloads accept `timeout:` and can fill their other slot with a default. An unqualified call can become ambiguous when both providers are in scope.',
      probe: {
        title: 'Change which provider supplies the verb',
        prompt: 'Open the two implementations and compare the labels. Which one does the call have enough information to choose?',
        examples: [
          {
            id: 'operation-owner-default', label: 'Use the owner',
            project: providerExample('budget |> adjust(timeout: 250)'),
            explanation: 'The public overload from the receiver’s own package is available. An alias for the other package by itself adds no overload to ordinary lookup.',
            flow: ['Budget', 'network::ops::adjust', 'Owner overload with reserve:'],
          },
          {
            id: 'operation-activate-conflict', label: 'Activate both providers',
            project: providerExample('budget |> adjust(timeout: 250)', true),
            explanation: 'Both providers match the same receiver and supplied label. Each would use one default, so the checker reports the tie.',
            diagnostics: ['nv::semantic::ambiguous_call'],
          },
          {
            id: 'operation-provider-qualified', label: 'Select the gateway explicitly',
            project: providerExample('budget |> Edge::adjust(timeout: 250)'),
            explanation: '`Edge::adjust` restricts this call to the gateway provider even without a scope activation.',
            flow: ['Budget', 'Edge::adjust', 'Gateway overload with buffer:'],
          },
        ],
      },
    },
    text: {
      summary: 'Use the bundled `concat` verb for both a pair of strings and a pair of vectors.',
      explanation: 'A verb defines a lookup identity. The type of the first argument determines which receiver’s implementation participates.',
      detail: 'An imported operation can be called normally or used as a pipeline stage that receives the value as its first unlabeled argument.',
      probe: {
        title: 'Use the same operation on different receivers',
        prompt: 'What changes when the input is a vector instead of a string?',
        examples: [
          {
            id: 'operation-text-string', label: 'Join two strings',
            code: `#![scope::import(nv::op, members: [concat])]

function joined(_ namespace: String, _ label: String) -> String {
    concat(namespace, label)
}`,
            explanation: 'The first argument selects the string receiver. The selected signature returns a string.',
          },
          {
            id: 'operation-text-list', label: 'Join two vectors',
            code: `#![scope::import(nv::op, members: [concat])]

function joined(_ old: Vec<String>, _ new: Vec<String>) -> Vec<String> {
    old |> concat(new)
}`,
            explanation: 'The pipeline supplies the vector receiver. The implementation expects the same element type on both vectors.',
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'verbs-and-receivers',
      title: 'Declare a verb and implement it for a receiver',
      index: 'Read operation, impl Op for Type, and the positional self slot.',
      summary: '`operation name;` declares a shared verb. `impl name for Type` contributes a matching function whose first parameter is `self`.',
      explanation: 'The receiver type comes from the implementation header. An overload defines its own labels, defaults, return type, and thrown errors. The same block can contain several signatures for the verb.',
      detail: 'An inherent method belongs to `impl Type` and uses dot syntax. An operation is called through an in-scope verb or provider and takes the receiver as its first positional argument.',
      probe: {
        title: 'Call the verb or the method',
        prompt: 'How does each form find its receiver?',
        examples: [
          {
            id: 'operation-declare-verb', label: 'Operation call',
            code: `${customVerb}

function display(_ value: LogLabel) -> String {
    value |> caption
}`,
            explanation: '`caption` is the verb in scope. The pipeline supplies its first argument.',
          },
          {
            id: 'operation-inherent-method', label: 'Inherent method',
            code: `${customVerb}

impl LogLabel {
    function caption(self) -> String { self.value }
}

function display(_ value: LogLabel) -> String {
    value.caption()
}`,
            explanation: 'Dot lookup finds the method in the inherent block on `LogLabel`.',
          },
          {
            id: 'operation-subject-resolution', label: 'Implement a function instead of a verb',
            code: `struct LogLabel {
    value: String,
}

function caption(_ label: LogLabel) -> String { label.value }

impl caption for LogLabel {
    function caption(self) -> String { self.value }
}`,
            explanation: 'The checker resolves the subject of `impl ... for` by name. Here `caption` is a function, not an operation or a trait, so the block contributes nothing.',
            diagnostics: ['nv::semantic::impl_subject'],
          },
        ],
      },
      reference: { label: 'Declaring operations', path: 'syntax/operations#declare-an-operation' },
    },
    {
      id: 'provider-scope',
      title: 'Publish and activate providers',
      index: 'Separate visibility of the verb, visibility of implementations, and lookup scope.',
      summary: '`pub operation` lets other modules import the verb. `pub impl` exposes its overloads outside the implementing file.',
      explanation: 'The receiver’s package supplies its public overloads automatically. Add a different provider to unqualified lookup with an alias and `#![scope::operations(Alias, members: [verb])]`.',
      detail: 'A qualified provider call targets that provider for one call. Use a workspace dependency to make the provider’s package and module available first.',
      probe: {
        title: 'Use a provider locally or for a single call',
        prompt: 'Find where the gateway provider becomes eligible.',
        examples: [
          {
            id: 'operation-active-by-label', label: 'Activate the gateway',
            project: providerExample('budget |> adjust(timeout: 250, buffer: 15)', true),
            explanation: 'Activation makes the gateway available to the unqualified call. Its `buffer:` label identifies its overload.',
          },
          {
            id: 'operation-explicit-owner', label: 'Name the owner',
            project: providerExample('budget |> Budgets::adjust(timeout: 250)', true),
            explanation: 'Qualification keeps the lookup on the owner’s module even when the gateway is also active.',
          },
        ],
      },
      reference: { label: 'Provider selection', path: 'syntax/operations#select-another-provider' },
    },
    {
      id: 'overloads',
      title: 'Overload ranking and ambiguity',
      index: 'Compare labels, parameter specificity, and defaults.',
      summary: 'Lookup narrows candidates using the receiver and supplied arguments. Among matching operations, a more specific parameter type wins. With equal specificity, fewer defaults wins.',
      explanation: 'A tie reports competing overloads and their providers. Qualify the call or use an argument label that only one candidate accepts.',
      detail: 'Within one provider, duplicate call signatures are an error. `label: default` can distinguish an overload while retaining its declared default.',
      probe: {
        title: 'Repair a tie without copying a default value',
        prompt: 'Which label makes only one provider eligible?',
        examples: [
          {
            id: 'operation-tie', label: 'Leave the call ambiguous',
            project: providerExample('budget |> adjust(timeout: 250)', true),
            explanation: 'The receiver and first written argument fit both signatures equally.',
            diagnostics: ['nv::semantic::ambiguous_call'],
          },
          {
            id: 'operation-default-repair', label: 'Select a default by label',
            project: providerExample('budget |> adjust(timeout: 250, buffer: default)', true),
            explanation: '`buffer:` selects the gateway overload. `default` uses the provider’s declared value.',
          },
        ],
      },
      reference: { label: 'Resolving ambiguous calls', path: 'syntax/operations#resolve-an-ambiguous-call' },
    },
    {
      id: 'core-operations',
      title: 'Use the bundled operations',
      index: 'Distinguish prelude verbs from verbs imported from nv::op.',
      summary: 'The prelude supplies `add`, `subtract`, `divide`, and `less_than` for `Int`. Import other bundled verbs such as `multiply`, `equals`, `concat`, and `get` from `nv::op`.',
      explanation: '`equals` has integer, Boolean, and string receivers. `concat` supports strings and lists. `get` uses a labeled index and gives a `List<T>` caller an `Option<T>`.',
      probe: {
        title: 'Look up a label by index',
        prompt: 'What result type makes a missing element visible to callers?',
        examples: [{
          id: 'operation-core-get', label: 'Use the vector receiver',
          code: `#![scope::import(nv::op, members: [get])]

function next_label(_ labels: Vec<String>, _ offset: Int) -> Option<String> {
    labels |> get(at: add(offset, 1))
}`,
          explanation: 'The list receiver supplies the element type. Prelude `add` computes the index and imported `get` returns the option.',
        }],
      },
      reference: { label: 'Bundled operations', path: 'syntax/operations#bundled-operations' },
    },
  ],
};
