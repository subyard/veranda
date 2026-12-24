# Veranda GTK desktop

This Linux shell links gtk4-rs and the existing native Rust client in one
GUI process. It displays the local owner and saved remote connections, host/yard
navigation, separate Host/Yard pages and a names-only project list with Code and
Shell actions. Selection preferences use the
client's private app-local store. Missing or unavailable saved selections fall back
to the local current yard. Saved remotes load on selection.

`Connect remote host` in the fleet navigator opens an inline workspace. Enter a
host or `user@host`, optionally `:port` (brackets for IPv6), and review the public
SSH fingerprint and native consequences. Explicit acceptance precedes SSH agent
authentication, exact product/RPC/capability negotiation, owner discovery and
registration. A changed key requires the separate selected-owner `Repair host
key` action and another public-fingerprint review; when OpenSSH reports a changed key,
the status names that action and the button is highlighted. Failed compatibility, changed
owner identity or stale metadata cannot replace a registration. The desktop never
reads or writes CLI registrations or handles private keys, passwords or tokens.

`Remove connection` deletes only the selected remote's saved connection, drafts and pinned
host key, after a confirmation that says so. The remote host and its yards are
unchanged. Unknown outcomes of that connection stay until dismissed.

Cancel revokes an unconsumed review or the provisional SSH child and prevents
registration when cancellation wins the native publication lock. If registration
has already committed, its confirmed result is displayed. Public-key assessment
uses the client's bounded SSH tools; cancellation waits for that assessment to
finish. One trust flow is active at a time; reply IDs and selection generations
fence late results. Native storage continues to enforce permissions/ACLs, atomic
writes, single-use consent, pin binding and stale baselines.

Refresh and native event hints trigger authoritative inventory reads. Event
payloads never replace inventory: a read invalidated while in flight is discarded
and refreshed, and returning to an owner refreshes its cached view. A failed read
remains explicit until Refresh or a native recovery hint. The status separates
Connecting, Refreshing and Reconnecting. A failed connection names the next action:
a changed host key, refused authentication, an unreachable host, no `yard` on the
owner and no local `yard` or `ssh` have their own messages, read from exit statuses
and fixed OpenSSH phrases; anything else stays generic, and the captured text is
never shown or logged. Automatic reconnects wait longer after each failure, up to
five minutes, and stop when only the user can fix the cause; Refresh starts afresh.
Navigation stays disabled until initial selection restoration finishes. Reads and
preference writes and trust operations run on a bounded worker outside the GTK thread. Closing the
window calls native shutdown and waits off-thread for the worker and owned
engine/SSH cleanup before allowing GTK to close. While an operation is submitted or
an owner still runs one, closing asks first: keep the window open, or cancel the operation and close
when its outcome is known. The transport sends the cancellation, ends the input and
waits up to 210 seconds, longer than the clean yard stop that an engine shields from
cancellation, before it terminates the engine. An outcome that stays unknown is
recorded as Unknown. Idle engines close within half a second. No timer polls the
owner while idle.

Navigator, action, project and yard rows are updated in place by key. Selecting,
refreshing and reconnecting keep their widgets, accessible objects, focus and scroll
position.

The navigator adds the owner's readiness facts to a yard name as text when there is
something to report: a security failure, findings, unknown checks, or an outdated or stale
check. Overview shows them with the time of the check, or that the yard is not checked yet.

## Owner pages and operation review

Host tabs are Overview, Yards, Sync, Diagnostics and Settings. Yard tabs are
Overview, Projects, Profiles, Diagnostics and Settings. Shell, copied shell
commands, project Code/Shell and host htop use native typed session descriptors.
Missing htop returns an owner error; the ordinary host Shell remains available.
Start, Stop, Reconcile and reported-preset named-yard creation prepare owner plans.
Creation targets an existing owner session; selecting an unknown yard never creates it.

Profiles show requested and effective `ENVIRONMENT_PROFILES`, selection presence,
owner reasons, source groups and layer provenance separately
from observed convergence: `current` is Applied, `changes-required` is Changes
required, `unknown` is Unknown and `not-applicable` is N/A. Checkboxes edit a
nonsecret draft; Review selection prepares a config plan. Provision is a separate
reviewed operation. Ordered whole-list drafts preserve hidden names, duplicates and
explicit empty selections across refresh and restart. Profile descriptions are not
provided by the owner. Settings display typed
availability, effective/default values, allowed scopes and provenance. Public
editable scalar values have scoped Set/Unset review; protected path/file/executable
values and credentials are excluded. Unknown setting types are read-only. Profile selection has its own surface.
Future enum values display as unknown in profiles, settings, yard kind/role, sync and
plan targets; unknown object members are ignored.

