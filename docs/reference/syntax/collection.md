---
id: nv::syntax::collection
aliases: [collection, collections, set, map, indexmap]
title: Collection initializers
description: Construct lists, sets, maps, and custom collections with brackets.
---

Use `[element, element]` for elements and `[key: value]` for entries. Keys, values, and elements are expressions. A trailing comma is allowed.

```nieve
let readings = [10, 20, 10];
let counts = ["cold": 2, "warm": 1];
let unique = Set [10, 20, 10];
let ordered = IndexMap ["cold": 2, "warm": 1];
```

With no target type, an element initializer produces a `List<T>` and an entry initializer produces a `Map<K, V>`. Inference checks all elements against a single element type, or all keys and all values against their respective types.

A binding annotation, parameter, or return type can select a different collection. An explicit prefix selects the collection directly. Use `[]` for an empty element initializer and `[:]` for an empty entry initializer. An empty initializer needs concrete type arguments from its prefix or context.

```nieve
function empty_counts() -> Map<String, Int> {
    [:]
}

function selected() -> Set<Int> {
    let values = Set<Int> [];
    values
}
```

When distinct overloads can accept the same bare initializer, the call is ambiguous. Add a target prefix to select an overload. The language server offers quick fixes for viable targets.

```nieve
publish(Set [1, 2]);
publish(List [1, 2]);
```

## Custom collections

A struct can implement the built-in `FromElements` or `FromEntries` trait in the file that declares it. Each trait permits one conformance per struct. The associated types specify what the checker accepts inside the brackets. Use their names in the construction method’s signature. The checker resolves them to the types assigned in that `impl`.

### Constructing from elements

```nieve
struct Readings {
    values: List<Int>
}

impl FromElements for Readings {
    type Element = Int;

    function from_elements(_ values: List<Element>) -> Self {
        Readings(values: values)
    }
}

function initial_readings() -> Readings {
    Readings [10, 20]
}
```

### Constructing from entries

Implement `FromEntries` and declare the associated types `Key` and `Value`. The method receives a list of entries in source order, including duplicate keys. This example uses integer keys and keeps both entries for the same zone.

```nieve
struct ZoneReport {
    entries: List<Entry<Int, String>>
}

impl FromEntries for ZoneReport {
    type Key = Int;
    type Value = String;

    function from_entries(_ entries: List<Entry<Key, Value>>) -> Self {
        ZoneReport(entries: entries)
    }
}

function zone_report() -> ZoneReport {
    [2: "inspection started", 2: "inspection complete"]
}
```

Read an entry’s fields with `entry.key` and `entry.value`. The collection determines what to do with equal elements or keys. A custom construction function can declare a typed error.

The checker supports these two built-in construction traits for concrete structs. General trait declarations, generic structs, and user-defined trait bounds are design work.
