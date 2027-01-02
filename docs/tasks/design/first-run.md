# First run

From "Veranda is installed" to "my yard is in my app". One assistant over the whole window, one question per
screen, with Back; the bar names the steps: Where, Install, Check, Create, Connect. It continues after a
restart of Veranda or the computer.

## Steps

1. **Where should your yards run?** This computer or A server. Skipped when Subyard is found here.
2. **Install Subyard.** The list of changes comes from `--check --json`; then download, verify, install as three
   lines. For a server first its address, the key of this computer if there is none, and the key of the server.
3. **Checking.** `host.check` passes by itself and stops only at `fail`, with the cause and one button. `pending`
   is not a failure: the first yard adds it. Veranda words the findings by `key`.
4. **Create your first yard.** When the host offers Apps, apps found on this computer are already
   chosen. Confirm creation first. The new yard’s Apps page lists the choices. Start the yard
   there if needed and review each app separately when turning it on. A missing app offers
   its download page.
5. **Administrator password**, only when the plan needs it.
6. **Restart**, only after the follow-up `host-reboot-required`; `new-login-required` asks to sign in again.
7. **Connect** the chosen app, then "Your yard is in Herdr" with Open Herdr and Add a project. Every button leads to
   the new yard.

The user types nothing except the address of a server and a password. Without any app on this computer the
assistant still ends with a working yard.

## Dialogs

**Administrator password.** "To *create your first yard* on *this computer*, Subyard needs administrator rights. With them it does this:", the administrator
steps, one field, Show, Cancel, Continue. No "remember".

- This computer: a wrong password clears the field and can be repeated. Subyard closes an unanswered dialog after
  two minutes.
- Server: asked after the plan and only when the plan needs it; sent once. After a refusal the user starts a new
  try, which is a new plan: "The password is wrong, or the server asks for more than a password, which Veranda cannot
  answer."

**Install Subyard.** The same dialog updates a host that is too old to connect. It says what is added for the user's
account and that nothing else changes. Missing tools are a second list.

**Key for this computer.** Veranda starts the system tool and never reads the private part. The public key is copied for
the web console of the provider: the only step outside Veranda.

**Key of a server.** The fingerprint in groups, and where to see it without a terminal: the console of the provider or
a computer that already uses this server. The accepting button does not get the focus.

**Add project.** From a Git address; a folder of this computer (not confirmed yet); a folder of the host used in place,
only for a yard on this computer. "Private repository on GitHub? GitHub connection…" leads to Environments while the host shows no connection.

**Secret** (built). "Add secret…" and "Replace…" in Keys and secrets. The form takes the name; the plan shows where the value
is stored and who can read it. After the confirmation the value is entered: a hidden field or a file, never both. For a file
offer to delete the downloaded copy after success.

**GitHub** (built, in Environments of a yard, because the steps belong to it). Fields from `setup` in `profile.list`; plan, then the key file as a secret. Then one switch, "Use GitHub for Git
in this yard": `profile enable` for the yard, the setting `GITHUB_GIT_MODE` with the value `broker-first`, and `init`, which
applies it. Each is a plan of its own and can be repeated alone. If a later one fails, the earlier ones stay, and the text says
so. "Off" is the way back.
