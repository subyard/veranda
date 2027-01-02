# Development

Veranda is Subyard's graphical client. The Go engine owns domain rules and operations;
the [native Rust client](../client/) handles RPC, local/SSH connections and pinned host keys.

The desktop shell uses GTK4 through gtk4-rs, with the existing Rust client in the GUI process.
Framework research and comparative measurements are complete; the
[native framework comparison](veranda/native-framework-comparison.md) preserves the alternatives.
Native UI implementation and desktop packages are in progress. The historical GTK measurement
used a C frontend with a Rust bridge; it does not establish the final gtk4-rs footprint.
The [GTK desktop](../desktop/README.md) implements supported Host/Yard pages,
Connect/trust, typed sessions, owner exact-plan review and nonsecret persistent drafts.
Its implementation notes describe the precise scope and remaining checks; native
UI delivery and acceptance remain incomplete.

## Apps of the open yard

The worker reads `resource.list`, `integration.status` and `access.list` for the open Apps page.
The page shares the yard's settings and readiness reads. Local app detection is independent of
the host. Keep unknown answers separate from absence, including when a reader times out.

A switch or service start uses the newest reading begun after completion for the same host,
connection and yard. A repair keeps the normal operation checks even if it uses the start verb.
Disabling a tool removes the request for it. A dependency can keep the tool effective.

The operation shares its read with the open Apps page and can finish checking after navigation.
The same timer and retry schedule serve the page and the operation. While a change is unconfirmed,
allow five further reads after 0, 5, 15, 30 and 60 seconds. A later reading can revise the result
while it is displayed. Refresh in the result bar waits for a new read. Reopening Apps starts a new
read. During a refresh the heading marks earlier results while the rows retain their last
lines with controls disabled.

Create yard offers apps only when the host supports Apps. The creation plan sends one preset.
Chosen apps stay in memory with the creation until a read confirms the host, yard name
and new yard ID. A failed read leaves
the choices available for Refresh state. If another plan replaces the result or the result
is dismissed, use the first available host list read since completion to identify the yard.
An unknown power state does not prevent identification. The choices then belong to the
connection, host and yard identity. If the user stayed, open Apps once when the yard appears in the
navigator. The user starts the yard or turns on an app through its ordinary control and
review. Only a current reading showing an app running removes it from the notice.
Dismiss notice clears the remaining choices for that yard. Closing the window clears all
choices. See the [Apps design](tasks/design/apps.md).

## Native client checks

Host-free checks require Python 3 and stable Rust with Clippy/rustfmt (selected by
[`rust-toolchain.toml`](../rust-toolchain.toml)) for formatting, Clippy and tests:

```sh
python3 dev/check-veranda.py
```

