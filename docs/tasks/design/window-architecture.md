# Window: architecture

How the window of [window.md](window.md) is built. What it shows is defined there and in the
[mockup](mockup/index.html).

## Rules

- Dependencies point one way: GTK files, then the GTK-free library `subyard_veranda`, then the client.
  Everything under `desktop/src/window/` needs GTK; of the rest only `main.rs` does.
- A page never sees `Model`, `Worker` or `AppState`. It gets a row model and `Gates`, and returns an `Action`
  through a callback that is fenced by generation and scope. No GObject subclasses, no component trait.
- `client/src/functions.rs` is the only place that decides by capability. A section, a check or a button asks
  whether its `Function` is offered. What a host lacks because of its version keeps its place and says which side
  to update; it is never hidden for that.
- Every part of a page is read by itself (`Part`): `Read`, `Unavailable` with the side to update, or `Failed`.
  A missing part never blanks the others.
- Text from a host is never markup. `AdwPreferencesRow`, `AdwToast`, `AdwBanner` and the description of
  `AdwStatusPage` parse markup by default, so only `window/rows.rs` makes them, with markup off.
- All sentences, and all names that a lane drives, are in `wording.rs`.
- Nothing polls or animates while idle: no spinner in rows, no ticking time. One single-shot timer may mark
  the end of a plan's validity.
- A list is never rebuilt by a refresh. `Rows::update` works by key, and setters write only on a change.
- When a focused control disappears, the focus stays on the page. Focus alone selects nothing.

## Modules

GTK-free library, tested without a display:

| File | Owns |
| --- | --- |
| `model.rs` | hosts, selection, generation, phase of a host |
| `status.rs` | `HostState`, `YardState` and how they follow from the model |
| `sections.rs` | `Section`, which sections an object has, `Gates` |
| `checks.rs` | the checks of an Overview |
| `settings.rs` | rows, levels and editor of a setting; its plan arguments and its draft |
| `repository.rs` | how the settings of a host stand to the shared ones; what Repository and Keys and secrets say |
| `failure.rs` | what stands in place of the sections: a host that cannot be used, settings that do not load, a yard that is gone |
| `shared.rs`, `shared/page.rs` | the hosts of "Shared settings", when each is read, and what the page and its dialogs say |
| `network.rs` | what Network says, and whether there is anything to say |
| `profiles.rs` | rows of Environments; the rule for them: draft, selection, plan |
| `navigator.rs` | rows, filter and folding of the navigator |
| `fleet.rs` | "Hosts and yards": groups, counts, filters |
| `search.rs` | results of the search |
| `secret.rs` | what the plan, the dialog and the end of a stored value say; rows of secrets and fingerprints |
| `connection.rs` | the steps of an environment that needs a connection, as one button and one switch |
| `operation.rs` | phases of an operation; `Bar` and `Review` |
| `wording.rs` | sentences and names |
| `follow_ups.rs` | what an operation left to do, and how Veranda sees that it is done |
| `state.rs`, `remote.rs`, `worker.rs`, `probe.rs` | drafts and outcomes, trust flow, work off the GTK thread, measurement |

GTK binary:

| File | Content |
| --- | --- |
| `main.rs` | application and its actions |
| `window/mod.rs` | `Window`: frame, `render`, `apply(update)`, selection, reads, closing |
| `window/action.rs` | what the controls of a page ask for |
| `window/operations.rs` | `impl Window`: plan, execute, discard, cancel, operation events |
| `window/operation_bar.rs` | bar, plan dialog, list of unknown outcomes |
| `window/connect.rs` | connect page, key review, removal |
| `window/navigator.rs` | list, filter entry, scroll position |
| `window/overview.rs` | header, checks, yards, projects, details |
| `window/failure_page.rs`, `connect.rs` | the failure page; the steps that connect a server or review its key |
| `window/settings.rs`, `environments.rs` | the two sections and the setting dialog |
| `window/repository.rs`, `keys.rs`, `network.rs` | the three sections that only a host has; the dialog to connect a repository |
| `window/shared_page.rs`, `sharing.rs` | "Shared settings" with the removal of a value; `impl Window`: its reads, its plans, the save for all hosts |
| `window/create.rs` | the dialog for a new yard |
| `window/add_project.rs` | the dialog that adds a project from a Git address |
| `window/fleet_page.rs` | "Hosts and yards" |
| `window/search.rs` | search dialog; settings are found only for the open object, whose details are known |
| `window/menu.rs` | main menu, appearance, About, shortcuts |
| `window/rows.rs` | `Rows`, `set_text`, constructors of rows, toasts and banners |

`Window` is one struct; the files add `impl` blocks, so its rules have one owner.

## State model

