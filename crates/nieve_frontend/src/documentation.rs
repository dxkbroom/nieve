pub struct Topic {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
    pub notes: &'static [&'static str],
}

pub const FUNCTION: Topic = Topic {
    id: "nv::syntax::function",
    title: "Function declarations",
    summary: "Declare a function with `function`, a name, typed parameters in parentheses, a return type after `->`, and a body in braces. The body's expression supplies the return value.",
    example: "function identity(value input: Int) -> Int {\n    input\n}",
    notes: &[
        "Use `()` when the function takes no parameters.",
        "The caller uses `value:`. The function body uses the binding `input`.",
    ],
};

pub const PARAMETER: Topic = Topic {
    id: "nv::syntax::parameter",
    title: "Function parameters",
    summary: "The parameter's external label is what callers write. Its binding is the name available inside the function body.",
    example: "function choose(first: Int, second input: Int, _ fallback: Int) -> Int {\n    input\n}",
    notes: &[
        "`first: Int` uses `first` as both the label and the binding.",
        "`second input: Int` uses `second` as the label and `input` as the binding.",
        "`_ fallback: Int` is positional. Its local binding is `fallback`.",
    ],
};

pub const CALL: Topic = Topic {
    id: "nv::syntax::call",
    title: "Function calls",
    summary: "Write the function name followed by comma-separated argument expressions in parentheses. Use `label: expression` for a labeled argument and just the expression for a positional argument.",
    example: "choose(first: 1, second: identity(value: 42), 0)",
    notes: &[
        "Arguments follow the parameter order.",
        "Calls can appear inside other calls. Use `()` for a call with no arguments.",
    ],
};

pub const TOPICS: &[Topic] = &[FUNCTION, PARAMETER, CALL];
