#!/usr/bin/env bash
# Installs the newest Subyard with the client library, here and over SSH, on a disposable machine.
# DRIVER is the built example install_check. It needs the network, and root for two new accounts.
# With --prepared it also updates an account whose yard was set up by Subyard 0.42.1. That takes
# some minutes and needs Incus.
# Usage: veranda-install.sh DRIVER [--prepared]
set -Eeuo pipefail
umask 022
cd /

die() { printf 'veranda-install: %s\n' "$*" >&2; exit 1; }
if [ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; then
  :
elif [ "${SUBYARD_E2E_VM:-}" = 1 ] && [ -r /run/subyard-e2e-lease.json ]; then
  :
else
  die 'run on an allocated VM or a hosted runner'
fi
[ "$(id -u)" = 0 ] || die 'needs root for the accounts'
usage='usage: veranda-install.sh DRIVER [--prepared]'
[ "$#" -ge 1 ] && [ "$#" -le 2 ] && [ -f "$1" ] && [ "${2:---prepared}" = --prepared ] || die "$usage"
prepared="${2:-}"
desk=veranda-desk
host=veranda-host
old=veranda-old
! id "$desk" >/dev/null 2>&1 && ! id "$host" >/dev/null 2>&1 || die 'the accounts exist already'

wait_for=''
work="$(mktemp -d)"
chmod 0755 "$work"
install -m 0755 "$1" "$work/driver"
useradd --create-home --shell /bin/bash "$desk"
# No password, but not locked: without PAM, sshd refuses a locked account.
useradd --create-home --shell /bin/bash --password '*' "$host"
finish() {
  local result="$?"
  [ "$result" = 0 ] || tail -n 40 "$work"/*.log
  exit "$result"
}
trap finish EXIT

as() { # <account> <command...>
  local account="$1"
  shift
  runuser -u "$account" -- env -i HOME="/home/$account" USER="$account" LOGNAME="$account" SHELL=/bin/bash \
    PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 SSH_AUTH_SOCK="/home/$desk/agent" "$@"
}
driver() { # <log> <arguments...>
  local log="$work/$1.log"
  shift
  as "$desk" ${wait_for:+"INSTALL_CHECK_WAIT=$wait_for"} "$work/driver" "/home/$desk/store" "$@" >"$log" 2>&1
}
reach() { # <log> <text> <job>
  for _ in $(seq 2400); do
    ! grep -qF -- "$2" "$work/$1.log" 2>/dev/null || return 0
    kill -0 "$3" 2>/dev/null || break
    sleep 0.05
  done
  die "$1: did not reach: $2"
}
expect() { # <log> <text>
  grep -qF -- "$2" "$work/$1.log" || die "$1: no line with: $2"
  printf 'ok %s: %s\n' "$1" "$2"
}
no_leftovers() {
  local left
  left="$(find /tmp -maxdepth 1 -name 'veranda-install.*')"
  [ -z "$left" ] || die "a temporary directory stays: $left"
}
until_gone() {
  for _ in $(seq 240); do
    [ -n "$(find /tmp -maxdepth 1 -name 'veranda-install.*')" ] || return 0
    sleep 0.5
  done
  die 'the installation did not end'
}
found() { # <account>
  as "$1" "/home/$1/.local/bin/yard" version
  as "$1" bash -lc 'command -v yard'
}

driver local local
expect local 'installed None'
expect local 'stage Installing'
expect local 'installed 0.'
no_leftovers
found "$desk"

# The same release again completes an interrupted installation and asks GitHub for less.
driver again local
expect again 'installed Some('
expect again 'installed 0.'
no_leftovers

install -d -m 0700 -o "$desk" "/home/$desk/.ssh"
install -d -m 0700 -o "$host" "/home/$host/.ssh"
as "$desk" ssh-keygen -q -t ed25519 -N '' -f "/home/$desk/.ssh/id_ed25519"
install -m 0600 -o "$host" "/home/$desk/.ssh/id_ed25519.pub" "/home/$host/.ssh/authorized_keys"
as "$desk" ssh-agent -a "/home/$desk/agent" >/dev/null
as "$desk" ssh-add -q "/home/$desk/.ssh/id_ed25519"
fingerprint="$(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | cut -d' ' -f2)"
server="$host@127.0.0.1"

# This one is reviewed before anything is installed and starts after it.
wait_for="/home/$desk/stale-may-start"
driver stale new "$server" "$fingerprint" &
stale=$!
reach stale waiting "$stale"
wait_for=''

# The connection ends in the middle: the result is unknown and the installation goes on.
driver cut new "$server" "$fingerprint" &
job=$!
reach cut 'stage Installing' "$job"
pkill -KILL -u "$host" -x sshd || pkill -KILL -u "$host" -x sshd-session || die 'found no connection to cut'
wait "$job"
expect cut 'failed Unknown'
until_gone
found "$host"

as "$desk" touch "/home/$desk/stale-may-start"
wait "$stale"
expect stale 'installed None'
expect stale 'failed Changed'
no_leftovers

# Two at once: the second is reviewed before, and starts while the first one installs.
wait_for="/home/$desk/second-may-start"
driver second new "$server" "$fingerprint" &
second=$!
reach second waiting "$second"
wait_for=''
driver first new "$server" "$fingerprint" &
first=$!
reach first 'stage Installing' "$first"
as "$desk" touch "/home/$desk/second-may-start"
wait "$second"
expect second 'failed Busy'
if grep -qE '^(installed|failed)' "$work/first.log"; then die 'the two did not overlap'; fi
wait "$first"
expect first 'installed 0.'
no_leftovers

# With Subyard there the server can be saved, and its saved connection updates it.
driver save save "$server" "$fingerprint"
id="$(sed -n 's/^saved //p' "$work/save.log")"
driver saved saved "$id"
expect saved 'installed 0.'
no_leftovers
found "$host"

if [ -n "$prepared" ]; then
  # An update whose account may do everything with its password. For the setup it needs none.
  curl -fsSL -A Veranda -o "$work/older.sh" \
    https://github.com/subyard/subyard/releases/download/v0.42.1/subyard-install.sh
  useradd --create-home --shell /bin/bash --password '*' "$old"
  rule="/etc/sudoers.d/$old"
  echo "$old ALL=(ALL) NOPASSWD: ALL" >"$rule"
  as "$old" bash "$work/older.sh" --version 0.42.1 --yes >"$work/older.log" 2>&1
  install -d -m 0700 -o "$old" "/home/$old/.ssh"
  install -m 0600 -o "$old" "/home/$desk/.ssh/id_ed25519.pub" "/home/$old/.ssh/authorized_keys"
  as "$old" "/home/$old/.local/bin/yard" init --yes >"$work/init.log" 2>&1
  echo "$old ALL=(ALL) ALL" >"$rule"
  driver refused new "$old@127.0.0.1" "$fingerprint"
  expect refused 'failed NeedsAdministrator'
  [ "$(as "$old" "/home/$old/.local/bin/yard" version)" = 'yard 0.42.1' ] \
    || die 'the refused update changed the installed version'
  no_leftovers
  echo "$old ALL=(ALL) NOPASSWD: ALL" >"$rule"
  driver allowed new "$old@127.0.0.1" "$fingerprint"
  expect allowed 'installed Some("0.42.1")'
  expect allowed 'installed 0.'
  new="$(sed -n 's/^installed //p' "$work/allowed.log")"
  [ "$(as "$old" "/home/$old/.local/bin/yard" version)" = "yard $new" ] || die 'the update is not active'
  as "$old" "/home/$old/.local/bin/yard" status >"$work/status.log" 2>&1
  expect status 'release  OK (ready)'
  no_leftovers
fi
echo 'veranda-install: passed'