This is the shared local and CI entrypoint. It runs the Python runner contract and
Linux probe, memory-accounting, packaging, Cargo cache and E2E helper tests (the memory evidence
and SHORT helpers) first, stopping on a failed prerequisite. On Linux it then checks the
[contract mirror](#contract-and-engines). Formatting,
Clippy and native tests follow in order, reporting all independent Rust failures. Use
`python3 dev/check-veranda.py --rust-only` to skip the Python prerequisites and the contract
check. The GTK desktop has its own checks in [desktop/README.md](../desktop/README.md); CI runs
both in `.github/workflows/native.yml`, and the GTK job also runs the release GUI self-tests with
the system Python, which has PyGObject and AT-SPI.

The [measurement build](../desktop/README.md#measurement-build) is the only one that contains
measurement code. That job also lints and tests it, and `dev/check-shipped-desktop.sh` fails if the
default desktop links the crate. `dev/check-veranda-package.py` fails if a package contains it.

## Contract and engines

[`dev/engines.json`](../dev/engines.json) pins what Veranda is tested against:

- `engines`: released Subyard engines, by version and the SHA-256 of the runtime archive
  `subyard-VERSION-linux-ARCH.tar.gz` per architecture. `dev/fetch-engines.py` downloads and
  verifies them into `.build/engines/VERSION-linux-ARCH-DIGEST/` and prints `VERSION=PATH` for
  each. On Linux the native tests start each one with `bin/yard rpc --stdio` and negotiate with
  the client; `dev/check-veranda.py` passes them in `VERANDA_TEST_ENGINES`, which a direct
  `cargo test` on Linux needs too. If the download fails, the other tests still run and the
  check fails.
- `contract.ref`: the Subyard commit or tag whose `api/yard-rpc/v1` the mirror in
  [`contract/yard-rpc/v1/`](../contract/yard-rpc/v1/) must equal byte for byte.
  `dev/check-contract.py` compares them; the mirror is never edited by hand.

The resource probe `dev/measure-veranda.py` takes Subyard's shipped config and tools from
`VERANDA_SUBYARD_ROOT`: a Subyard checkout or an extracted engine from `.build/engines/`.

To move to a new Subyard release, take its runtime archive digests from the release page and update
`dev/engines.json`: the former current release becomes the previous one, and the one before it is
dropped. Copy `api/yard-rpc/v1` of the new ref into the mirror and set `contract.revision` in
`compatibility.json`. Add the first release of a new revision to `RELEASES` in
`client/src/functions.rs`; the client does not compile without it. Set `contract.minimumRevision` and
`contract.minimumRelease` in `compatibility.json`, and `CONTRACT_MINIMUM` and `MINIMUM_RELEASE` in
`client/src/compatibility.rs`, to the revision and version of the previous release, and `refusedEngine`
to a release with a lower revision. Run `python3 dev/generate-vocabulary.py` and the
checks.

## Physical lanes

[`.github/workflows/e2e.yml`](../.github/workflows/e2e.yml) runs the GTK desktop scenarios of
[`desktop/wayland-short.py`](../desktop/README.md#disposable-x11-and-wayland-short) on disposable
hosted runners against released engines from `dev/engines.json`. A build job builds the GUI; each
lane job prepares the runner with `dev/ci/prepare-runner.sh` and runs
`dev/e2e/veranda-short.sh`, which stages the release assets with
`dev/fetch-engines.py --release`, installs Incus with the release's Phase 1 installer and runs the
scenario. The GUI lanes change the host, so they run only in CI, never locally. The default lanes run on
every pull request, daily and by dispatch.

| Lane | Engine | `wayland-short.py` options | Runs |
| --- | --- | --- | --- |
| `x11` | current (newest in `dev/engines.json`) | `--x11` | pull request, daily, dispatch |
| `wayland` | current | none | pull request, daily, dispatch |
| `x11-previous` | previous release (oldest in `dev/engines.json`) | `--x11` | pull request, daily, dispatch |
| `release-gui` | current, plus the separate refused release | GTK engine admission and exact refusal text | pull request, daily, dispatch |
| `remote` | current and previous (when distinct) | GUI-free SSH trust and discovery | pull request, daily, dispatch |
| `x11-remote-ui` | current | `--x11 --remote --ui` | dispatch |
| `wayland-ime` | current | `--ime` | dispatch |

GitHub dispatches only workflows that exist on the default branch, so dispatch works once
`e2e.yml` is on `master`. Then name the lanes, space-separated; without `-f lanes` the default
ones run:

```sh
gh workflow run e2e.yml --ref BRANCH -f lanes='x11-remote-ui wayland-ime'
```

The `release-gui` lane shares the GTK build and runner preparation, then runs
`/usr/bin/python3 dev/e2e/veranda-release-gui.py --admission GUI ENGINE_VERSION`. It stages
verified release archives and uses an isolated Xvfb display and session bus, with a configured
fleet that needs no running containers. The current engine must connect; `refusedEngine` in
`dev/engines.json` must show the exact text that names the needed release and no buttons that change something.
The admitted engine must show its 20 yards, the sections and `More actions`.
The separate refused lock does not participate in current/previous selection. On failure it
uploads private logs, negotiation records and screenshots as `e2e-release-gui-VERSION`.
The `--growth` and `--wayland-growth` measurement modes need a prepared disposable Debian 13 VM
with Weston 14 and four CPUs. No workflow or script here prepares one.

Each SHORT GUI lane uploads its evidence as the artifact `e2e-LANE-VERSION`: `result.json`, the logs and
screenshots, and the full log `short.log`.

The `remote` lane runs `dev/e2e/veranda-remote.sh ENGINE_VERSION` independently of the GUI build.
It installs the staged runtime in private fixture state and checks system-agent SSH, typed trust,
pinned keys, changed-key refusal and owner discovery. A second `sshd` without a forced command checks
that the engine is found only in `~/.local/bin` of a private home, over SSH and locally. It needs OpenSSH server/client and Rust;
it makes no system changes. On failure it uploads private fixture logs as `e2e-LANE-VERSION`.

## Delivery gates

Linux supports local and remote Linux owners. Windows and macOS are remote clients.
Remote connections use the system SSH client and an existing SSH agent. Veranda admits
owners by [engine admission](#engine-admission).

Before shipping the native UI, complete UI/accessibility, resource, packaging and platform
acceptance. The [UX contract](veranda/README.md) and
[resource budgets](https://github.com/subyard/subyard/blob/ed92cc1870874049235f28e858c605e7996cfa57/docs/reference/control-plane-architecture.md#veranda-resource-budgets)
define those requirements. Native client checks establish backend behavior; desktop delivery
needs its own acceptance.

## Finding the engine

[`client/src/engine.rs`](../client/src/engine.rs) has both lookups of the
[decision](decisions.md#finding-the-engine). Every start of `yard` uses one of them: sessions, protected
streams, shells and the local editor.

- `local()` takes the first regular file, or link to one, that the user may execute. Relative `PATH`
  entries are skipped. Nothing is cached, so Refresh finds a new installation. Only Linux has a local
  engine; elsewhere the function does not search.
- `remote(words)` puts `exec sh -c '...'` before the words `yard ...`. The words become arguments of `sh`,
  so the command text stays fixed. `exec` keeps the input, output and exit code of the engine. A forced
  command on the owner gets the whole line in `SSH_ORIGINAL_COMMAND`; the words follow the script.

| Error code | Meaning |
| --- | --- |
| `yard_not_found` | no engine on this computer |
| `yard_not_installed` | no engine on the remote owner: exit code 127 and the fixed line of the lookup |
| `transport_unavailable` | an engine was found but could not be started; remotely exit code 126 or 127 without that line |

An engine that starts and ends before it answers is `disconnected`. The tests start stand-ins from a
temporary home, here and through each installed login shell. The [`remote` lane](#physical-lanes) does it
with a released engine and a real `sshd`.

## Installing Subyard

`Client::review_installation` finds the newest release, verifies it and asks the computer. It leaves the
installation unchanged. `Client::install` consumes that review. Both block. `install.rs` has the stages, the failures
and their texts.

| Module | Content |
| --- | --- |
| `provenance.rs` | the build statement of a release in, the digests of its files out; the only user of `sigstore-verify` |
| `download.rs` | the newest version, `curl`, limits and the cache in `~/.cache/veranda/subyard` |
| `install.rs` | the check, the delivery and the result |
| `ssh.rs` | `InstallStep`: the two constant scripts, the same here and on a server |

The files travel as one tar archive with an end mark on the input of the second script. It unpacks them
into a new private directory, compares their digests, takes a lock on the home directory and lets the
installer report again. Only the reviewed report starts the installer, with that directory as its source.
The installer writes to a log file, so a lost connection does not end it. The exit trap removes the directory.

`client/examples/install_check.rs` runs a whole installation. `dev/e2e/veranda-install.sh` uses it as
root on a disposable machine. It covers local and SSH installs, a cut connection, concurrent installs
and a stale review. With `--prepared` it checks refusal when a password is required and an update
from an older engine when the account can proceed without a password.

## Protected streams

[`client/src/transport/protected.rs`](../client/src/transport/protected.rs) carries secrets as the
[decision](decisions.md#protected-streams) says. `Client::plan_protected` checks the
[function](#functions-and-versions) of the stream in the ordinary session and starts
`yard rpc --protected-input` or `--root-password` over the same registration. `Plan::confirm` executes
the plan once, passes the bytes and tells its `Outcome`. Both calls block, so they run off the UI
thread: `Client::confirm` starts one, and `Client::shutdown` waits for it as for an execution of a
session, until its end was told. `Cancel` closes the owner's input at any time and serves one plan.

- [`exchange.rs`](../client/src/transport/exchange.rs) holds the phase of a stream behind one lock.
  The reader, every write, cancel, a limit, expiry and shutdown go through it. After the input is
  closed no byte is handed to the pipe, also when a write was in progress
  ([`input.rs`](../client/src/transport/input.rs)). Bytes already in the pipe cannot be recalled.
- A plan is executed only while the session it was reviewed with lives and saw no change of its
  owner. Ordinary plans use the same check, `Client::still_reviewed`.
- `Secret` holds the bytes in both directions. It has no `Debug`, `Clone` or `Serialize` and is
  overwritten when dropped. Pipes, the kernel and `ssh` keep copies that Veranda cannot clear.
- `unchanged` maps the owner's error code to the outcome. The code is judged before it is mapped to a
  shown text, because several codes share one text.
- A root operation without an answer after `operation.execute` is unknown, whoever closed the input and
  also before the password was sent.
- `root-authorization-unavailable` after a password was sent counts as unknown: a step of a running
  operation reports the same code.
- `LIMITS` bounds every wait. The process then gets the same time to unwind as a session.

The tests play a scripted owner for every error and loss, and the same order against the locked
engines that offer the streams.

### Changes that need a secret

- [`secret_input.rs`](../client/src/secret_input.rs) makes a `Secret` of a file, which
  is read once and only if it is a regular one or a link to one. The bytes are not changed: the contract stores exactly
  what is sent. `ends_with_line_break` is for a hint. `Original` knows the file again by its device, inode, size and
  times of modification and change, taken from the open file, and deletes only that one. A link, a file with a second name, or a system without such an
  identity, gives nothing to delete.
- [`credentials.rs`](../client/src/credentials.rs) reads `credential.status` and plans `keys add` and
  `keys rotate`. The list is read before every plan, so an addition shows the credentials that already
  have its name. After an unknown outcome the change is called unconfirmed, and the list is read again and
  only described as changed, unchanged, without the credential, or unreadable: another computer can have
  made the change, and the host can still be storing the value.
- [`profile_setup.rs`](../client/src/profile_setup.rs) builds the form from `setup` of `profile.list`.
  Every field of the contract is required and none is secret; the secret is the value of the stream. A
  form with an unknown field kind or an unknown member of a field, which could mark it as secret, is not
  shown, and Veranda asks for its own update. `profile enable` is
  a separate ordinary plan. For GitHub a third step lets ordinary Git in the yard use it: the setting
  `GITHUB_GIT_MODE` with the values that the host allows, then the operation that applies it.
  `progress` tells which steps are done, open or not known, and offers only a step that is known to be
  open after steps that are known to be done. A plan of `profile setup` without fields and without
  changes means connected. A plan that the host refuses with `plan_failed` and without typed refusals proves
  nothing, because connections that conflict are refused so too, but a host without a connection answers so: the form comes first, and the host refuses a second connection.
  `convergence` is `current` only if the check of the profile found nothing to change in the running yard. In Subyard
  0.44.0 and 0.45.0 that check compares what Git in the yard has with the saved mode, so `applied` takes it for that.
  It proves no access to a repository, and the texts claim none.
- `Readers` finds the hosts that can read the secret in the consequences of the plan by one exact line,
  `host ID can read the value`, and names them from `credential.status`. All other lines are shown
  unchanged. If no line has this form, the plan is shown with a warning, because a later Subyard may word
  it differently. A plan without consequences is refused.
- Both are requested by command and arguments, as any operation: `Change::of_request` and `Setup::of_request`
  recognise them. So `Review again` needs no state of its own, and no request ever holds a value.

In the window such a plan takes the way of the [administrator password](#administrator-password) of a server: an
ordinary review, the saved intent, then the dialog of `Queue` with its one `Reply`.
[`desktop/src/secret.rs`](../desktop/src/secret.rs) has its texts. `Sheet` names the readers in the lines of the host and in
the dialog, and `Dialog::stored` turns on the file, whose line breaks are kept. A file is read off the GTK thread and
counts only if the same question is still open. After the end `Purpose::look` reads the host, also after an unknown
outcome, which stays unknown whatever the host shows. Each look has a number, and only the answer to the newest
counts. Only a confirmed value offers to delete its file. A host is the own one by `Who::Own` and never by a name; two
hosts of one name get their IDs. The dialog repeats the warnings of the plan and folds no line about the readers.

[`desktop/src/connection.rs`](../desktop/src/connection.rs) turns the progress of a connection into one button and
the switch. The switch shows what is saved, and its press asks for the first open step. The progress is read only while
Environments or the dialog for a new project is open, in a queue of its own, because the host makes a plan for the
answer. That dialog leads to Environments while the newest answer shows no connection. The rows of the form
belong to one `Form`: if the host changes it, they are made again and are empty.

## Administrator password

[`client/src/askpass.rs`](../client/src/askpass.rs) and its modules carry the password of this
computer as the [decision](decisions.md#use-without-a-terminal) says. Only Linux has local owners, so
they are built only there.

- `askpass::find` looks for the helper once, at the start: `../libexec/subyard-veranda/askpass` beside
  the program's directory, then `veranda-askpass` beside the program, which `cargo build` makes. The file
  and every directory above it must belong to the user or root and must not be writable for others. A
  development build made with `umask 002` fails this check.
- `Client::ask_passwords` takes the result and a receiver of questions. Each local session process then
  gets the helper, the path of the window's socket and a token of its own in its environment. Sessions
  over SSH get nothing.
- The broker answers only a helper of the same user, with the token of an open session that runs an
  operation, and the same question at most three times after the last start of an operation. Dropping a
  `Question` cancels the operations that it named; the engine then ends the helper, which the computer does
  not count as a failed try. A helper that outlives its operations is told that nobody answers: a later
  operation asks with a helper of its own. A closed dialog is no try.
- An answer counts when it is sent, and only then: after three, and for an operation that has ended, the
  helper is told that nobody answers. One look at the session, `Operations::running()`, decides both. Every end of an execution wakes the broker, which closes its dialog.
- A helper of another version gets no answer. `Client::password_problem` then says that Veranda was
  updated while it was open, so ask it again when an operation is refused.
- Each start removes the sockets and directories of windows that were killed.
- The helper prints the answer or nothing. It never explains itself.

For a server `Client::plan_authorized` plans in the session first. If that plan lacks the administrator
rights and the server takes a password, it is dropped and the operation is planned again on a `--root-password`
stream. `askpass::for_stream` turns that plan into the reply of the dialog, so an answer can be sent only once. It
also tells when the stream is over, so that `Queue::lose` closes the dialog. Its callbacks come from other
threads, never from within a call of the queue. A plan that says nothing about these rights runs in the session.
If the server then refuses for want of them, the window offers `Enter password`, which plans on a stream.

[`desktop/src/password.rs`](../desktop/src/password.rs) has every text about the password. `Notice` turns
the plan's `privilege`, the host and what Veranda knows about its helper into the lines of the review. Unknown
values refuse nothing. A restart of the host is read from the `desired` text of `init.stage.network`,
because the contract has no code for it. `Dialog` is the content of the password dialog and `Queue` keeps one of them
in front; its `Reply` is the only way of a typed value, so no event or command of the window carries it.

The steps are the sentences of the plan (`wording::consequence()`), each once. The review marks those that it
shows anyway and lists only the others. `Notice::mark()` compares the IDs of the steps, because steps with the
same sentence can differ in what they need. `folded()` keeps the first three of a long list open. A question other
than the one for the password is a quotation on one line made by `words::asked()`: `This computer asks: “…”`. It
can be long, so it scrolls with the steps, and the field stays beside the buttons.

[`desktop/src/window/password.rs`](../desktop/src/window/password.rs) shows that front dialog over any page. The
field is new for every question. GTK hands the text of a hidden field, and every change of it, to accessibility
clients (4.18 for `AdwPasswordEntryRow`, 4.14 also for `GtkText`), so the field holds only dots and what is typed
goes to `Typed`, which refuses an edit that is longer than the answer may be. Only the button that shows the
password puts it into the field, without a copy that stays in memory; GTK keeps its own as it does for any field.
The outcome of a stream arrives as an ordinary operation event. The intent of a server operation is saved at the
confirmation and removed again when its dialog ends without an answer, because then nothing was sent.

Measured with Subyard 0.43.0 on Ubuntu 24.04:

- A one-time code is a second run of the helper with the text of the computer. A helper that ends without an
  answer counts as one failed try, a cancelled operation does not.
- One wrong password on a server counts twice towards locking the account. A server that also asks for a code
  refuses in the same way as for a wrong password, and it reports nothing between the password and the end.
- After a cancel Subyard ends the helper a few milliseconds before the operation. A helper kept alive on purpose
  outlives the operation. An operation confirmed in between then asks with its own helper and has all its tries.
  Subyard refuses an operation that was planned before or during another one that still runs.
- Subyard ends an unanswered question after two minutes.
- The first `init` on a computer with NetworkManager stops and needs a reboot, then a second plan and password.
  Subyard reports only `operation_failed` for its stage `incus`; `/var/lib/subyard/nm-guard-state` then ends
  with `unread init`. Whether an operation was cancelled before makes no difference.

`cargo test --manifest-path desktop/Cargo.toml --test password` runs the client, a synthetic engine that
asks as the real tool does, and the built helper. It searches everything that is written for the password.

## Shared settings

[`client/src/shared.rs`](../client/src/shared.rs) holds the logic of the
[design](tasks/design/shared-settings.md) without GTK or a connection. Nothing in it decides about a
change from the answers of more than one host.

- `Client::shared_host` reads one host in one session, with one call for each yard. The Git server and
  whether settings are applied are asked only on request (`AlsoAsk`), because both take time.
- `state::Host` keeps the last answer. `Host::changing` discards it when an operation on the host starts;
  from then on it is only shown as an earlier one. `Host::ask` gives a number, and only the answer with the last number
  counts. `plan::ended` says which hosts to read again after an operation.
- `state::cell` makes the row of a host with its one `Action`; `Action::request` is what to plan.
  `state::next` gives the row that is offered next. `state::still` compares what a dialog shows with a new
  answer before its plan.
- `Copy::settle` lets the fresh numbers of `host.sync.history` win over those that the host kept: after a lost
  answer the host counts a change as not sent although the server has it.
- `plan::take_shared` is a request that a diverged host refuses, and `plan::way_out` the one that Subyard
  offers in the refusal. The contract allows it only from there.
- `texts` has the words, without commands.

The window reads the hosts of the page four at a time on threads of their own, because a Git server can be slow.
Answers that arrive together are drawn once. When something happens on a host it is read again, and what a receive has
shown about it stays true; Refresh starts anew. The client keeps eight sessions at once, and a new one takes the place
of the one that was not used for the longest time.

A shared change that needs the [administrator password](#administrator-password) is compared and read again like any
other. `Enter password` compares the host first and then plans on a stream, also where the refusal of that stream leads
on to the shared version. A plan that was confirmed and never sent counts as not started (`Operation::ran`), and
so does one whose stream ends with `Outcome::Unchanged`, such as after a wrong password. Nothing that waits on the
host is taken for its result. A refusal of this computer proves nothing: steps before it stay done.

The tests write out the order of the six places and go through every combination of values in two yards.
The locked engines prove the plans that the page relies on, with a repository in a temporary directory.

## Engine admission

Compatibility is by API, as the [decision](decisions.md#compatibility-with-subyard) records.
`admit` in [`client/src/compatibility.rs`](../client/src/compatibility.rs) admits an engine when:

- the Yard RPC `version` its `rpc.negotiate` reply speaks is Veranda's (`rpc` in
  [`compatibility.json`](../compatibility.json)); a reply whose `protocolMin`..`protocolMax`
  range does not contain its `version` is an invalid response;
- it advertises every required capability (`requiredCapabilities`); feature capabilities
  (`featureCapabilities`) only enable [functions](#functions-and-versions);
- it reports `contractRevision` at least `contract.minimumRevision` (7, that of the previous
  release) in `compatibility.json`. A missing revision is unsupported. There is no upper bound.

The refusal of an older protocol or a revision below the minimum names `contract.minimumRelease` (0.44.0), the previous release, which
is the oldest supported one and the oldest in `dev/engines.json`. Subyard 0.43.0
also reports revision 7 and is admitted if it meets the API requirements above.

The engine version is only shown in the UI, refusal texts and logs. A host whose engine is not
admitted stays in the navigator, and its page says which side needs the update.

After `owner_context_changed` (Subyard was updated or the yard replaced outside Veranda) and
after the follow-up `reconnect-required` of a finished operation, each session of that connection
that was opened before the answer gets a renewal time. The client's monitor ends a session at that time and opens it again with the
usual backoff. A session whose operation the owner has not answered is ended after the answer.
The client keeps the time of that answer for the connection (`Client::renewals`): a session that was opened
before it is neither kept nor used for anything new, also if it was still opening then.
A refused plan, execution or session preparation is renewed at once. A refused read is renewed when
the session is a minute old, so an owner that keeps refusing reads is reconnected once a minute.
A held plan is dropped, and no plan or execution is repeated. A review of such a plan, or of one
whose connection was lost, ends in the window.

A refusal is shown in Veranda's own words for its code
([`client/src/refusal_texts.rs`](../client/src/refusal_texts.rs)); a test compares them with the
vocabulary. `Refusals::root` is asked first: it types refused administrator rights, which
`password::refused` explains, because what helps depends on the plan and on this Veranda. Their codes have no
text of their own. A code without words shows the owner's description and next step as quotations. If such a
refusal also has a command, or if its source is `host`, and it has no button, the block "Veranda cannot do
this yet" stands beside them. `Refusals::advanced()` has all that the owner sent, for the advanced details.

`wording::consequence()` has a sentence for each known text of a plan. A text is known only as a whole, and each
place in braces takes checked names, a path or a number. Every other text is a quotation made by `words::said()`,
which changes nothing but inner quotation marks. The texts that released engines sent are in
[`subyard-texts.tsv`](../desktop/src/subyard-texts.tsv), each with its sentence or without one if it is shown word
for word. A new text of an engine is added there first. The titles of settings are in
[`setting-titles.tsv`](../client/src/setting-titles.tsv); a client test compares them with the released engines.

[`detector_tests.rs`](../desktop/src/detector_tests.rs) finds setting names, codes, identifiers and commands outside
a quotation. The tests run it over that list, and `Fixture::wait` in
[`window_tests.rs`](../desktop/src/window_tests.rs) runs it over every text on the screen, under the pointer and in
the menus, and over what a field starts with, each time a window test waits for a state. A new word after "yard"
and a new name in a fixture are added to its lists.

The window writes texts through the functions in [`rows.rs`](../desktop/src/window/rows.rs), which call
`words::visible()` for hidden characters. The client and the library never do. `Fixture::wait` also fails on such a
character, and one window test gives U+202E to every free text of the synthetic host.

`client/src/actions.rs` has the closed list of request forms that Veranda knows, each with its spelling,
target and words. A `repair` of a refusal or a finding becomes a button only if it spells one of them
exactly, the host offers everything that the plan needs, and the session offers
`yard-readiness-detail-v1`. A finding repairs only the yard that was asked, with a known kind of record
and a known verb of its own app; only a refusal repairs the whole host. All other repairs are shown
without a button. The plan is then reviewed and confirmed like any other.

A plan may take 90 seconds (`PLAN_LIMIT`), in a session and on a stream; `PlanCancel` and
`protected::Cancel` end it earlier. After the planning has ended, `PlanCancel` does nothing, because the
execution has the same operation. A plan that fails without a refusal has Subyard's own words only in
`NativeError::advanced()`.

A removal names its project only by the name, so the ID and the storage mode go with the operation from the
button to its result. Before each plan, also for "Review again", the inventory must have exactly this project
under the name (`Action::remove_project`); two projects with one name are not removed from Veranda.
The client looks again itself (`Chosen`): before and after the plan and right before the execution the owner
must list this project under the name in this yard, no change of the owner may come between, and the folder
that the plan names for the project must have its ID. Otherwise the plan is dropped. The contract takes no
project ID, so a replacement between the last look and the check of the host itself cannot be excluded.
Subyard can take the name as the ID: a project that was removed and added again under its name may
then look the same, and only a reported change tells.

The window has no action for rebuilding a yard and for removing it with its data kept or together with
Subyard. The client knows these forms only to describe their plans; it does not take them from a repair
either.

The plans of removing a project and of removing or rebuilding a yard do not name what is lost, so the
review does, and the safe answer always has the focus. Only the inventory says where the files of a project
are: with `mode: bind` they stay in a folder of the host. Every other mode, an unknown or missing one, two
answers for one name and a plan that is irreversible all the same mean that they are lost. The
confirmation policy of a plan is no evidence. Where something is deleted, "Can be undone" says no, also if
the host calls the plan reversible: that is about its own records.

Subyard 0.44.0 and 0.45.0 accept project names of up to 50 ASCII letters, digits, `.`, `_` and `-` that do not
start with `-`, and take `Demo` and `demo` for the same name. The contract allows any text of 8192 characters,
so the inventory is read with every such name; what cannot be shown is replaced, and such a project is
not removed from Veranda. A form always sends the name: one that Subyard chose itself would be known only
after the operation.

`cleanup --soft` is planned only for environments that name something to clean up. Veranda offers it for a
yard with such an environment turned on; the refusal `operation_steps_unsupported` without a cause then means
that there is nothing to clean up, not that Subyard is old. With a cause it is shown like any other.

An open connection to a yard, from any computer, makes `stop`, `teardown` and `cleanup --hard` fail. Veranda
says so before the plan and in it.

If the owner lacks the function for taking an administrator password from Veranda, a plan that needs it
cannot be confirmed there. The review says who has to do the step.

Follow-ups of an operation ([`desktop/src/follow_ups.rs`](../desktop/src/follow_ups.rs)) are saved by their
kind, without any text of the host. They arrive with the end of an operation, also of a
[protected stream](#protected-streams), whose only event is `stale`. The window keeps them before it shows
that end (`Worker::take_operations`), because the bar shows only what is kept. On this computer a restart is recognised
by the boot ID and a new login by the login session or the groups. A new login on a server and another
release end only with an answer of a session that was opened after the operation, never of a cached one.
Subyard does not tell whether a server was restarted, so there the user says that it is done.

A sentence about a result comes from one read of its own after the end of the operation (`Client::verify`,
[`desktop/src/result.rs`](../desktop/src/result.rs)), whatever page is open; until then the bar says that the
result is being checked. A read that a change makes invalid, reported by any session of this owner
(`Client::changes`), is repeated a few times. If it fails, or if the state shows something else, the bar says
that the result is not confirmed and offers to look again. The host, the yard and the project are recognised
by their IDs; a missing yard is a success only of its removal, and a removed project is not confirmed while
another one has its name. For what the inventory does not tell, such as a clean-up, the bar says that the
host reported it. A value that was saved or removed for all hosts is confirmed by the reading of the shared
settings that follows every such change (`SharedHosts::shows`): the host has that value, or none, and nothing
unsent. Who made it is not asked.

A plan of `update` names the release that it makes active (`activate and verify release VERSION-MARK`).
"Updated Subyard" needs exactly that version from the host afterwards, and so does the end of an interrupted
update; with another version, or if the plan names none, the host only reported it. A Subyard that is not in
order itself plans its own release first: the version stays, and the bar offers the update again. `release.readiness` tells whether
an update is unfinished (`migration-required`, `recovering`); the page of the host then offers `Finish
update`, or `Update Subyard` where that is not offered. The saved note of an update has its release, so a
finished update settles the unknown outcome of the same one and of no other.

A session plans with the settings that it opened with. The client opens new sessions
after settings, integration and resource commands, yard initialization, provisioning, teardown,
updates and migrations. Even a failed or uncertain operation can have written settings. An
execution refused with `plan_stale` also retires the sessions. The user must ask for another
plan and confirm it before anything runs again.

The host needs seconds for `profile.list` with a turned-on environment and for `release.readiness`, so both have a
limit of 15 seconds (`LOOKUP_TIMEOUT`) and are asked once more after it.

A review says about undoing what the plan's `assessment.recovery` says. A missing or unknown value
gives a warning that Subyard does not say it, and the safe answer has the focus. A plan with
`confirmation: never` and no assessment at all, such as starting a yard, says nothing about undoing.
That Veranda has no button for going back is a separate sentence.

Response enum values are open except frame type/version, exact-plan effect and confirmation,
confirmation-request default, step decisions, schema/stepSchema and result schemaVersion.
Unrecognized values display as unknown, and unknown object members are ignored. Event ordering
uses sequence; revision is independent. RPC arrays share a 1024-item contract bound.

The oldest and newest locked releases serve the previous and current GUI lanes: 0.44.0 and
0.45.0, the supported releases. Both use contract revision 7. `refusedEngine` is 0.42.1,
whose contract revision is 6.

## Functions and versions

[`client/src/functions.rs`](../client/src/functions.rs) has the table of what Veranda does: each
function with the capabilities it needs and its name for users. Nothing else decides by capability.
The client and the window ask `Subyard::offers(function)`, which compares the reported capabilities and
contract revision with the table. A row can also name a lowest contract revision (`since`,
`featureRevisions` in `compatibility.json`) where no capability tells that an engine does it right. If
something is missing, the answer is:

| Contract revision of the engine | Answer |
| --- | --- |
| lower than Veranda's | "Needs Subyard X or newer. This server has Y." |
| higher | "This server has a newer Subyard that works differently. Update Veranda." |
| the same | "This server does not offer this." |

The Subyard on this computer is told of as "This computer".

X is the first release with the missing capability, found by its `since` in the contract. An
engine whose revision should already have the capability is not helped by that release; X is then the
first release of Veranda's own contract revision. X is raised to `MINIMUM_RELEASE` if that first release
is older than Veranda's supported range. The installer uses the same floor when selecting the release to install.

- `client.yard()` and `client.host()` read each part of a page on its own: a value, the answer above, or
  the error of that read. The whole read fails only if the session ended or the owner answered for
  another yard or host. An answer of a newer engine that cannot be decoded or has another schema version
  counts as "Update Veranda"; a decoded one with a wrong value is an error of that read.
- The client checks the function before each plan, session and cancellation too. Whether an operation can
  be cancelled is the answer of the session that runs it, which comes with its plan.
- Live updates are not needed to see the result of an operation: when it ends, everything known about its
  owner is read again.
- A section or block that is not offered shows the text in place of its controls
  ([`desktop/src/placeholder.rs`](../desktop/src/placeholder.rs)); a single button is disabled with the
  text as its tooltip and accessible description. No section or button is hidden because of a version.
- What Veranda does not understand is read-only, and what does not depend on it stays usable: a setting
  whose type, kind, application or provenance state is unknown (also the settings behind the environments), an
  environment that an unknown level decides about, the actions of Repository with an unknown registration, `Sync now`
  with an unknown credential state, and both with an unknown automation policy. If the engine is newer,
  the page adds "Update Veranda to change this." Drafts are kept; an editor without one shows the
  engine's value.

To add a function:

1. Add its row to `functions!` in `client/src/functions.rs` and to `featureCapabilities` in
   `compatibility.json`. A test compares the two.
2. Call its RPC method only after `offers` or `require`; read a part of a page with `Client::part`. A test
   fails if the client calls a method whose capability is not in the table.
3. In the window, put its controls into a `Section`, or give single buttons a `Gate`.
4. Cover an older, an equal and a newer engine without the capability. If the function needs a capability
   that the previous release lacks, the lane with the previous release shows the placeholder, and the
   released-engine test in `client/src/transport_tests.rs` lists the function as missing there.
