#!/usr/bin/env bash
# Root: the desktop is that of laptop, which reaches the yard over the server tester@127.0.0.1.
set -uo pipefail
# shellcheck source=dev/trial/common.sh
. "$(dirname "$0")/common.sh"
LEG=server DESK=laptop
display; veranda
head_ 'the server is connected in the window'
ui text | head -30
ui click '^Connect a server$'; sleep 1; ui fill 'Server address' 'tester@127.0.0.1'; ui click Continue
ui wait 60 "$(cat /var/tmp/host-fingerprint)"; ui text | tail -n 25; shot connect
ui click '^Accept' 15; sleep 2; ui wait 90 'Open server'; ui click 'Open server' 10; sleep 8; ui text | head -50
ui text | grep -q '^list item.*: tester.* / default$' || { echo 'the server is not connected, so nothing else can be tried'; shot no-server; exit 1; }

head_ 'point 3: the page is opened, both apps are installed and closed'
procs before; as laptop 'ls -A ~ ~/.config ~/.local/state 2>/dev/null' > /var/tmp/files-before
sampler /var/tmp/s1; apps_page tester; ui wait 60 'Ready in this yard'; sleep 20; sampled /var/tmp/s1; procs after
as laptop 'ls -A ~ ~/.config ~/.local/state 2>/dev/null' | diff /var/tmp/files-before -; page; shot apps-first

head_ 'points 2 and 5: connect; the yard does not know the key'
ui click '^Connect Herdr$'; plan 60; go connect-plan
ui wait 90 'Connected as'; page; shot connected; machines; state

head_ 'points 1 and 2: Open Herdr, closed before'
ui click '^Open Herdr$'; sleep 20; procs 'after Open Herdr'; wins; shot herdr-open as-is
as laptop 'herdr-app ls 2>&1 | head -40'
head_ 'Open Herdr again while it runs'
ui click '^Open Herdr$'; sleep 10; procs 'after the second press'; wins; shot herdr-again as-is
head_ 'the window of Herdr closed, its service still runs, then Open Herdr'
pkill -u laptop -x herdr-app; sleep 3; procs closed; ui click '^Open Herdr$'; sleep 12; procs opened; wins

head_ 'point 6: stop with Herdr connected, over the server'
ui click Overview; sleep 2; ui click '^Stop'; sleep 2; ui dialog; shot stop-question
ui click 'Continue anyway'; plan 60; go stop-anyway; ui text | tail -n 12
ui click Details 5; sleep 2; ui dialog; shot stop-refused
ui click '^Disconnect Herdr here'; sleep 4; ui dialog; shot disconnect-question; ui last; sleep 6; ui text | tail -n 12; machines; procs 'after the disconnection'
head_ 'the next try'
dismiss; ui click Overview; sleep 2; ui click '^Stop'; sleep 3; go stop-again; state
head_ 'the yard stopped: the page, then Start yard'
dismiss; ui click Apps; sleep 8; page; shot yard-stopped
ui click '^Start yard'; plan 60 && go start; dismiss
ui wait 120 'Ready in this yard'; sleep 5; page; state
head_ 'connect again, then "Disconnect and continue"'
ui click '^Connect Herdr$'; sleep 3; ui dialog && go connect-again; ui wait 90 'Connected as'; dismiss
ui click Overview; sleep 2; ui click '^Stop'; sleep 2; ui click 'Disconnect and continue'; plan 90 && go stop-disconnected; state; dismiss
ui click Apps; sleep 5; ui click '^Start yard'; plan 60 && go start-2; dismiss; ui wait 120 'Ready in this yard'
ui click '^Connect Herdr$'; sleep 3; ui dialog && go connect-3; ui wait 90 'Connected as'; dismiss; page

head_ 'point 7: an agent of an earlier login, the same key'
core() { local p; for p in $(pgrep -u laptop -f 'herdr-core serve'); do echo "service $p $(tr '\0' '\n' < "/proc/$p/environ" | grep SSH_AUTH)"; done; }
core; unveranda
as laptop 'ssh-agent -a ~/.agent2.sock >/dev/null; SSH_AUTH_SOCK=~/.agent2.sock ssh-add -q ~/t/k1; echo ~/.agent2.sock > ~/t/agent'
pkill -u laptop -f "ssh-agent -a $H/laptop/.agent.sock"; pkill -u laptop -x ssh; sleep 2
veranda; apps_page tester; ui wait 60 'Check Herdr' 'Connected as'; page; ui click '^Check Herdr$'; sleep 25; ui click '^Check again$'; ui wait 60 'End service'; page; shot earlier-agent; machines
head_ 'End service with Herdr open'
pgrep -u laptop -x herdr-app >/dev/null || as laptop '(setsid herdr-app >/dev/null 2>&1 &); sleep 10'
ui click '^End service'; sleep 2; ui dialog; shot end-service; ui click 'End service'; sleep 8; page; core; ui click '^Check again$'; sleep 15; page; core; shot end-open
head_ 'End service with Herdr closed'
pkill -u laptop -x herdr-app; sleep 3; ui click '^End service'; sleep 2; ui click 'End service'; sleep 6; page; core; procs
ui click '^Check again$'; ui wait 60 'Connected as'; page; core; shot end-closed

head_ 'point 7: SSH of the yard stopped, its connections ended'
incusy systemctl stop ssh.socket ssh.service; incusy pkill -x sshd; sleep 3; incusy systemctl is-active ssh.service
ui click '^Check again$'; sleep 30; page; shot ssh-stopped
ui click '^Restart yard'; sleep 3; ui dialog; shot restart-question; ui click 'Disconnect and continue' 3
plan 60 && go restart
for turn in 1 2 3; do sleep 4; if ui dialog >/dev/null; then go "restart-next-$turn"; fi; done
ui wait 150 'Ready in this yard' 'Connected as'; page; state; incusy systemctl is-active ssh.service; shot restarted; dismiss

head_ 'point 7: the yard is deleted and made anew under its name'
if ui text | grep -q '^button \*: Connect Herdr'; then ui click '^Connect Herdr$'; ui wait 90 'Connected as'; fi
machines; pkill -u laptop -x herdr-app; sleep 1; as laptop 'hc server stop --json'; sleep 2
rpc run teardown 2>&1 | brief; rpc run init 2>&1 | brief | tail -n 3; rpc run herdr up 2>&1 | brief | tail -n 2; state
ui click Refresh; sleep 10; apps_page tester; sleep 10; page; shot anew-first
for turn in 1 2 3 4 5; do
  echo "-- round $turn"
  for b in 'Allow computer' 'Reconnect' 'Remove entry' 'Connect Herdr' 'Check Herdr'; do
    ui text | grep -qE "^button \*: $b" || continue
    ui click "^$b"; sleep 4; if ui dialog; then go "anew-$turn"; fi; sleep 12; dismiss; break
  done
  page; machines; if ui text | grep -q 'Connected as'; then break; fi
done
shot anew-end; state; procs end
head_ 'what the log of Veranda says'
tail -n 20 "$H/laptop/t/veranda.log"; cut -c1-300 "$H/laptop/.local/share/subyard/veranda/rpc-errors.log" | tail -n 20