Host Sync has separate cached configuration Git and REDACTED credential sections.
Credential-free repository URLs prepare Connect Git plans; Pull, Push and Sync now
use the owner's existing config/keys exact plans. Reads never fetch Git. Credential
add/import/rotate and secret payloads are outside the desktop interface. Unknown automation policies
disable Connect, Pull, Push and Sync now and show the reason.

An operation review displays the owner's summary, confirmation policy, expiry,
consequences and exact steps including dependencies and verification. A plan with an unknown
target can still be confirmed because the confirmation choice comes from the closed
`confirmation` field. Execute consumes the native plan once; Discard releases it. Cancellation waits for an owner
outcome. Connection loss or interrupted execution remains Unknown, never success.
Definite pre-admission execution rejection is typed as Not submitted and releases
its interrupted-intent record; admitted work with transport loss remains Unknown.
The review text takes focus, so that it is read out, only if focus did not move since
the plan was requested; Execute never takes focus by itself.
The operation panel survives navigation. Review plans and trust capabilities are
never persisted or reused after restart.

Scoped nonsecret drafts and interrupted operation identifiers use a separate
bounded private `desktop.json`, keyed by connection, owner host ID and yard ID; a yard whose owner
sends no ID is keyed by its name. State in an older format is discarded. Native permission/ACL checks, atomic replacement
and a stale baseline prevent concurrent overwrite. Storage failure disables new
mutations until reopen. Each unknown outcome stays in the operation panel
until the user dismisses it; dismissing never retries, and a retry needs an
authoritative refresh and a fresh plan. At 32 unknown outcomes one must be dismissed
before another operation starts. Draft text uses GTK text widgets, including
multiline and Unicode values, and survives tab/scope changes, Refresh and restart.
Same-selection background reads retain editor widgets and buffers while updating
authoritative labels and mutation gates in place. Deliberate navigation may rebuild
forms. A removed focused setting stays visibly Unavailable until focus leaves.
Reads, preparation, execution, cancellation, launch and draft writes run off GTK;
pending read/detail/state requests coalesce and owner commands have bounded admission.

## Build and focused checks

Use current stable Rust selected by [`rust-toolchain.toml`](../rust-toolchain.toml),
`pkg-config`, and system GTK4 development files
(`libgtk-4-dev` on Debian/Ubuntu). The desktop needs GTK 4.10 or newer;
Ubuntu 24.04 has 4.14. Build output stays outside the source directory:

```sh
CARGO_TARGET_DIR=.build/veranda-desktop cargo test --manifest-path desktop/Cargo.toml --locked
CARGO_TARGET_DIR=.build/veranda-desktop cargo build --manifest-path desktop/Cargo.toml --locked
```

Default tests run without a display. The window, navigator, sync safety and opt-in paint adapter
regressions are explicitly ignored there and run separately on Linux with `xvfb`
and `xauth` installed:

```sh
fixture_root="$(mktemp -d /tmp/veranda-gtk-widgets.XXXXXX)"
chmod 0700 "$fixture_root"
trap 'rm -rf -- "$fixture_root"' EXIT
install -d -m 0700 "$fixture_root/runtime"
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda \
  navigation::tests::rebuilt_selection_is_visible_without_stealing_or_stale_callbacks \
  -- --ignored --exact --test-threads=1
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda \
  pages::tests::unknown_automation_disables_sync_actions_and_explains_why \
  -- --ignored --exact --test-threads=1
GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" \
  XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  cargo test --manifest-path desktop/Cargo.toml --locked --lib \
  paint::tests::adapter_tracks_real_child_frames_and_cancels_owned_lifetimes \
  -- --ignored --exact --test-threads=1
checks="$(cargo test --manifest-path desktop/Cargo.toml --locked --bin veranda --no-run --message-format=json |
  python3 -c 'import json, sys; print([v["executable"] for v in map(json.loads, sys.stdin) if v.get("executable")][-1])')"
for check in \
  refreshes_and_selection_keep_rows_buttons_focus_and_scroll \
  a_refresh_without_changes_keeps_every_widget_and_reads_details_once \
  a_plan_takes_focus_only_if_it_did_not_move_and_never_on_a_button \
  rows_and_plans_follow_the_yard_and_not_its_name \
  closing_during_an_operation_asks_and_records_the_real_outcome \
  unknown_outcomes_wait_for_dismissal_and_a_removed_remote_is_forgotten; do
  GDK_BACKEND=x11 GSK_RENDERER=cairo TMPDIR="$fixture_root" HOME="$fixture_root" \
    XDG_RUNTIME_DIR="$fixture_root/runtime" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
    "$checks" "window_tests::$check" --ignored --exact --test-threads=1
done
```

