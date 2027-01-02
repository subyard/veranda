# Veranda UX contract

Veranda is the graphical Subyard client for people who prefer not to use a terminal to set up, find and
check their yards. Its native interface uses **GTK4 and libadwaita through gtk4-rs** on top of the shared
Rust client; the engine stays Subyard's. The [native comparison](native-framework-comparison.md) and the
[memory measurements of a web view](webview-memory-reference.md) are kept as history.

This page says what the window promises. [`wireframes.html`](wireframes.html) shows its screens in outline,
[the design](../tasks/design/window.md) has the rules for sections, plans and words, and
[how the window is built](../tasks/design/window-architecture.md) names the modules.
[`desktop/README.md`](../../desktop/README.md) describes the program and its checks.

## Objects

```text
Host (this computer, or a server)
└── Yard
    └── Project
```

The navigator lists `Hosts and yards`, then each host with its yards. Projects are in the Overview of
their yard. The state stands at the object it belongs to, as a shape and a word, never as a colour alone.
The state of a yard is not the state of its projects.

At the start Veranda opens what was open last. If that is gone or does not answer, it opens the current
yard of this computer. A yard that disappears while it is open gets a page that says so; no other yard is
opened in its place. Connecting a server never replaces the start of the application.

`Hosts and yards` shows every host with its yards on one page, with filters. It leads to objects and starts
nothing. The search (Ctrl+K) opens hosts, yards, sections and the settings of the open object; it starts
nothing either.

## Sections

| Object | Sections |
| --- | --- |
| Host | Overview, Settings, Repository, Keys and secrets, Network |
| Yard | Overview, Apps, Settings, Environments |

- **Overview** turns the facts of the host into checks: one line each, with its problems and the time of the
  check. It holds the yards of a host, or the projects of a yard. A project opens in VS Code or in a
  terminal, comes from a Git address and can be removed. What an operation left to do, such as a restart,
  stands on top until it is done; the user is asked only where nothing tells it. A check is shown as passed only when the host said so. There is no health score.
- **Apps** shows Herdr, Orca and VS Code. Open a row's checks to see what Veranda could
  check on this computer, in the yard, on the route and in the app. A service switch or a
  coding tool switch opens a plan for review. Turning a service off ends its sessions.
  When creating a yard, leave the apps you want selected. After creation you can review each
  change separately. Leaving or discarding a review stops the sequence.
- **Settings** shows the values in force, where each comes from and what the user wrote but did not save.
  Secrets, projects and observed facts are not settings and are never listed there.
- **Environments** turns the toolchains of a yard on and off together, and sets one up. "On" is what the
  host found in the running yard, not what was chosen. Reading it never starts a stopped yard. The host
  decides what is chosen; Veranda reads no profile files and has no list of its own.
- **Repository** tells how the settings that the host keeps in Git stand to the shared ones, and receives or
  saves them. The host holds the access to Git.
- **Keys and secrets** shows the connection of this computer, the servers that the host knows and the hosts
  that it exchanges secrets with. Values of secrets never reach the window.
- **Network** tells how the yards of a host are kept apart. It is there while there is something to say.

Veranda shows no agent status and guesses no activity of a project.

## Operations

- Every change is a plan of the host that the user sees first: whether it can be undone, what it changes,
  whether the administrator password is needed. The window adds what it knows itself in words of its own.
- The review names the steps that need the administrator password. On this computer Veranda asks for it while
  the operation runs, for a server after the confirmation. The dialog names the operation and the host, and it
  stays while the user looks at another page. Cancelling it cancels the operation.
- What is lost with a project or a yard is named before it goes, with the projects of the yard. Then the
  focus is on the safe button. Nothing is said to stay unless the host says where it is.
- A refusal and a problem have a sentence of Veranda and at most one button. The button is built from what the
  host offers and leads to a plan like any other. No text names a command to type.
- The plan works once and for a limited time. The confirming button names the action and never takes the
  focus by itself.
- One operation runs at a time. Its bar stays while the user moves between objects.
- The window claims a result only when the state of the host, read afterwards, shows it.
- An unfinished update of Subyard is said on the page of its host, with the button that finishes it.
- An interrupted operation stays unknown until the host tells its outcome. The user can dismiss it.
  Veranda repeats nothing.
- Terminal, `htop` and VS Code are ways into a yard or host and no operations. If `htop` is missing, a shell
  opens; nothing is installed. VS Code on a server needs its Remote - SSH extension and an agent key that
  the yard already accepts. Veranda never copies the key of the host and grants no access silently.

## Connecting a server

`Connect a server` is a page in the window with three steps:

1. **Address.** A server address such as `user@host`, with a port if needed. You can also give the new
   server a name in Veranda.
2. **Key.** Before anything is signed in, the window shows the fingerprint of the server and says whether it is
   new or the confirmed one. A new key needs `Accept and connect`.
3. **Sign-in.** Veranda signs in with the SSH agent of the system, checks the
   [engine](../development.md#engine-admission), finds the yards and saves the server.

Each step can be cancelled, and a cancelled one saves nothing. A changed key of a saved server hides its
yards until the user compares both keys and accepts the new one. One entry stands for one host; its yards
are not saved one by one.

To edit the name, open the server and choose **Rename in Veranda…** from **More actions**.
This works while a server is offline. Leave the field empty to show the address again. Every name
that can be seen is possible, except “This computer”. The name belongs to this computer and stays after a
key repair. If you connect the same server again with another name, it gets that name. The
address stands beside the name in every plan, in questions such as those about a key, a removal or the
administrator password, in the server’s details, and where two servers with the same name are listed together.

Veranda has a store of its own for connections and confirmed keys on Linux, Windows and macOS, private to
the user. It never reads or changes those of the CLI, and it handles no private keys, passphrases or tokens.
A connected server is not trusted with secrets by that; Subyard decides about secrets separately.

## Hosts that fail and other versions

A host that cannot be used says why in place of its sections, with the step that helps and the facts for
support. What was read before stays below, marked as seen earlier and without actions.

At the start Veranda reads every saved server once and closes the connection again. Such a server and its
yards say when they were seen ("Seen at 10:42") until it is opened; "Connected" stands for an open
connection, which also tells of changes.

If the versions of Subyard and Veranda differ, everything that both know works. A section or block that the
host does not offer stays in its place and says whether Subyard or Veranda needs an update; a single
button is disabled with the same text. An engine that is not admitted keeps its host in the navigator, and
the page of the host is that text. The rules are in
[Functions and versions](../development.md#functions-and-versions). A missing fact is said to be missing,
and a word that Veranda does not know is shown as unknown.

## Boundaries

- The interface receives validated values of the [Yard RPC contract](../../contract/yard-rpc/v1/) and never
  reads the output of a command. Each new field needs a source in that contract.
- It has no general access to a shell or to files.
- Text that comes from a host is shown as text and never as markup.
- Everything works with the keyboard. Moving the focus alone selects nothing, and a refresh keeps the
  focus, the scroll position and what is being written.
- Colours follow the system unless the user chooses light or dark. Motion follows the setting of the system.

A build that succeeds is no release: interactive starts, signed packages, updates and resource use need their
own [platform checks](../development.md).
