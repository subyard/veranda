# Isolate performance measurement from the application

**Goal:** the shipped Veranda contains no measurement code; measurement stays available as a
separate module behind one narrow interface.
**Status:** not started

## Facts
- Measurement is compiled into the shipped binary: `desktop/src/{trace_sink,view_observation,event_correlation,paint}.rs`
  and `client/src/{observation,child_usage}.rs`, about 6,000 lines without their tests.
- Calls to it are spread over `desktop/src/{main,worker,navigation}.rs` and
  `client/src/{client,transport,ssh,sessions,local_fleet}.rs`.
- It is switched on by `VERANDA_TRACE`, `VERANDA_OBSERVATION_CONFIG` and
  `VERANDA_CORRELATION_CONFIG`. The probes are `dev/measure-veranda.py` and `dev/e2e/`.
- Memory, CPU and start time can be measured from outside on the shipped binary. Only internal
  latencies, such as selection to paint, need code inside the application.

## Steps
1. [ ] List which measurements the probes and lanes really use; drop the rest.
2. [ ] Put one small interface between the application and measurement: started, finished,
   discarded, painted. The default implementation does nothing.
3. [ ] Move the implementation into its own crate, enabled by a Cargo feature that is off by
   default. The environment variables have no effect in the shipped build.
4. [ ] Build and test both variants in CI; packages use the default one. A check fails if the
   default build links the measurement crate.
5. [ ] Update the probes, `docs/development.md` and the measurement steps of
   [p2-linux-release-gates.md](p2-linux-release-gates.md).

## Acceptance
- The application behaves the same; its existing tests pass without changes to what they assert.
- External measurement works on the packaged binary, internal latencies on the measurement build.
- Best done before the window is rebuilt for the new design.
