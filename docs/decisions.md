# Decisions

Current decisions only. Change an entry in place when a decision changes.

## Repository

- Veranda lives in its own public repository, separate from Subyard. Subyard keeps the Yard RPC
  contract (`api/yard-rpc/v1`) and its server; Veranda keeps the client, the desktop app, their
  tooling and tests.
- Veranda has its own version and tags. There is no shared version with Subyard.

## Compatibility with Subyard

- Compatibility is by API, not by Subyard release. The protocol range (`protocolMin`/`protocolMax`)
  and contract revision (at least 7, required in negotiation) are hard admission. A required capability admits the
  engine; a feature capability enables a function. The engine version is only shown in the UI,
  refusal texts and logs.
- A contract revision is not a runtime branch. Only the mirrored contract is kept and tested.
- Supported are the current and the previous Subyard release. The minimum contract revision is that
  of the previous release and moves with each release. A function that the previous release lacks
  says that Subyard needs an update.
- Subyard and Veranda may have different versions. Everything that both know works; every other place
  says which of the two needs the update. One table of functions decides this, by capability and
  contract revision. Nothing is hidden because of a version, and one missing function or failed read
  leaves the rest of the page.
- An engine that is not admitted keeps its host in the navigator with the same answer for the whole host.
- A value, type or state that Veranda does not know is read-only. It is never sent back or replaced.
- An older Veranda admits newer engines, with no upper bound. Subyard removes a capability no
  earlier than two minor lines after it is deprecated.

## Window toolkit

- The desktop uses libadwaita on GTK4, through the crate `libadwaita` with feature `v1_5`. The lower bound is
  libadwaita 1.5 (Ubuntu 24.04); newer widgets are not used. The distribution provides the library.
  The package depends on the SVG loader and the icon theme, because libadwaita draws icons of its own the
  same way; icons built into Veranda would leave those missing.
- In a trial it cost 11 to 19 MiB of resident memory and about 0.1 s of start against the same content in
  plain GTK4, with no measurable idle CPU. With the engine child an early window had about 161 MiB idle with the
  Cairo renderer and up to 220 MiB with GL in software: under the limit of 256 MiB, over the target of 128 MiB,
  which the previous window missed as well. In return it provides the folding window, dialogs, setting rows and
  dark theme.
- Veranda has the GNOME look on every desktop and does not follow GTK themes. Its menu offers Follow the
  system, Light and Dark.

## Use without a terminal

- A user never needs a terminal. Veranda does not answer with a command to run; a function that
  Subyard does not offer to clients yet is named as missing.
- Veranda manages Subyard and its setup. It shows no agent status and is no project launcher.
- A yard is connected to an app (Herdr, Orca, VS Code) on a computer without Subyard by Veranda: the
  owner authorizes the computer's key by a reviewed plan, and the SSH connection goes through the
  owner. Tailscale is only for phones and other computers.
- The administrator password is entered in a Veranda dialog and passed to `sudo` through its helper
  mechanism. It is never stored, logged or sent as an RPC parameter. Veranda installs no service that runs as
  root. Its package has one program that root runs for an update of Veranda, after the system asked
  for the password.
- The password helper is a small program of the package without GTK, owned by root:
  `/usr/libexec/subyard-veranda/askpass`. It passes the question to the open window over a private
  socket and prints the answer. It has no dialog of its own: without the window nobody is asked and the
  step fails. A helper that others could change is not used, and Veranda says so.
- Other users of the computer cannot reach the socket. Programs of the same user are not kept out: they
  can read the window's memory and its keys anyway.
- Every question that the computer asks through the helper is shown in the same dialog, also one for a
  one-time code.
- A password dialog names the operations that run when it opens, and closing it cancels exactly these.
  An operation that starts later is not added to it. If the computer still waits after that, it is asked
  for in a new dialog that names the later operation.
- Veranda may install and update Subyard on this computer and on servers, by one fixed action with a
  verified download, after showing the changes.

## Texts of Subyard

- Veranda tells a text of Subyard in its own words only if it knows the whole text. A name, a path or a
  number in it may differ. It is checked and named in the sentence, which leaves out no condition.
- Every other text is shown word for word and marked: `Subyard says: “…”`. This holds with advanced
  details off, and also if the text has a setting name or a command: a user decides on the true words.
  It is the only place where the ordinary interface shows either.
- What a host sent stays as it is: it can be a path to open or a value to save. Only the window draws an
  invisible character, or one that turns the direction of a text, as a sign such as `‹U+202E›`. The joiners
  U+200C and U+200D belong to names and emoji and stay.
- A setting that Veranda does not know has its raw name beside its title, marked as a word of Subyard.
- A setting has one title everywhere. The search also finds it by its raw name and by Subyard's summary.

## Finding the engine

- Veranda looks for `yard` before every start: first in `PATH`, then at `~/.local/bin/yard`, where the
  installer puts it. `PATH` comes first because it is the user's own choice and what a terminal starts;
  the second place is needed because a desktop session and an SSH command often lack it in `PATH`.
- On a remote owner a fixed `sh` command does the same. A login shell is not used: its start files may
  print before the first frame or read the input, which can be a secret, and options and syntax differ
  between shells. A server that permits a key only one exact command has to permit this one.
- "Not found" is a state of its own, on this computer and on a remote owner, apart from an engine that
  is there and does not start.

## Installing Subyard

- The client installs the newest stable Subyard release from fixed addresses. Neither the
  window nor the server can name an address, a version or a command.
