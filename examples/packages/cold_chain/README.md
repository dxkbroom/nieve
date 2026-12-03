# Cold-chain handoff

A dispatcher is about to release a refrigerated trailer. The driver recorded a temperature, and a
loading-bay operator checked it with a calibrated probe. The trailer also has a seal sensor that an
inspector verifies by hand.

At bay twelve, the booking says 4 °C, the driver reports 5 °C, and the calibrated probe reads 3 °C.
The dispatch record uses the probe reading.

- [Trailer checks](src/loading/trailer.nv) use the same review rule for two kinds of observation.
  The checker infers `Int` from the temperature readings and `Bool` from the seal readings.
- [Dispatch](src/dispatch.nv) gets the verified loading temperature and uses `prefer_verified<Int>`
  to replace the preliminary booking reading.
- [The review rule](src/records/review.nv) requires both readings to have the same type. Passing a
  seal indication as the verified temperature produces a diagnostic on that argument.

Run `nieve check examples/packages/cold_chain` from the repository root. Hover on the two calls in
`trailer.nv` to see their different instantiated signatures. Go-to-definition on either call opens
the shared rule.
