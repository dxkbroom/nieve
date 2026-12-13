---
id: nv::syntax::collection
aliases: [collection, collections, set, map, indexmap]
title: Collection initializers
description: Construct lists, sets, maps, and custom collections with brackets.
---

Use `[element, element]` for elements and `[key: value]` for entries. Keys, values, and elements are
expressions. A trailing comma is allowed.

```nieve
function samples() -> Unit {
    let readings = [10, 20, 10];
    let counts = ["cold": 2, "warm": 1];
    let unique = Set [10, 20, 10];
    let queue: Deque<Int> = [10, 20];
    let ordered: IndexMap<String, Int> = [:];
}
```

Bare element literals construct `Vec<T>`. Bare entry literals construct `IndexMap<K, V>`.
The prefix `Set [values]` constructs an `IndexSet<T>`.

## Select storage

A binding annotation, parameter, return type, or explicit prefix can select storage. Empty
initializers `[]` and `[:]` need type arguments from a prefix or their context.

| Storage | Behavior | Order |
| :--- | :--- | :--- |
| `Vec<T>` | `List<T>` | Contiguous sequence |
| `Deque<T>` | `List<T>` | Sequence with updates at both ends |
| `LinkedList<T>` | `List<T>` | Node-based sequence |
| `HashSet<T>` | `Set<T>` | Unordered |
| `IndexSet<T>` | `Set<T>` | Insertion order |
| `TreeSet<T>` | `Set<T>` | By element |
| `HashMap<K, V>` | `Map<K, V>` | Unordered |
| `IndexMap<K, V>` | `Map<K, V>` | Insertion order |
| `TreeMap<K, V>` | `Map<K, V>` | By key |

`Vec` is a compiler primitive. The other storage types are opaque generic declarations in
`nv::collections`. Their declared `FromElements` or `FromEntries` conformances determine which
values the brackets accept.

Hash maps and hash sets require keys or elements that implement `nv::op::Hashable`. Tree maps
and tree sets require `nv::op::Ordered`. Both traits refine `Equatable`. For example, the
declaration `pub type HashMap<K, V> when K: nv::op::Hashable;` constrains `K` wherever the type
is used. A user-defined key can implement `Equatable` and `Hashable` to meet that constraint.

`Collection`, `List`, `Set`, and `Map` are [traits](traits.md). A trait annotation keeps the trait
as the type of the binding and selects the trait's default storage for a literal. For example,
`List<Int>` selects `Vec<Int>`, and `Map<String, Int>` selects `IndexMap<String, Int>`. Choose
`Vec<T>` where you need storage-specific methods such as `push`.

Lists (`Vec`, `Deque`, `LinkedList`) offer eager `map` / `filter` / `fold` (returning `Vec`),
`first` / `last`, `take` / `drop`, and mutators such as `pop` and `clear`. Sets expose
`insert` / `remove` / `clear` and `SetView.is_empty`. Maps expose those mutators plus
`MapView` helpers `keys`, `values`, and `contains_key`. All nine storages are `Equatable` when
elements are; `Hashable` is only for the ordered storages until a commutative mix exists for
`HashSet` / `HashMap`.

```nieve
function first(_ readings: List<Int>) -> Option<Int> {
    readings.get(at: 0)
}

function store() -> Option<Int> {
    var readings: Vec<Int> = [10];
    readings.push(20);
    first(readings)
}

function positives(_ values: Vec<Int>) -> Int {
    values.filter({ n -> less_than(0, n) }).size()
}
```

When distinct overloads can accept the same bare initializer, the call is ambiguous. An explicit
prefix such as `HashSet [1, 2]` can select one. The language server offers fixes for viable targets.

Use [`for`](loops.md#iterate-with-for) to iterate over a collection. A map yields pairs of type
`Entry<K, V>`, a struct with immutable `key: K` and `value: V` fields. Read them as
`entry.key` and `entry.value` or destructure with `Entry(key:, value:)`. Construct an entry with
`Entry(key: "zone", value: 3)`.

## Custom collections

A type can implement the `FromElements` or `FromEntries` trait like any other [trait](traits.md).
Each trait permits one conformance per type. The associated types specify what the checker accepts
inside the brackets. Use their names in the construction method’s signature. The checker resolves
them to the types assigned in that `impl`.

### Constructing from elements

```nieve
struct Readings {
    values: Vec<Int>
}

impl FromElements for Readings {
    type Element = Int;

    function from_elements(_ values: Vec<Element>) -> Self {
        Readings(values: values)
    }
}

function initial_readings() -> Readings {
    Readings [10, 20]
}
```

### Constructing from entries

Implement `FromEntries` and declare the associated types `Key` and `Value`. The method receives a
list of entries in source order, including duplicate keys. This example uses integer keys and keeps
both entries for the same zone.

```nieve
struct ZoneReport {
    entries: Vec<Entry<Int, String>>
}

impl FromEntries for ZoneReport {
    type Key = Int;
    type Value = String;

    function from_entries(_ entries: Vec<Entry<Key, Value>>) -> Self {
        ZoneReport(entries: entries)
    }
}

function zone_report() -> ZoneReport {
    [2: "inspection started", 2: "inspection complete"]
}
```

Read an entry’s fields with `entry.key` and `entry.value`. The collection determines what to do with
equal elements or keys. A custom construction function can declare a typed error.

`Bytes` is a `List<Byte>` with its own literal, `b"..."`; see [text types](text.md). `String` is not
a collection and is not iterable: read it with `chars()`, `graphemes()` or `bytes()`.
