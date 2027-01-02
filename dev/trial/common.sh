# shellcheck shell=bash
# Sourced by the trial's root scripts on a disposable GitHub-hosted runner.
T="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT=/var/tmp/trial-out
H=/home
PW='Invented-pw-1' # of an account that exists only on this runner
{ [ "${GITHUB_ACTIONS:-}" = true ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; } || { echo 'only on a hosted runner' >&2; exit 2; }
[ "$(id -u)" = 0 ] || exit 2
mkdir -p "$OUT"; chmod 755 "$OUT"
head_() { printf '\n#### %s  [%s]\n' "$*" "$(date +%T)"; }
# as ACCOUNT TEXT: a login of its own, as on a desktop.
as() {
  runuser -l "$1" -c "export PATH=\$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin DISPLAY=:77 DBUS_SESSION_BUS_ADDRESS=unix:path=\$XDG_RUNTIME_DIR/bus GDK_BACKEND=x11 GSK_RENDERER=cairo GTK_A11Y=atspi LIBGL_ALWAYS_SOFTWARE=1 VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json LANG=C.UTF-8; [ -S ~/.agent.sock ] && export SSH_AUTH_SOCK=\$HOME/.agent.sock; [ -f ~/t/agent ] && export SSH_AUTH_SOCK=\$(cat ~/t/agent); cd ~/t; $2"
}
rpc() { as tester "python3 ~/t/rpc.py -Y default $*"; }
brief() { grep -E 'ERROR|plan confirm|consequence|FINAL|closed' | grep -v '^ *consequence' | cut -c1-260; }
incusy() { incus --project subyard exec yard -- "$@"; }
# DESK is the account whose desktop is in use.
ui() { local words; printf -v words '%q ' "$@"; as "$DESK" "python3 /opt/trial/ui.py $words"; }
# The rows of Herdr and Orca, the computers with access, and what stands at the bottom.
page() {
  ui text | awk '!/^(label|list item|push button|check box|heading).*/ {next} $0 == last {next} {last = $0}
    /^heading: Apps$/ {on = 1} /: VS Code$/ {on = 0} /^heading: Computers with access/ {on = 1} /: Save report/ {on = 0; tail = 1} on {print "  " $0}
    tail && /^(label|push button)/ && !/: (Refresh|More actions|Minimize|Maximize|Close|Save report)$/ {print "  bottom " $0}'
}
# The dialog of a plan; its title is not told by every version of GTK.
plan() { ui wait "${1:-60}" 'This confirmation works once'; }
shot() {
  as "$DESK" "python3 /opt/trial/ui.py shot ~/t/shot.png ${2:-}" && install -m 644 "$H/$DESK/t/shot.png" "$OUT/$LEG-$1.png"
}
procs() {
  echo "-- processes of $DESK: $*"
  pgrep -u "$DESK" -af 'herdr|[oO]rca|(^|/)hc( |$)' | grep -v 'runuser\|bash -c\|ui.py' | cut -d' ' -f2- | cut -c1-150 | sort | uniq -c | sort -rn | head -14
}
wins() {
  # shellcheck disable=SC2016
  as "$DESK" 'for w in $(xdotool search --onlyvisible --name "..*"); do echo "window: $(xdotool getwindowname $w | cut -c1-80) (pid $(xdotool getwindowpid $w 2>/dev/null))"; done' | sort | uniq -c
}
# What starts from now on, seen ten times a second: sampler FILE, later sampled FILE.
sampler() {
  rm -f /var/tmp/stop
  python3 "$T/sampler.py" "$DESK" "$1" &
  SAMPLER=$!
}
sampled() {
  touch /var/tmp/stop; wait "$SAMPLER"; rm -f /var/tmp/stop
  echo '-- programs of Herdr and Orca that started meanwhile (seconds, command):'
  head -n "${2:-25}" "$1"
}
display() {
  as "$DESK" '(setsid Xvfb :77 -screen 0 1500x1000x24 -nolisten tcp -ac >/dev/null 2>&1 &); sleep 2; (setsid openbox >/dev/null 2>&1 &); sleep 1; dbus-update-activation-environment --systemd DISPLAY 2>/dev/null; gsettings set org.gnome.desktop.interface toolkit-accessibility true 2>/dev/null; true'
}
veranda() { as "$DESK" '(setsid /usr/bin/veranda >> ~/t/veranda.log 2>&1 &); sleep 6'; }
unveranda() {
  ui click Close 5; sleep 3
  if pgrep -u "$DESK" -x veranda >/dev/null; then echo 'still runs, ended by signal'; pkill -u "$DESK" -x veranda; sleep 2; fi
}
# go NAME accepts the open plan and answers a question for the administrator password.
go() {
  echo "-- the plan: $1"; ui dialog; shot "$1"
  ui last || return 1
  settle "$1"
}
settle() {
  local turn text=''
  for turn in $(seq 100); do
    sleep 2; text="$(ui text)"
    if grep -q 'password field' <<<"$text"; then
      echo '-- a password is asked for'; ui dialog; shot "$1-password"
      ui fill '*' "$PW"; ui click Continue
      continue
    fi
    if grep -qE '^button \*: (Dismiss|Review again)$' <<<"$text"; then break; fi
    if [ "$turn" -gt 8 ] && ! grep -qE '^button.*: Cancel$' <<<"$text"; then break; fi
  done
  echo '-- after it:'; tail -n 6 <<<"$text"
}
dismiss() { ui click Dismiss 2 >/dev/null; }
apps_page() { ui click "^$1.* / default\$" 40; sleep 1; ui click Apps 20; }
state() {
  rpc read resource.list | python3 "$T/facts.py" resources
  rpc read access.list | python3 "$T/facts.py" access
}
machines() { as "$DESK" 'hc machine ls --json' | python3 "$T/facts.py" machines; }