The window checks open the real window with a synthetic owner and tools in their own
directory. Each runs in its own process.

This private display and Cairo renderer belong only to the widget check; resource
measurements use their own renderer and lifecycle policy. CI runs both the default
headless tests and these explicit widget checks. The paint adapter accepts a
complete represented batch for each caller-authorized revision; callers must merge
still-covered original starts before applying a newer revision. It records actual
snapshot plus matching GTK after-paint, not compositor presentation. The application
does not enable this instrumentation or write measurement files by default.

For an explicitly observed run, set `SUBYARD_VERANDA_TRACE` to a new absolute
output filename in an existing directory owned by the current user with exact
mode `0700`. Every ancestor must be a real directory, with no symlinks or `..`
components. The Linux sink creates a new regular file with exact mode `0600`;
it never replaces an existing output. No parent directories are created.
`--version` returns before reading this variable or initializing observation,
GTK, the store or owner connections.

The run owns one observation context across activations, with distinct opaque
view ordinals. After `app.run` returns, the ledger seals atomically, retires all
pending starts as UNKNOWN, and writes only bounded scalar counts, receipt/part
cohorts and frame timings. Subsequent callbacks and drops cannot change that
snapshot. Actual matching Worker `Closed` updates are counted separately from
activations. They do not prove detached monitor/read/execute producers drained:
producer quiescence remains UNKNOWN. Zero, partial or unsuccessful run lifecycles
are UNKNOWN. The pending/phase/terminal bounds remain 2048/8192/8192; the encoded
file has a separate 8 MiB limit, not a completeness guarantee.

Missing, unsafe, incomplete or failed output is UNKNOWN for measurement consumers.
An opt-in write failure emits only `Veranda trace: UNKNOWN`, without the output
path or underlying error; consumers must retain that outcome with the file. This
instrumentation does not change the application exit status or owner cleanup.
Snapshot plus matching after-paint is measured, not compositor presentation.

For raw owning-child accounting, set `SUBYARD_VERANDA_OBSERVATION_CONFIG` with
the trace output to a private schema `3` configuration:
`{"schema":3,"child_usage":{"capacity":8192},"correlation":null}`.
The existing private-FD rules apply. This is mutually exclusive with
`SUBYARD_VERANDA_CORRELATION_CONFIG`; an optional `correlation` object contains
the existing offers, cohorts and ready destination without an inner schema.
The requested schema `3` trace retains bounded raw kernel rusage and owning
spawn/wait metadata. Checked interval starts round down and terminal endpoints
round up; missing, unsupported, dropped or unfinished observations remain
UNKNOWN. Rust-relative and Python monotonic clocks are separate domains.
No mixed-clock peak, descendant closure, resource budget or savings is implied.
The default unset path and plain schema `1`/correlation schema `2` stay separate.

For fixture event correlation, also set `SUBYARD_VERANDA_CORRELATION_CONFIG` to
a private immutable JSON file before starting the GUI. It uses schema `2` with
only `schema`, `offers`, `cohorts` and `ready`: offers contain `offer`, `action`
and the exact actual source URI; cohorts contain an opaque `ordinal`, expected
`owner`, optional `connection` and optional `yard`. The readiness destination is
an absent absolute leaf in an existing owned `0700` directory. Configuration is
bounded to 512 KiB, 2048 unique offers and 64 unique cohort targets, and must be
an owned single-link regular `0600` file with no symlink ancestors. Private
identities and URI mappings are never exported. The variable is ignored without
the trace opt-in; `--version` precedes both environment lookups.

Successful current typed reads bind actual context/source ordinals through the
existing View guards. Cache identifies a source without claiming an RPC or event
coverage. After every expected role is bound, one owned background thread freezes
the table and atomically publishes a scalar acknowledgement without replacing an
existing leaf. Stale, unsafe or failed publication remains UNKNOWN. After app.run,
the run finishes that thread, seals observation and writes schema `2`, including
the independent writer outcome, Cold/Warming/Frozen phase, scalar bindings and
the original same-clock freeze time. The plain trace remains schema `1`.
Owner contradictions and later source allocation make final qualification
UNKNOWN; source ordinals are not logical Owner identities. Readiness establishes
neither complete event coverage nor paint, resource or latency acceptance.