```rust
enum HostState { NotLoaded, Connecting, Connected, Refreshing, Changed, Reconnecting, Unreachable,
                 KeyChanged, SignIn, Incompatible, Unloaded }
enum YardState { Running, Stopped, NotCreated, Waiting, Working(&'static str), Unknown(String) }
enum Section { Overview, Apps, Settings, Environments, Repository, Keys, Network }
struct Gates { changes: Gate, sessions: Gate, creation: Gate, history: Gate }
struct Basis { generation, scope, inventory }
enum Standing { Current, Earlier, Other }
enum CheckState { Ok, Attention, Problem, Unknown }
struct Check { id, state, sentence, detail, target: Option<Section> }
struct Bar { title, detail, buttons, unknown }
struct Review { heading, facts: [Fact; 3], consequences, steps, digest, valid_until, confirm, destructive, executable }
```

- **Host.** `Host` has a phase (idle, reading, reconnecting), a snapshot, `fresh` and the last error.
  `host_state` derives the rest:

  | Error code | State |
  | --- | --- |
  | `ssh_host_key_changed`, `host_identity_changed` | `KeyChanged`; the yards are hidden |
  | `ssh_authentication_failed`, `ssh_agent_unavailable` | `SignIn` |
  | `incompatible_engine`, `capability_missing`, or a refused version | `Incompatible` |
  | any other | `Unreachable`; the yards stay as last seen, without actions |

  A snapshot that is fresh means `Connected`, one that is not means `Changed`.
- **Yard.** The engine's `state` is free text, compared without case; an unknown word becomes the label.
  `startState` and `waitingForAddresses` give `Waiting`. `Working` comes from Veranda's own operation.
- **Gates.** One function decides from the offered functions, freshness, writable storage and the trust flow. A
  gate that is closed because the host lacks the function has the reason as text.
- **Sections.** They follow from the object, the offered functions and whether there is something in them. While
  details are not available the last list of the same object stays, so a refresh never removes the open
  section. A saved name that no longer exists falls back to Overview.
- **Checks.** Built from the snapshot and the current details. An unknown value and a `freshness` other than
  `current` give `Unknown`, never `Ok`. A check whose function the host lacks says what to update.
- **Flow.** `Update`, then `Window::apply` changes the model, then `render` builds row models and passes them on:
  navigator, header, sections, visible page, bar, open dialog.

## Is an answer about now

`Basis` names what an answer stands on: the open object and the number of the inventory that was shown when it
was asked for. `Model::basis()` gives it, and nothing while the host is not fresh. Every stored and every arriving
answer is `(Basis, Result<T, Error>)`, as a failure stands on the same as the data, and every place asks `Model::standing(&Basis)`:

| Place | `Current` | `Earlier` | `Other` |
| --- | --- | --- | --- |
| a reply | store | drop | drop |
| a page | rows, conclusions, changes | rows stay, "being checked", no changes | not shown |

- Everything that sends something or draws a conclusion needs an open gate and a `Current` part.
- An action carries the basis of what it was made from, and `Window::refusal(basis, function)` answers for all of
  them at the moment of sending. A disabled button is only the picture of that answer, because a key press reaches
  a button after it was disabled. A refusal always has a sentence.
- A draft needs only storage that can be written, so typing survives every refresh. It stays bound to its yard
  and never moves to another one. When a new answer changes the value below it, the review is made from the new
  value.
- What needs the inventory alone, such as its checks, Start and Stop, sessions and a request for a plan, asks `Gates`.

Three rules hold this together:

1. `events()` runs before every `apply(update)`. A hint older than a reply has made the host not fresh before the
   reply is judged, so a reply needs no stamp of the worker. Only the inventory itself has one, as a hint during its
   read means to read again.
2. One part is read by one serial queue, so answers with the same basis arrive in the order asked.
3. The number of the inventory belongs to its host: an answer for another host never moves the open page.

## Revision 7

Each reader has a file of its own in `client/src/`, a row in `functions.rs` and `compatibility.json`, and a test
with the mirrored fixture.

| Method | Shown in |
| --- | --- |
| `yard.readiness` | yard Overview: Problems, and one row per problem |
| `network.status` | Network of the host; check Network |
| `settings.validate` | check Settings; which settings do not load |
| `settings.list` (`summary`) | one line under a setting |
| `owner.inventory` (`mode`, `startState`, `waitingForAddresses`) | origin of a project; state of a yard |
| `host.sync.history` | Repository: history, "Refresh" against the Git server |
| `host.list` | Keys and secrets: servers that the host knows |
| `credential.status` | Keys and secrets: the secrets and the fingerprints of hosts |
| `access.list` | not in this window; Apps needs it |

- `next` of a refusal can hold a command and `reason` of a problem is unverified text: neither is the answer
  that the user reads. Known problem ids have a text in `wording.rs`.
- Repair buttons and the section Apps are tasks of their own.

## Navigator

