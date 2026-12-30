# Working on a language idea

A sketch belongs here once there's an example worth coming back to, even if the syntax is wide
open. Start with what someone wants to write. Show what happens today, the smallest alternative
and a case that could change our minds. Mark speculative code clearly.

- **Explore** alternatives in one file per question. Keep the strongest objection alive.
- **Propose** a rule when you can predict its behavior on the hard examples. Record remaining
  choices and the experiment that would settle them. Agreement on a direction leaves syntax open.
- **Ship** the behavior with tests, examples and a reference page. Remove the parts now covered
  there. Keep a smaller sketch only if a real question remains.
- **Retire** a rejected or abandoned sketch. Git keeps the history. Save a short decision in
  `docs/decisions/` only when losing the reason would invite a costly repeat mistake. Include the
  constraint, rejected alternative and what would justify revisiting it. Create that directory
  with the first such decision.

Treat every sketch as revisable. Check the implementation before relying on a claim. Readers of
the site and `nieve docs` should see shipping behavior. Keep proposals out of both.

Keep reusable comparisons and sources in [Inspirations](../inspirations/README.md). Link to
the relevant question from a sketch so the source can survive the sketch's retirement.