The selection/error model and worker can also compile without GTK development files:

```sh
CARGO_TARGET_DIR=.build/veranda-desktop cargo test --manifest-path desktop/Cargo.toml --locked --no-default-features
```

For a development launch, put a released engine from the
[engine lock](../docs/development.md#contract-and-engines) on PATH:

```sh
engine="$(python3 dev/fetch-engines.py | tail -n 1)"
PATH="$(dirname "${engine#*=}"):$PATH" .build/veranda-desktop/debug/veranda
```

A GUI admits an engine by [engine admission](../docs/development.md#engine-admission): protocol
range, required capabilities and the minimum contract revision. Incompatible engines remain errors;
the shell does not parse CLI output or provide a compatibility bypass. App data
uses `$XDG_DATA_HOME/subyard/veranda`, falling back to
`$HOME/.local/share/subyard/veranda`.

## Disposable X11 and Wayland SHORT

`wayland-short.py GUI_ELF ENGINE_ELF` runs only as an unprivileged user on a disposable
machine: a GitHub-hosted runner (`GITHUB_ACTIONS=true` and `RUNNER_ENVIRONMENT=github-hosted`)
or an allocated Subyard E2E VM (`SUBYARD_E2E_VM=1`). `ENGINE_ELF` is `bin/yard-engine` of a
released runtime that `dev/fetch-engines.py --release VERSION DIR` staged with its release
assets; the GUI starts that runtime's `bin/yard`. It reuses typed owner-inventory,
process-identity and cleanup helpers. It installs its dependencies, prepares
20 configured **NOT_CREATED** yards with 200 actual project records, then runs a
same-build GUI lifetime. X11 is the primary operating scenario: add `--x11` for a
private Xvfb display with Openbox and XTEST input through `xdotool`. The existing
default runs Wayland on labwc headless/Pixman with `wtype`; both backends require
their own native result. AT-SPI only reads accessibility. Physical Refresh,
Projects selection and close are checked. A new inventory
observation and ten visible project names are checked before natural GUI close,
observed child death and fixture cleanup. Configured records do not establish
container start/provision lifecycle. A captured screenshot is separate from any
latency or resource measurement.
The X11 driver verifies that its one visible window belongs to the exact owned
GUI PID before activation and each key or text event, and verifies the active
window again after activation. It does not use
accessibility actions or synthetic window-directed key events. Both X11 and Wayland support `--remote` and `--remote --ui`;
text uses their native keyboard injection tools. Each result identifies its backend, screenshot, original
GUI exit and observed process identities.
Add `--trace-observations` for a separate per-lifecycle sealed trace from the
actual GUI. The helper gives only that GUI a unique absent output filename in
its owned private directory; drivers, services and SSH fixtures remain unobserved.
Collection occurs after the original successful natural close, before fixture
state removal. The result retains traces separately from logs/screenshots and
checks the scalar schema, ownership/modes and the fixed UNKNOWN-output marker.
At least one original GUI request must have accepted whole coverage and an actual
snapshot/matching-after-paint terminal. Retired UNKNOWN starts remain visible;
producer quiescence UNKNOWN is not a cleanup failure. This opt-in establishes
neither event latency nor p95/resource acceptance. Missing, unsafe, malformed,
duplicate or unproven-paint output fails trace evidence independently of input
and GUI outcomes; the original workload and close deadlines do not change.
Add `--child-usage` with `--trace-observations` to request schema `3` and record
the actual GUI leader through the same owning Python capture/wait boundary.
Services, driver and compositor are outside that ledger. This is raw accounting,
not family/resource acceptance. The normal resource measurement loop is not
connected to this new trace mode yet.

With `--trace-observations`, `--correlation-config FILE` accepts a private schema2
template containing only `schema`, `offers` and `cohorts`. The helper authors a
separate private runtime configuration and absent ready/trace leaves for each GUI
lifetime; it does not forward the configuration to drivers or services. Its
bounded `wait_ready` handshake can gate a future producer, but this helper does
not launch a burst. A matching final context, freeze table and successful writer
outcome are still mandatory after natural GUI exit: a visible acknowledgement
alone cannot qualify a run, including a later publication/stop failure.
Connect requires the actual owned panel title and unique focused editable destination
before physical text and Return. Editor continuity compares the same visible typed
editor's text, caret and selection while Refresh has focus, before any return-focus
navigation: [GTK keyboard refocus can select all entry text](https://github.com/GNOME/gtk/blob/4.18.6/gtk/gtktext.c#L3229-L3249).

For a focused local diagnosis, use `wayland-short.py GUI ENGINE --x11
--profile-diagnostic` on a disposable machine.
This diagnostic runs one configured-fleet GTK lifetime through the same physical
Profiles → Review profile selection → Discard plan sequence as `--remote --ui`,
then closes naturally. It excludes SSH onboarding and restoration and establishes
no acceptance or timing result. Its local workload budget stays 90 seconds.
The existing full remote UI workload and its 600-second per-lifetime budget are
unchanged. The input driver keeps at most 512 cached progress records on stdout
and atomically replaces one private checkpoint of at most 1024 bytes afterward.
The watchdog retains that last checkpoint before attempting a screenshot;
checkpoint, screenshot and primary timeout outcomes remain separate. Neither
progress writer performs accessibility queries or retains UI text or typed data.
X11 watchdog capture requires exactly one visible window of the owned GUI PID;
hidden auxiliary windows do not count toward that visible singleton.

[`dev/e2e/veranda-short.sh GUI ENGINE_VERSION [OPTIONS...]`](../dev/e2e/veranda-short.sh) is the
lane entrypoint. [`.github/workflows/e2e.yml`](../.github/workflows/e2e.yml) runs it on hosted
runners after [`dev/ci/prepare-runner.sh`](../dev/ci/prepare-runner.sh); see
[Physical lanes](../docs/development.md#physical-lanes). It refuses other machines, and changes
the host: never run it on a development machine. It stages the locked release assets of
`ENGINE_VERSION` from [`dev/engines.json`](../dev/engines.json), runs the release's Phase 1
installer `scripts/01-install-incus.sh`, which installs Incus and enrolls the operator, and then
starts the whole helper in a fresh session that holds the new group, with an independent copy
of the GUI, the staged engine and its own options. Running the helper directly can fail with
Incus socket permission denied. Platform preparation installs the staged runtime archive
under the disposable fixture state with the release installer
`subyard-install-runtime-release.sh`, which must equal the archive's own copy, and runs its
supported `migrate --yes` boundary before `init`. The installed engine must match the staged
engine bytes. The fixture removes its isolated runtime with the rest of its owned state.
The lanes are `x11` (`--x11`), `wayland` (no option), `x11-remote-ui` (`--x11 --remote --ui`)
and `wayland-ime` (`--ime`). `--remote` uses [`dev/e2e/loopback-sshd.sh`](../dev/e2e/loopback-sshd.sh).
Add `--remote` to run three same-build lifetimes against an isolated real loopback
SSH server and system SSH agent with synthetic keys on the disposable VM. This
checks first-key decline/accept, compatible owner discovery, cancellation during
an authenticated but blocked RPC negotiation, remote Refresh, saved owner/yard/tab
restoration, local selection restoration and a separate replacement-key Repair.
It checks private metadata and natural death of observed GUI/engine/SSH identities.
The SSH fixture routes to a separate configured owner environment on the same VM;
it establishes actual SSH/RPC use, not inter-host network recovery. Every dependent
stage stops on its first failure. Trust and connected-fleet screenshots are UI
evidence only. Add `--ui` for focused keyboard-driven typed Profiles plan/discard, Host Sync
metadata, Unicode named-yard draft and draft restoration checks on the same
remote candidate. These remain tests to run, not native proof from unit checks.
The helper does not measure resource/latency budgets, create running
yards or establish full UX/IME/platform/package behavior.
Each input lifetime has a fixed functional workload watchdog: 90 seconds locally,
360 seconds with `--remote`, and 600 seconds with `--remote --ui`. The expanded
SSH/UI scenarios include many guarded observations and physical steps. These are
test completion bounds, not product responsiveness limits; individual read, wait,
key and natural-close deadlines remain separate and unchanged.
The client does not retain each engine/SSH child's original wait status; observed
identity death after app-directed shutdown must not be reported as a child exit0.

`--prepared-assets` is not ported: it bound the runtime to helpers built from Subyard source
and an exported container image, and `wayland-short.py` refuses it. Every lifetime installs the
staged release assets and downloads the base image.

## Linux GTK ordinary resource baseline

The existing resource sampler has an explicit `--gtk` path for the current desktop. It is not
ported to hosted runners yet: `veranda-wayland-resources.py` and
`dev/e2e/veranda-memory-research.py` still require a leased `android-test` VM, and no workflow
runs them. Their engine argument is `bin/yard-engine` of a runtime staged with
`python3 dev/fetch-engines.py --release VERSION DIR`, as for the SHORT.
Its owning VM helper keeps the authentic same-candidate installed release preparation
above, including installed-engine byte equality and migration readiness. Use a fresh
8 GiB `android-test` VM for each backend, canonical product Incus Phase1 preparation,
and a fresh unprivileged group session for the **whole helper**, as in the SHORT recipe.
First run the one-launch prerequisite (explicit staged package and current engine):

```sh
python3 dev/e2e/veranda-wayland-resources.py /absolute/candidate.deb /absolute/DIR/runtime/bin/yard-engine --gtk --x11 --short
```

After its review, omit `--short` for 30 fresh app starts, then 30 seconds of settling
and 120 seconds idle in each acknowledged visible/minimized state. For Wayland omit
`--x11`; use another fresh VM, rather than inheriting the first platform teardown.
The one-launch result is `incomplete` for resource acceptance, even when its native
prerequisite succeeds. Over-limit complete measurements fail after retaining metrics.
Targets and hard limits follow the [resource budgets](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/control-plane-architecture.md#veranda-resource-budgets).

Current GTK readiness observes exact PID/UID/start/executable and a complete bounded
owned AT-SPI tree: Connected, the actual default body heading and selected navigation
row, 20 configured yard rows, the default 10-project Overview summary and enabled Refresh.
Incomplete trees are discarded and retried under one startup deadline; foreign nodes,
ambiguous apps and tree limits fail. A healthy configured owner cannot pass with an error
screen. The 200 loaded projects are bound to real `owner.inventory` preflight and the
existing typed client conversion; this does **not** claim 200 simultaneously rendered
project widgets, or the ten project-name widgets hidden behind Projects. The physical
SHORT owns that separate names/navigation check.

Startup means the first controllable accessibility fleet boundary, **not paint**.
Read-only AT-SPI/proc observation and command latency add measured startup overhead and
sampling gaps; observer/compositor processes are outside app sums, while GUI work answering
accessibility requests is included. RSS/PSS/CPU retain simultaneous GUI/local-Go/owned-SSH
accounting; current mean CPU includes the final post-state-query sample before its matching
elapsed endpoint, and sampled idle maxima include baseline/final endpoints. Historical
receipts retain their original accounting. Peaks are sampled maxima, not continuous
peak proof. Missing/partial metrics
cannot PASS. The sampler closes its observed app tree through owned cleanup after each
launch; natural close remains a separate SHORT assertion.

Add `--child-usage` to request per-launch schema `3` app traces and the owning
Python GUI-child usage record. Optional `--correlation-config /absolute/private.json`
also performs the existing one-shot live readiness handshake after warmup, within
the original readiness deadline; it starts no event producer. The resource loop
uses the same private collector and strict validators as SHORT. Each launch gets
a separate initially absent trace destination. Collection follows an owned-window
natural close request and the original wait; refusal or timeout retains the
existing process cleanup fallback and reports trace `UNKNOWN`. Valid partial raw
records survive incomplete direct-child coverage, with the requested measurement
still `UNKNOWN` and the original GUI result recorded separately.

Schema `3` may also record the naturally mapped GTK native renderer and surface as
fixed Cairo/GL/Vulkan/Other/Unknown and Wayland/X11/Unknown enums. Missing observations
remain unknown. These class observations do not establish hardware acceleration.
Rust-relative and Python monotonic intervals remain separate coordinates; the raw
records establish no combined family peak or resource-budget result.

The fixture uses a private bus and owned Xvfb/Openbox at 1920×1080, or labwc/Pixman at
1920×1080@60 Hz, scale 1. X11 refresh rate is unmeasured. Resource children use the shipping GTK default/auto renderer with `GSK_RENDERER` unset,
recorded separately from the known compositor renderer and runtime packages. [`GSK_DEBUG=renderer`](https://sources.debian.org/src/gtk4/4.18.6%2Bds-2/gsk/gskrenderer.c/)
logs successful renderer/surface class pairs privately; per-launch
metrics retain distinct successful surfaces and report unknown when main-surface evidence
is missing/ambiguous/truncated. This instrumentation adds disclosed startup overhead and
does not prove hardware acceleration. Functional SHORT's explicit
Cairo selection remains separate. Window state is acknowledged
through exact-PID Openbox EWMH or singleton labwc foreign-toplevel state, not inferred from
sleep. No AT-SPI action/focus/text mutation is used. The historical explicit-binary
marker/WebKit research path remains available without `--gtk`, labelled separately.
Stress/event bursts, continuous refresh peaks, switch/snapshot/event-to-paint, recovery,
inactive/occluded states and package lifecycle are separate unmet gates; this ordinary
baseline does not promote them to PASS.

## Local GTK IBus composition probe

For a focused Wayland navigation diagnostic, the SHORT also accepts
`--remote --owner-focus` with the normal GUI and engine inputs.
It uses real SSH onboarding and product trust storage, saves Local/default/Projects,
closes naturally, then restores that context and navigates to the saved remote owner.
These two lifetimes are diagnostic only. After a strict focus rejection it records
at most one fresh observation within the same remaining observation deadline,
sends no further input, and retains the original failure even if focus converges.
Focused role/PID and actual parent relations are recorded as bounded opaque scalars;
missing relations remain unknown. The local `--owner-focus` mode is unchanged.

The SHORT's optional `--ime` mode is separate from `--remote --ui`: it runs two
local GUI lifetimes against the same genuine owner, without repeating SSH flows.
It adds `libglib2.0-bin` (the `gsettings` provider), `ibus`, `ibus-hangul`,
`ibus-gtk4` and `fonts-noto-cjk` only in this mode.
The fixture owns a foreground IBus daemon on a private address and bus, with
private HOME/XDG and keyfile settings; it records installed package/input hashes,
including the `gsettings` executable,
selects the `hangul` engine and verifies the two-set, initial-Latin, syllable-preedit
settings by readback. `GTK_IM_MODULE=ibus` explicitly tests the GTK module, including
on Wayland; it does not establish compositor-native input-method support.

In the actual local owner's Yard name editor, physical Shift+Space, `r`, `k`,
Shift+Space should compose ㄱ → 가 and commit U+AC00. No Hangul text injection,
clipboard, accessibility action or owner operation supplies that syllable.
Committed AT-SPI text must remain empty and the exact local-owner draft empty
or absent during both preedit capture stages; after commit both must equal U+AC00. The GUI
closes naturally and a second process must restore the same scoped draft/text.
The fixture captures `ime-preedit-consonant.png`, `ime-preedit-syllable.png` and
`ime-committed.png`; those are observations for separate native inspection.
GTK 4.18.6 keeps [preedit and committed text separate](https://github.com/GNOME/gtk/blob/4.18.6/gtk/gtktext.c#L4192-L4227); the [Entry AT-SPI getter](https://github.com/GNOME/gtk/blob/4.18.6/gtk/a11y/gtkatspitext.c#L486-L509) reads committed text.
Logical text/draft equality does not prove visible preedit, fonts or painted pixels.
Existing lifecycle ownership, physical-input guards and 90-second local input
budgets remain in force; actual package/schema/module and keyboard composition
compatibility still require native validation.

## Linux GTK package preparation

`python3 dev/package-veranda.py --version MAJOR.MINOR.PATCH` builds a separate
`subyard-veranda_<version>_<arch>.deb` with current stable Rust, locked dependencies and an
optimized, stripped native artifact. The required stable version is the shared
Yard/Veranda product version, passed to the native client through
`VERANDA_PRODUCT_VERSION`; internal Cargo package versions remain unchanged.
The builder explicitly selects `+stable` regardless of its working directory or
`RUSTUP_TOOLCHAIN` override and records the actual compiler version in package provenance.
This builder leaves core bootstrap, runtime packaging and CLI updates independent.

Native Linux amd64/arm64 preparation requires the Rust toolchain, GTK4 development
SDK, pkg-config, Debian packaging tools, desktop-file-utils and AppStream. Optional
`--sdk-root` and `--sdk-debs` take an extracted published Debian SDK and its original
DEBs; dependency derivation uses their real symbol/shlibs metadata without installing
packages. Missing metadata stops preparation. No private patched dependencies are used.
Outputs and Cargo target cache default to `.build/veranda-package/`.
Output paths are checked canonically before writes; parent traversal and symlink
aliases are rejected. Owning Rust source/manifest/notice paths must have ordinary
parents, and actual Cargo dep-info must refer to inventoried public inputs or
generated outputs inside the selected target cache. Ignored source inputs cannot
silently escape the provenance inventory.

The DEB contains only the GUI, `org.subyard.Veranda` desktop/icon/AppStream assets,
root MIT license, actual resolved Rust dependency notices and sanitized build metadata.
Files/directories have fixed modes and root package ownership. System shared-library
dependencies come from dpkg-shlibdeps; openssh-client supplies the system SSH transport
and agent tools. GTK/GLib and their transitive OS packages are system dependencies,
excluded from the GUI payload. Yard/Incus/runtime are not bundled. Local owners need
Yard installed separately; remote owners need a Subyard release in the
[admitted release](../docs/development.md#engine-admission) and an existing system SSH agent. VS Code, supported external terminals and host htop are
optional external session tools; native availability checks report missing tools.

Detached SHA256, manifest and provenance bind the DEB/ELF, version, dependencies,
locked build metadata and actual public source paths/bytes/modes, including dirty and
untracked inputs. They contain no environment dump, private files or cache absolute
paths. `python3 dev/check-veranda-package.py <deb> --runtime-version` validates the
real package without installing, including headless `--version` without GTK/owner/store
initialization; native shared libraries must be available for that optional check.
Manifest metrics separate compressed GUI bytes, regular-file payload bytes and Debian
Installed-Size from engine/system dependencies. Clean-machine dependency download/disk
costs require actual install evidence; a package build supplies no such measurement.

`dev/e2e/veranda-package.sh <baseline.deb> <candidate.deb>` is an install/upgrade/rollback
helper for allocated VMs or disposable GitHub-hosted runners. VMs require `SUBYARD_E2E_VM=1`
and `/run/subyard-e2e-lease.json`; hosted runners require both `GITHUB_ACTIONS=true` and
`RUNNER_ENVIRONMENT=github-hosted`. It accepts validated ascending stable versions, checks
CLI bytes and `$XDG_DATA_HOME/subyard/veranda` preservation, accounts for incremental
OS dependencies and observes actual GTK accessibility readiness plus natural close and
observed owned-child cleanup. Its readiness outcome may be a fleet or actionable owner
error; it does not establish complete owner/session/IME/resource acceptance. Native
clean-machine lifecycle, crash/recovery, platform, signing and release gates remain open.
The normal apt install/upgrade/rollback sequence and dependency cost snapshots finish
before any GUI test tools are installed, so GTK libraries also used by Openbox/GI/AT-SPI
remain ordinary GUI costs. Metrics distinguish cumulative dependencies since that clean
baseline, newly added packages per phase and the phase's OS installed-size change;
rollback may retain upgrade dependencies. Fixture-only tools are then installed for a
second install/upgrade/rollback sequence that checks physical GTK launch/close. Its
warm-cache apt logs are separate and cannot stand in for clean-machine download costs.
On X11 each launch waits until Openbox owns `WM_S0` and its live `_NET_SUPPORTING_WM_CHECK`
window, then the driver waits until the app's single window is in `_NET_CLIENT_LIST` and is
`_NET_ACTIVE_WINDOW` before Alt+F4, repeated until the app shows that it is closing or exits.
Xvfb and Openbox readiness and the app's exit are waited for while their processes keep working
(faults, CPU time, reads), failing after a stall or a 60-second hang guard, because the first
start on a fresh runner reads a cold image disk. A failed GTK phase prints the launcher log and
the Xvfb, Openbox, driver and app stderr tails; the CI job uploads the fixture's top-level logs.
The `native.yml` package job builds and checks both fixture versions before running this helper
on Ubuntu 24.04 amd64. Its preinstalled build SDK makes dependency metrics unsuitable for
clean-machine cost acceptance.

For a separate fresh-VM Wayland package lifecycle (refused on hosted runners), use the optional prefix
`dev/e2e/veranda-package.sh --wayland <baseline.deb> <candidate.deb>`; omitting it
retains X11. Both functional GTK paths force Cairo. The Wayland compositor is
owned headless Labwc/Pixman with Xwayland disabled, initially empty before each
launch; window attribution is subsequent singleton `org.subyard.Veranda` app-ID,
not exact PID identity (the protocol has no PID query). These checks do not supply
default-renderer/resource or connected-owner acceptance.
