#!/usr/bin/env bash
# Stores secrets and connects an invented GitHub App on a real Subyard host with the client library.
# DRIVER is the built example secrets_trial. It needs root for two new accounts, Incus and the
# network, so it runs only on a disposable GitHub-hosted runner. No value is printed.
# Usage: secrets-trial.sh DRIVER VERSION
set -Eeuo pipefail
umask 022
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
source_driver="$(realpath "${1:-/nonexistent}")"
cd /

die() { printf 'secrets-trial: %s\n' "$*" >&2; exit 1; }
{ [ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; } || die 'run on a hosted runner'
[ "$(id -u)" = 0 ] && [ "$#" = 2 ] && [ -f "$source_driver" ] || die 'usage, as root: secrets-trial.sh DRIVER VERSION'
version="$2"
desk=veranda-desk
host=veranda-host
home="/home/$host"
files="/home/$desk/values"
app=4000000001
installation=4000000002
failed=0

part() { printf '\n== %s\n' "$*"; }
as() { # <account> <command...>
  local account="$1"
  shift
  runuser -u "$account" -- env -i HOME="/home/$account" USER="$account" LOGNAME="$account" SHELL=/bin/bash \
    PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 SSH_AUTH_SOCK="/home/$desk/agent" "$@"
}
on_host() { # <command line>: a login of the host account, as over the network
  as "$desk" ssh -n -o BatchMode=yes "$host@127.0.0.1" "$1"
}
store="/home/$desk/store"
server=''
driver() { # <arguments...>
  local rc=0
  printf -- '-- %s\n' "${*//"$files/"/}"
  as "$desk" timeout 2400 "/home/$desk/driver" "$store" "$server" "$@" 2>&1 | tee -a "/home/$desk/logs/driver.log" || rc=$?
  printf 'rc %s\n' "$rc"
}
compare() { python3 -I "$root/dev/e2e/secrets-trial.py" "$home" "$@" || failed=1; }
# A replaced key reaches the file that GitHub access reads only with a second operation.
old_key_stays() { # <file>
  local said
  said="$(python3 -I "$root/dev/e2e/secrets-trial.py" "$home" connection "$1" "$app" "$installation" || true)"
  if grep -q '^FAIL the host uses the sent key' <<<"$said"; then
    echo 'KNOWN GAP the host still uses the key from before'
  else
    echo 'FAIL the gap is closed or something else is wrong'
    failed=1
  fi
}
in_yard() { # <command line>
  incus --project subyard exec yard -- runuser -l dev -c "$1" </dev/null 2>&1 | head -c 1500 || true
}
yard_git() {
  printf 'yard reports: '
  in_yard 'subyard-github status --git || echo "rc $?"'
  printf 'yard mode: %s, rewrites %s, fragment %s\n' \
    "$(in_yard 'git config --includes --get subyard.githubGitMode || echo none')" \
    "$(in_yard 'git config --includes --get-regexp "^url\.subyard-github" | wc -l')" \
    "$(in_yard 'test -e ~/.config/subyard/github-git.conf && echo there || echo absent')"
  printf 'lines of Git about the helper of Subyard: %s\n' \
    "$(in_yard 'GIT_TERMINAL_PROMPT=0 GIT_TRACE=1 timeout 60 git ls-remote https://github.com/octocat/no-such-repository 2>&1 | grep -c "subyard-github"')"
}
broker() {
  printf 'command with GitHub access: '
  in_yard 'timeout 60 subyard-github run -- true; echo "rc $?"'
}
delete_connection() {
  local id
  for id in $(on_host '.local/bin/yard keys list' | grep -F github-app | grep -o 'cred-[a-f0-9]\{32\}' | sort -u); do
    on_host ".local/bin/yard keys delete $id --yes" 2>&1 | tail -n 3 || true
  done
  compare count github-app
}

part 'Accounts and invented values'
useradd --create-home --shell /bin/bash "$desk"
useradd --create-home --shell /bin/bash --password '*' "$host"
chmod 0711 "$home"
echo "$host ALL=(ALL) NOPASSWD: ALL" >"/etc/sudoers.d/$host"
install -m 0755 -o "$desk" "$source_driver" "/home/$desk/driver"
install -d -m 0700 -o "$desk" "/home/$desk/.ssh" "/home/$desk/logs" "$files"
install -d -m 0700 -o "$host" "$home/.ssh"
as "$desk" ssh-keygen -q -t ed25519 -N '' -f "/home/$desk/.ssh/id_ed25519"
install -m 0600 -o "$host" "/home/$desk/.ssh/id_ed25519.pub" "$home/.ssh/authorized_keys"
as "$desk" ssh-agent -a "/home/$desk/agent" >/dev/null
as "$desk" ssh-add -q "/home/$desk/.ssh/id_ed25519"
# The images give every login the configuration folder of the runner's own account.
grep -o '^[A-Z_]*=' /etc/environment | grep -i 'xdg\|home' || true
sed -i '/^XDG_/d' /etc/environment
systemctl start ssh
printf '127.0.0.1 %s\n' "$(cut -d' ' -f1,2 /etc/ssh/ssh_host_ed25519_key.pub)" >"/home/$desk/.ssh/known_hosts"
chown "$desk" "/home/$desk/.ssh/known_hosts"
loginctl enable-linger "$host"
as "$desk" python3 -I - "$files" <<'PY'
import os, pathlib, secrets, subprocess, sys
folder = pathlib.Path(sys.argv[1])
os.umask(0o077)
word = lambda: secrets.token_urlsafe(30)
values = {
    "plain": word(), "break": word() + "\n", "odd": f"  {word()} $HOME `x` \"'\\ \u00e4\u2713\t{word()} ",
    "lines": "\n".join(word() for _ in range(5)) + "\n\n", "long": "".join(secrets.token_hex(32) for _ in range(1500)),
    "local": word(), "cut": word(),
}
for name, value in values.items():
    (folder / name).write_bytes(value.encode())
for name in ("first", "second"):
    made = subprocess.run(["openssl", "genrsa", "-traditional", "2048"], capture_output=True, check=True).stdout
    assert made.endswith(b"-----\n")
    (folder / f"{name}.pem").write_bytes(made)
    (folder / f"{name}-no-break.pem").write_bytes(made.rstrip(b"\n"))
PY

part "Subyard $version"
install -d -m 0755 /opt/trial
curl -fsSL -A Veranda -o /opt/trial/install.sh \
  "https://github.com/subyard/subyard/releases/download/v$version/subyard-install.sh"
on_host "bash /opt/trial/install.sh --version $version --yes" >/root/install.log 2>&1 \
  || { tail -n 40 /root/install.log; die 'no installation'; }
[ "$(on_host '.local/bin/yard version')" = "yard $version" ] || die 'another version'
python3 "$root/dev/fetch-engines.py" --release "$version" /root/release >/dev/null
engine="$(find "$home" -type f -path '*/bin/yard-engine')"
printf '%s\n' "$engine"
cmp "$engine" /root/release/runtime/bin/yard-engine || die 'not the engine of dev/engines.json'
echo 'PASS the engine is that of dev/engines.json'
date -u +%T
on_host '.local/bin/yard init --yes' >/root/init.log 2>&1 || { tail -n 60 /root/init.log; die 'no yard'; }
date -u +%T
on_host '.local/bin/yard status' || true

part 'Connect the server'
fingerprint="$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | cut -d' ' -f2)"
server="$(as "$desk" "/home/$desk/driver" "$store" connect "$host@127.0.0.1" "$fingerprint" | sed -n 's/^saved //p')"
[ -n "$server" ] || die 'not connected'
driver list

part 'Points 5, 6, 8: add and replace a secret'
driver add trial-plain "$files/plain"
compare stored trial-plain "$files/plain"
for name in break odd lines long; do
  driver replace trial-plain "$files/$name"
  compare stored trial-plain "$files/$name"
done
driver add trial-odd "$files/odd"
compare stored trial-odd "$files/odd"
part 'The same on this computer without SSH'
install -d -m 0700 -o "$host" "$home/values"
install -m 0600 -o "$host" "$files/local" "$home/values/local"
install -m 0755 "$source_driver" /opt/trial/driver
on_host "PATH=\$HOME/.local/bin:\$PATH /opt/trial/driver \$HOME/store local add trial-local \$HOME/values/local" 2>&1 || true
compare stored trial-local "$files/local"

part 'Point 1 before the connection, in a yard without the environment'
on_host '.local/bin/yard profile disable github --yes' 2>&1 | tail -n 5 || true
driver question default
driver progress default

part 'Points 1, 5, 6, 7: connect GitHub, key without last line break'
driver setup default "$app" "$installation" "$files/first-no-break.pem"
compare connection "$files/first-no-break.pem" "$app" "$installation"
driver question default
driver setup default "$app" "$installation" "$files/second.pem"
compare connection "$files/first-no-break.pem" "$app" "$installation"

part 'Point 2: enable, choose, apply'
driver operation default enable
driver question default
yard_git
driver operation default git-on
driver operation default git-off
driver operation default git-on
yard_git
driver operation default apply
driver question default
yard_git
part 'Point 11: on'
broker

part 'Point 7: replace the key, with and without last line break'
driver replace github-app "$files/second.pem"
old_key_stays "$files/second.pem"
driver ask default global
driver ask default staging
on_host '.local/bin/yard keys status; .local/bin/yard check --json | jq -c ".. | objects | select((.id? // .code? // .name? // \"\") | tostring | test(\"key|cred|consumer\"))"' 2>&1 | head -n 40 || true
driver question default
driver progress default
driver operation default materialize
compare connection "$files/second.pem" "$app" "$installation"
driver ask default global
on_host '.local/bin/yard keys status' 2>&1 | head -n 40 || true
broker
driver replace github-app "$files/first-no-break.pem"
old_key_stays "$files/first-no-break.pem"
driver operation default materialize
compare connection "$files/first-no-break.pem" "$app" "$installation"

part 'Points 2 and 11: off'
driver operation default git-off
yard_git
driver operation default apply
yard_git

part 'Point 10: the connection ends after the value was sent'
driver add trial-time "$files/plain"
for delay in 0 2 5 10 20 40 80 150 300 600; do
  driver add "trial-cut-$delay" "$files/long" "$delay"
  compare count "trial-cut-$delay"
done
for delay in 0 10 40 150 400; do
  compare count trial-time
  driver replace trial-time "$files/long" "$delay"
  compare count trial-time
done
driver replace trial-time "$files/cut"
compare stored trial-time "$files/cut"

part 'Point 7: a new connection, key with last line break'
delete_connection
driver progress default
driver setup default "$app" "$installation" "$files/second.pem"
compare connection "$files/second.pem" "$app" "$installation"
broker

part 'Point 10: the same for the connection of GitHub'
for delay in 0 5 15 30 60 100; do
  delete_connection
  driver setup default "$app" "$installation" "$files/first.pem" "$delay"
  compare count github-app
  if [ -e "$home/.config/subyard/generated/github/connection.json" ]; then
    compare connection "$files/first.pem" "$app" "$installation"
  else
    echo 'the host has no connection file'
  fi
done

part 'The values are nowhere else'
compare leaks "$files/plain" "$files/break" "$files/odd" "$files/lines" "$files/long" "$files/local" "$files/cut" \
  "$files/first.pem" "$files/second.pem"
[ "$failed" = 0 ] || die 'a comparison failed'
echo 'secrets-trial: passed'
