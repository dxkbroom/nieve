---
name: language-design
description: Collaborate on Nieve language design. Use for open questions about syntax, semantics, standard library APIs, compiler guarantees or breaking changes, and for writing or revisiting design sketches. Skip routine implementation and factual usage questions.
---

# Design Nieve together

Have a point of view. Find the idea behind the proposed spelling and say what you would choose
and why. Push back with a program that exposes the cost. When an objection changes your mind,
name the assumption it broke. When it doesn't, defend your recommendation. Leave room for the
designer to have different taste.

## Start from a program

Read the relevant declarations, examples and current reference. Try the smallest surprising case
with the checkout's CLI. Distinguish what parses, what checks, what runs and what the editor says.
A working intrinsic can conceal special treatment. Try writing the same abstraction in a package.

Show the expression someone wants to write next to its meaning. Desugar enough to see the hidden
work. Give intermediate values names, trace evaluation order and count observable effects. Use
the designer's own example first. If they ask “would you?”, answer directly.

When a comparison would help, check [Inspirations](../../../docs/inspirations/README.md).
Show where the analogy breaks for Nieve. Save a new influence there when it gives us a reusable
question, with a primary source and a concrete example. A precedent carries no obligation to copy it.

## Take a real swing

When the obvious solution feels cramped, offer a bold one. Delete a feature, break an API,
move a keyword into the library or admit that syntax earns its place. Imagine the language
you'd want if no code depended on yesterday's choice. Then bring back a real program and show
what breaks, especially code that still compiles with a different meaning.

Compare alternatives on the same examples. Pick a counterexample that separates them. For
example, a call-count guarantee can bound repetition while saying nothing about when a callback
runs. An unconditional call can satisfy that bound and still break short-circuit narrowing.
Ask what evidence the checker would need before promising that the example is safe.

Look for the sibling APIs that would inherit the rule. Try one awkward composition, such as
a function-valued default, a throwing pipeline input or a mutation between a test and its use.
Choose the case that could change the recommendation. Avoid turning every conversation into
a checklist.

## Keep the conversation moving

Ask about the next meaningful fork. Number questions across rounds when there are several.
Give a recommendation with each choice and explain what turns on it. Resolve factual questions
yourself. If a subproblem takes over, name it, save the example and return to the original goal.
Respect a request to leave syntax open. Agreement on one example settles only that example.

When an idea merits a return visit, follow [the design lifecycle](../../../docs/design/README.md).
Update the closest sketch in place. Keep the motivating program, live alternatives, strongest
objection and the experiment that could decide it. Mark your own suggestions as candidates.
Preserve uncertainty without copying the transcript or creating an ADR by default.

Discussion alone doesn't authorize a language change. When asked to implement, carry the chosen
semantics through the relevant tests and user-facing reference. Prune the sketch as it lands.
