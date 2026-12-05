import type { Guide } from './model.ts';

const publish = `function publish(_ values: List<Int>) -> Int { 1 }
function publish(_ values: Set<Int>) -> Int { 2 }`;

export const collections: Guide = {
  slug: 'collections',
  title: 'Collections',
  description: 'Read bracket initializers, guide inference, and define what brackets mean for a custom collection.',
  walkthroughs: {
    requests: {
      summary: 'Collect retry delays and store named defaults in a map.',
      explanation: 'An element initializer collects successive values. An entry initializer pairs names with values. The same element syntax can build a list or a set when context selects the target.',
      detail: 'A bare initializer infers `Vec<T>` or `IndexMap<K, V>`. The expected type can supply a different target, including a nested collection type.',
      probe: {
        title: 'Change the collection shape',
        prompt: 'Which part of the declaration tells Nieve what to build?',
        examples: [
          {
            id: 'collection-retry-list', label: 'Keep a list of delays',
            code: `function schedule() -> List<Int> {
    let delays = [100, 250, 250];
    delays
}`,
            explanation: 'With no expected type at the binding, the elements infer a `Vec<Int>`.',
          },
          {
            id: 'collection-retry-set', label: 'Choose a set',
            code: `function distinct_delays() -> Set<Int> {
    [100, 250, 250]
}`,
            explanation: 'The return type selects `Set<Int>` for the same brackets.',
          },
          {
            id: 'collection-retry-map', label: 'Name the schedules',
            code: `function schedules() -> Map<String, List<Int>> {
    ["interactive": [100, 250], "background": [250, 500]]
}`,
            explanation: 'The outer initializer supplies entries. Its value type supplies context for each inner list.',
          },
        ],
      },
    },
    text: {
      summary: 'Collect log labels, choose a set of distinct labels, or keep named counts in an ordered map.',
      explanation: 'The target conveys what you intend to do with the values. A prefix can make that choice at the initializer rather than in a separate annotation.',
      detail: '`Set` and `IndexMap` can infer their type arguments from a nonempty initializer.',
      probe: {
        title: 'Collect labels in different shapes',
        prompt: 'Which variant uses a prefix to override the default collection type?',
        examples: [
          {
            id: 'collection-log-list', label: 'Collect labels',
            code: `function labels() -> List<String> {
    let observed = ["timeout", "retry", "timeout"];
    observed
}`,
            explanation: 'The bare element initializer infers a list with string elements.',
          },
          {
            id: 'collection-log-set', label: 'Select Set explicitly',
            code: `function unique_labels() -> Set<String> {
    let observed = Set ["timeout", "retry", "timeout"];
    observed
}`,
            explanation: 'The prefix chooses `IndexSet`. The elements supply `String`.',
          },
          {
            id: 'collection-log-indexmap', label: 'Use an ordered map',
            code: `function counts() -> IndexMap<String, Int> {
    let observed = IndexMap ["timeout": 2, "retry": 1];
    observed
}`,
            explanation: 'The prefix chooses `IndexMap`. The entries supply its key and value types.',
          },
        ],
      },
    },
  },
  sections: [
    {
      id: 'literal-shapes',
      title: 'Element and entry initializers',
      index: 'Identify the default collection, element type, key type, and value type.',
      summary: '`[a, b]` contains elements. `[key: value]` contains entries. Trailing commas are allowed, and every item position accepts an expression.',
      explanation: 'With no context, elements infer a `Vec` and entries infer an `IndexMap`. Elements share one type. Keys share one type and values share one type independently.',
      probe: {
        title: 'Read the inferred types',
        prompt: 'Which positions must use the same type?',
        examples: [
          {
            id: 'collection-inferred-entries', label: 'Infer key and value types',
            code: `function counts() -> Map<String, Int> {
    let observed = ["timeout": 2, "retry": add(1, 1),];
    observed
}`,
            explanation: 'Both keys are strings and both values are integers. The nested call is an ordinary value expression.',
          },
          {
            id: 'collection-inconsistent-elements', label: 'Mix element types',
            code: `function sample() -> Unit {
    let observed = [1, "timeout"];
}`,
            explanation: 'A list has one element type. Use elements that agree, or model alternatives with a type that can hold them.',
            diagnostics: ['nv::semantic::collection_item_type'],
          },
        ],
      },
      reference: { label: 'Collection initializers', path: 'syntax/collection' },
    },
    {
      id: 'target-and-empty',
      title: 'Choose a target and write an empty value',
      index: 'Use annotations, argument types, results, or prefixes to determine the target.',
      summary: 'An expected collection type in a binding, argument, or return can select the target. A prefix such as `Set<Int>` can supply it directly.',
      explanation: 'Use `[]` for an empty element initializer and `[:]` for an empty entry initializer. Empty brackets need concrete type arguments from context or the prefix.',
      probe: {
        title: 'Give empty brackets enough context',
        prompt: 'Where do the missing types come from?',
        examples: [
          {
            id: 'collection-empty-map-context', label: 'Use a return type',
            code: 'function counts() -> Map<String, Int> { [:] }',
            explanation: 'The return type supplies both the key and the value type.',
          },
          {
            id: 'collection-empty-set-prefix', label: 'Use an explicit prefix',
            code: `function unique_labels() -> Set<String> {
    let labels = Set<String> [];
    labels
}`,
            explanation: 'The prefix gives the collection and element type before the empty initializer.',
          },
          {
            id: 'collection-empty-unbound', label: 'Remove context',
            code: `function sample() -> Unit {
    let values = [];
}`,
            explanation: 'The checker can identify the list shape but has no element to infer from.',
            diagnostics: ['nv::semantic::collection_inference'],
          },
        ],
      },
    },
    {
      id: 'overload-choice',
      title: 'Resolve an ambiguous collection argument',
      index: 'Select a viable target when two overloads accept the same brackets.',
      summary: 'Several overloads can each give the same bare initializer a different target. Prefix the initializer to select one.',
      explanation: 'The editor can suggest viable target prefixes. Choosing `Set` or `List` changes which overload can accept the argument.',
      probe: {
        title: 'Publish values with one overload',
        prompt: 'What evidence rules out the other overload?',
        examples: [
          {
            id: 'collection-overload-bare', label: 'Use bare brackets',
            code: `${publish}

function send() -> Int { publish([100, 250]) }`,
            explanation: 'Both overloads accept the element initializer. Supply the intended target.',
            diagnostics: ['nv::semantic::ambiguous_call'],
          },
          {
            id: 'collection-overload-prefix', label: 'Choose the target',
            code: `${publish}

function send() -> Int { publish(Set [100, 250]) }`,
            explanation: 'The prefix supplies the `Set<Int>` argument expected by one overload.',
          },
        ],
      },
      reference: { label: 'Function calls', path: 'syntax/call' },
    },
    {
      id: 'custom-collections',
      title: 'Construct a custom collection',
      index: 'Use FromElements or FromEntries to give brackets a concrete target.',
      summary: 'A concrete struct can implement the built-in `FromElements` or `FromEntries` construction trait in its declaring file. Each trait allows one implementation for that struct.',
      explanation: '`FromElements` declares `Element` and takes a `Vec<Element>`. `FromEntries` declares `Key` and `Value` and takes a `Vec<Entry<Key, Value>>`. Both return `Self`.',
      detail: 'Entry constructors receive entries in source order, including repeats. Read an entry with `entry.key` and `entry.value`. The constructor can declare a typed error.',
      probe: {
        title: 'Pass bracket data to your own constructor',
        prompt: 'Which associated types tell the checker what the input may contain?',
        examples: [
          {
            id: 'collection-custom-elements', label: 'FromElements',
            code: `struct Schedule { delays: Vec<Int> }

impl FromElements for Schedule {
    type Element = Int;

    function from_elements(_ values: Vec<Element>) -> Self {
        Schedule(delays: values)
    }
}

function schedule() -> Schedule { Schedule [100, 250] }`,
            explanation: 'The prefix selects the custom constructor. `Element` makes the allowed values integers.',
          },
          {
            id: 'collection-custom-entries', label: 'FromEntries',
            code: `struct Log { entries: Vec<Entry<String, String>> }

impl FromEntries for Log {
    type Key = String;
    type Value = String;

    function from_entries(_ entries: Vec<Entry<Key, Value>>) -> Self {
        Log(entries: entries)
    }
}

function log() -> Log { ["http": "retry", "http": "timeout"] }`,
            explanation: 'The return type selects the custom constructor. The list of entries can carry both occurrences of the same key.',
          },
        ],
      },
      reference: { label: 'Custom collections', path: 'syntax/collection#custom-collections' },
    },
  ],
};
