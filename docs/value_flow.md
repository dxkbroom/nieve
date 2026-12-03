# Value flow

Pipelines thread a value through stages with `|>`. They are complementary to methods, not a
replacement. Dot calls stay the way to look up a type's own members. The pipeline operator does not
search for methods.

The shipped syntax is in the [pipeline reference](reference/syntax/pipeline.md). Function types use
`function(...)`; there is no short `(Int) -> Int` form.

## Insertion and `$$`

When a stage does not mention `$$`, the left-hand value is inserted as the first argument, and only
if that parameter has no external label. Nieve does not search for some other unlabeled parameter.

```nieve
value |> transform(a, b)           // transform(value, a, b)
"hello " |> concat(name)
values |> get(at: 0)
input |> trim |> lowercase
```

`$$` is the current stage's input. Any use of `$$` in the stage disables automatic insertion.

```nieve
value |> transform(a, $$, b)       // transform(a, value, b)
value |> save(encode($$))          // save(encode(value))
value |> write(to: path, data: $$) // write(to: path, data: value)
value |> $$.normalize()            // value.normalize()
value |> $$.name                   // value.name
value |> Type::convert()           // Type::convert(value)
```

`"localhost" |> connect(port: 8080)` is invalid when `connect` requires `host:`. Write
`connect(host: $$, port: 8080)` instead.

`$$` is a value, not textual substitution. The left-hand expression is evaluated once, even when
`$$` appears twice:

```nieve
function load_user() -> User { User(name: "a") }
function compare(_ left: User, _ right: User) -> Bool { true }

function same() -> Bool {
    load_user() |> compare($$, $$)
}
```

That is equivalent to binding the input once:

```nieve
function same() -> Bool {
    let temp = load_user();
    compare(temp, temp)
}
```

## Nested topics

Each pipeline has its own topic. A lambda inside a stage does not capture an outer `$$`. Use `$0`
for the lambda parameter. Nested pipelines bind `$$` independently:

```nieve
function names(_ users: List<User>) -> List<String> {
    users |> filter { $0.active } |> map { $0.name |> trim }
}
```

`users |> filter { $0.active }` uses lexical lookup of `filter`. `users.filter` uses the receiver
type. `users |> $$.filter { $0.active }` is the explicit method form.

`$0` remains a lambda parameter; `$$` remains the pipeline topic.

## Composition is not a pipeline

`>>` composes callable values. It does not insert a left-hand argument. See
[callables](callables.md). `|>` and `>>` use the same chaining layer but do not mix in one chain.

## Out of scope

`pipe()` and `flow()` wait for variadic generics. Backward piping is not adopted. Pipelines do not
unwrap `Option` or `Result`. UFCS was considered and rejected: a free function cannot be called
with a dot.