A `GtkListBox` with keyed rows. All rows exist in the accessibility tree, focus and selection are on the same
row, and a refresh keeps both; a list view offers none of this, and the number of rows does not need it.

- Rows: "Hosts and yards", each host, its yards. The accessible name is `<host>` or `<host> / <yard>`, the
  description is the state ("Connected", "Running, 2 problems").
- The fold control is not focusable. Left and Right fold and unfold the focused host.
- The filter appears above twelve yards and hides yard rows only.
- When the split view is folded, `show-content` follows the selection and activating a row selects it.

## Plan, bar and outcomes

- The dialog opens when the plan arrives and the user stayed where it was requested. Otherwise the bar offers
  "Review", which first selects the object of the plan.
- A confirming button never takes the focus by itself and there is no default button: for plans and for keys.
- Closing the dialog discards the plan. A refused discard leaves "Review" and "Discard" in the bar.
- Time enters at one function. `settle(now, ended)` turns a review into `Expired`, or ends it with its session;
  it runs first in `render_operation` and `events()`. Everything else asks the phase. `Expired` keeps the plan on
  the screen and does not block another operation.
- Admission is one step: `executable(now)`, no obstacle, the worker takes the plan, `admitted()`. After that only
  the reply to this request or the final word of the owner moves the operation.
- "Review again" is decided at the press and never later. Nothing waits for a read.
- The clock of the desktop stands still while the computer sleeps, so the button can outlive the plan; the owner
  then refuses it and changes nothing. This is an accepted limit.
- Planning takes up to a minute on a real yard. `PlanCancel` ends the wait from the thread of the window, also if
  the host does not listen; a plan that comes all the same is discarded.
- After an operation the checks of the yard are read again up to three times, ten seconds apart, while the host
  says itself that they are older than the change.
- Execution is single-use. The button is sensitive only while the plan is current; otherwise the dialog says why.
- A definite "not submitted" returns to the review with the same plan. Lost transport after that is unknown.
- 32 unknown outcomes block new operations; their list stays reachable then.
- Cancellation belongs to the session that runs the operation.

## Drafts

- Saved on each change by scope and field, never rewritten by a refresh, never a secret.
- An editor reads the draft, or else the value, when it opens. "Discard draft" removes it, and so does writing the
  value in force again. Closing the dialog keeps it.
- Storage that cannot be written disables editing and execution, with one banner. The whole window is rendered when
  that changes.

## Background loading

- `Client::peek` uses an open session, or opens one, reads the inventory and closes it. It never enters the cache.
- The worker loads at most four hosts at once, apart from the thread that serves the user.
- One attempt for each start. A failed host waits for a selection or for Refresh. After the first unavailable
  SSH agent the rest of the queue is not tried.
- A host that is not selected is read after an event only through a session that is already open.
- A result is applied only to a host that exists, is not selected and was not selected since it was asked for.
- The store is asked before and after the read whether the key of the connection is still trusted.

## Names for tests

List "Navigator"; tabs by the title of the section; buttons "Refresh", "Connect a server", "More actions", "Main
menu", "Search". The window is ready when the row "This computer" has a final state in its description.

## Stages

Each stage is a commit that compiles and passes the unit tests, clippy, the display tests of `native.yml` and
`dev/check.sh`. The physical lanes pass from stage 4 on for the flows that gate a pull request, and all of them
at the end.

| # | Content |
| --- | --- |
| 1 | libadwaita in the build; `AdwApplicationWindow` around the old content |
| 2 | GTK-free models and the readers that the Overviews need |
| 3 | `main.rs` split by moving code |
| 4 | Frame, navigator, Overviews, menus; the old columns move into the view stack as they are |
| 5 | Plan dialog, bar, outcomes, confirmations |
| 6 | Settings and Environments |
| 7 | Repository, Keys and secrets, Network with their readers; `pages.rs` removed |
| 8 | Connect page, failure pages, missing yard, settings that do not load |
| 9 | Background loading |
| 10 | Search, "Hosts and yards", appearance, About, shortcuts |
| 11 | Documentation and the remaining lanes |

## Easy to miss

- Values, errors and fingerprints stay selectable.
- "Hosts and yards" is a page, not a selection: the last object stays the read scope and is restored.
  Its rows lead to an object and have no Start or Stop: a plan needs a host that was just read, and only the open
  one is. For the same reason they carry no marks for shared settings and secrets.
- A selected yard that is gone is said once; nothing is created in its place.
- During the trust flow the navigator, Refresh and actions are disabled.
- An `AdwDialog` keeps the page behind it in the accessibility tree: tests search inside the dialog.
- The appearance is saved as an optional field, so the state format stays. An older Veranda
  rejects a document with it; it is left out for "Follow the system".
- The icons are compiled in; the notices of the package include `glib-build-tools`.
- The "Hosts and yards" page, the connect page and a failure page end the measurement of the view they replace.
