# Isolate performance measurement from the application

**Goal:** the shipped Veranda contains no measurement code; measurement stays available as a
separate module behind one narrow interface.
**Status:** in progress

## Facts
- Measurement is compiled into the shipped binary: `desktop/src/{trace_sink,view_observation,event_correlation,paint}.rs`
  and `client/src/{observation,child_usage}.rs`, about 6,000 lines without their tests.
- Calls to it are spread over `desktop/src/{main,worker,navigation}.rs` and
  `client/src/{client,transport,ssh,sessions,local_fleet}.rs`.
- It is switched on by `SUBYARD_VERANDA_TRACE`, `SUBYARD_VERANDA_OBSERVATION_CONFIG` and
  `SUBYARD_VERANDA_CORRELATION_CONFIG`. The probes are `dev/measure-veranda.py` and `dev/e2e/`.
- Memory, CPU and start time can be measured from outside on the shipped binary. Only internal
  latencies, such as selection to paint, need code inside the application.

- No workflow turns internal traces on. The options `--trace-observations`, `--child-usage` and
  `--correlation-config` of the probes are for manual runs only.
- `client/src/child_usage.rs` also holds `OwnedChild`, which starts, stops and reaps the engine and SSH
  children. That part is the product and stays.

## Design
- Kept: four latencies that the release gates need, all measured in the desktop: selection to paint,
  local request to paint, owner event to paint, reconnect to a fresh fleet on screen. An event starts
  when the worker receives it from the client. Also the renderer and the display backend.
- Dropped: resource use of single children (measured from outside with a cgroup), matching of fixture
  events, cohorts and the ready file, and the receipts that travel through client results.
- The client crate has no measurement: its reads return plain values and its events carry no receipt.
- `desktop/src/probe.rs` is the only place the application calls: started, finished, discarded, and
  attaching to the window. Calls name the kind and the scope; the application stores no receipt.
  Without the feature it is an empty type with empty inline functions.
- The implementation is the crate `measurement/`, an optional dependency of the desktop behind the
  feature `measurement`. It knows nothing about the application's types, watches the frame clock
  itself and writes one private file after the application has ended.
- Must hold: no change in reads, generations, retries, focus, closing or cleanup; measurement never
  blocks, fails or ends the application; a start without a finish is reported as unknown, never as a
  latency; the file holds no names, paths or addresses; memory is bounded.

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