- A release is original only when its signed build statement says so: built by the release workflow of
  `subyard/subyard` on `master` or a release branch, on a runner of GitHub, and entered in the public
  log. The digests of all files come from that statement. A `.sha256` file is only a hint for finding it.
- `curl` of the system downloads, so the certificates and the proxy of the desktop apply.
- Veranda downloads and verifies, also for a server. The server gets the files over the pinned
  connection and needs no access to GitHub.
- Veranda installs releases at or above the oldest supported release (`MINIMUM_RELEASE`). An installed
  version is never replaced by an older one.
- The user confirms the changes the installer reports. After delivery the computer checks again
  under a lock. A different report requires a new review before installation. The texts of a report are only shown.
- A saved server must still have the registration of the review, with the same key.
- An installation that has begun is never interrupted by Veranda and does not need the connection. "Nothing
  was installed" is said only when the computer answered so or never got the end of the files. Otherwise
  the result is unknown, and only a new check says what is installed.
- First installation needs no administrator password. The standalone installer cannot use the
  password dialog of an RPC session. If an update requires a password before it can proceed, the
  client reports `NeedsAdministrator` and the installed version stays in use.

## Updating Veranda

- The desktop checks for a stable release and asks before downloading the package. Only an installed
  Linux DEB can update itself. Other installations offer the release page.
- Each polkit authorization permits one action of the package's update helper, either installing a
  newer Veranda or restoring the one previous package that root made from the installed files.
  The helper takes no path, version or digest from the caller. It checks its own bounded copy again
  before any package tool reads it. Failure to make a backup stops the update.
- For both update and restore, apt satisfies only the dependencies declared by the local package.
  Giving apt the package path can select a repository build of the same version. Only dpkg
  installs the local file. Success requires the expected installed version and state and a clean
  file verification by dpkg. When dpkg reports Veranda half-installed after an interruption,
  restore uses dpkg directly with existing dependencies. Even a dependency request can otherwise
  make apt fetch a repository copy of Veranda for repair.
- The program fixes the addresses, file names and signer. Both processes verify SHA-256 subjects,
  SLSA build provenance, certificate and public log offline against the compiled Sigstore roots.
  Only GitHub-hosted builds of `.github/workflows/release.yml` in `subyard/veranda` at
  `refs/tags/vVERSION` count. Repository and owner IDs must also match. GitHub controls who can
  sign through the workflow. Protected tags and immutable releases matter for that reason.
- A hidden release delays an update. A withdrawn signature remains valid, so a correction needs
  a higher version. When the installed roots no longer recognize the signing keys, one manual
  installation from the release page is necessary.
- Until package management begins, failures leave the installation alone. Veranda never interrupts
  the package manager and reports the version and state that dpkg actually records.
  The old process stays alive until the new window appears and can restore the package and saved
  state if startup fails. If the old process also dies during that interval, recovery can require
  a manual installation.

## Protected streams

- Credentials, the credential of a profile, the administrator password of a server and pairing links
  pass only as raw bytes of a protected stream: one engine process per operation, beside the session
  and over the same pinned connection.
- An operation on a stream ends as done, unchanged or unknown. What the contract leaves open is
  unknown. Then Veranda reads the current state; it never sends again by itself, and a plan is used
  once.
- The bytes are kept only in memory, for as short as possible, and are overwritten after use.
- A value to store is asked for only after its plan is confirmed, and the plan says who can read it. No form takes it
  together with other fields.

## Settings on several hosts

- A setting is shared by all hosts connected to the settings repository. Veranda changes one host at a
  time, with a plan of that host, and writes nothing for another host. It keeps no groups of hosts. A host
  keeps another value by saving it on the host.
- Veranda says what a host has only from that host's latest answer; an unreachable host is unknown.
- Veranda does not lend the desktop's SSH key to a host for the Git server.
- When a host's settings and the shared copy have diverged, Veranda offers one way out: take the
  shared version and set the host's own changes aside on that host. Nothing is deleted. It never
  overwrites the shared copy.

## Yard identity

- Selection, drafts, operation notes and editor profiles belong to a connection (the local owner or
  a saved connection, which pins its owner host ID) and a yard ID. Drafts and notes also record the
  host ID. The host ID alone does not separate owners: it defaults to the hostname.
  The yard name is used only when the owner sends no ID, and never matches a yard that has one.
  RPC calls use the yard's current name from the inventory.
- State saved in an older format is discarded, without a migration.

## Testing

- Veranda is tested only in this repository's CI, against published Subyard releases. A lock file
  pins the previous and current releases under test (0.44.0 and 0.45.0), with the
  SHA-256 of each archive per architecture. Bumping it is a scheduled pull request.
- Subyard does not run Veranda tests and is not gated by them. Subyard is responsible for providing
  the API and not breaking it.
- Host-free CI runs the engine from the runtime archive `subyard-<version>-linux-<arch>.tar.gz`
  (verified with its `.sha256`), extracted to a private prefix and started as
  `<prefix>/bin/yard rpc --stdio` with an empty `HOME`; no installer, setup or Incus. The bare
  `yard-<version>-linux-<arch>` asset does not run on its own.
- Physical lanes run directly on the hosted runner, which is a disposable VM per job: the engine
  is installed from the release assets with the release installer, and the few harness helpers
  the lanes need live in this repository; no Subyard VM pool or leased VM. X11 and Wayland run on
  the current line, X11 also on the previous release; remote UI and IME run on demand on the current
  line.
