# FuseVM fork

Vendored from [fusevm 0.26.7](https://crates.io/crates/fusevm/0.26.7)
([upstream](https://github.com/MenkeTechnologies/fusevm)). Licence: MIT (see
`LICENSE`).

## Changes from upstream 0.26.7

- **`Op::FuelCheck`** — first-class back-edge / function-entry fuel check.
  Decrements [`VM::fuel`] when set; at zero, sets a budget flag and parks
  (`VMResult::Halted`). Drivers use `take_budget`, refill fuel, and
  `clear_halt` to resume. Unlimited by default (`fuel == None`), so other
  frontends are unchanged.
- Tracing JIT aborts recording on `FuelCheck` (same class as channel parks).
  Interpreter `exec_op` remains the source of truth; native fuel lowering can
  land later without changing the opcode.

No other behavioural changes.
