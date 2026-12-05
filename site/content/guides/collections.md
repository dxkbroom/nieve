---
title: Choose collection behavior and storage
description: Build collections with brackets and pass them through collection traits.
---

Start with `[values]` for a sequence, `[key: value]` for an insertion-ordered map, or
`Set [values]` for unique values in insertion order. These forms choose `Vec`, `IndexMap`,
and `IndexSet` storage respectively.

```nieve
function first(_ delays: List<Int>) -> Option<Int> {
    delays.get(at: 0)
}

function first_delay() -> Option<Int> {
    let delays = [100, 250];
    let queued: Deque<Int> = [500, 1000];
    first(queued).map({ queued_delay -> add(queued_delay, first(delays).unwrap_or(0)) })
}
```

A parameter of type `List<Int>` accepts both storage types. An annotation such as `Deque<Int>`
selects storage at construction. Use a concrete type when code needs a storage-specific method
such as `Vec.push`.

Iterate a map as a collection of entries. Destructure each `Entry` to use its key and value.

```nieve
function busiest(_ counts: Map<String, Int>) -> String {
    var best = "";
    var most = 0;
    for Entry(key:, value:) in counts {
        if less_than(most, value) {
            best = key;
            most = value;
        };
    }
    best
}

function busiest_zone() -> String {
    busiest(["north": 2, "south": 5])
}
```

Hash storage requires `equals` and `hash` on a key or set element. Tree storage orders by
`less_than`. Use the [collection reference](/docs/syntax/collection) to choose a storage type
and see how custom collections can support bracket construction.
