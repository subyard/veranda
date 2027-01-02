#!/usr/bin/env bash
# Root: the desktop is that of the account that owns the yard. Herdr in short, then Orca.
set -uo pipefail
# shellcheck source=dev/trial/common.sh
. "$(dirname "$0")/common.sh"
LEG=local DESK=tester
display; veranda
head_ 'point 3, on this computer: the page is opened, both apps are closed'
ui text | head -40; procs before; sampler /var/tmp/s1; apps_page 'This computer'; ui wait 60 'Ready in this yard'; sleep 20
sampled /var/tmp/s1; procs after; page; shot apps-first
head_ 'points 2 and 5: connect Herdr'
ui click '^Connect Herdr$'; ui wait 60 'Review the plan'; go connect-plan; ui wait 90 'Connected as'; page; shot connected; machines; state
ui click '^Open Herdr$'; sleep 20; procs 'after Open Herdr'; wins; shot herdr-open; as tester 'herdr-app ls 2>&1 | head -40'

head_ 'another device: its key goes into the yard'
dismiss; as phone 'ssh-keygen -q -t ed25519 -N "" -C phone -f ~/t/k1'
ui menu 'More for Herdr' '#0 ^Connect a phone'; sleep 4; ui dialog; shot device
ui fill 'Name of the device' 'my phone'; ui fill 'Public SSH key of the device' - < "$H/phone/t/k1.pub"
ui click '^Allow device'; ui wait 60 'Review the plan' && go device-plan; state; dismiss; page
port="$(incus --project subyard config show yard --expanded | grep -oE 'listen: tcp:127.0.0.1:[0-9]+' | head -1 | grep -oE '[0-9]+$')"; echo "port $port"
as phone "ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o IdentitiesOnly=yes -o BatchMode=yes -i ~/t/k1 -p $port dev@127.0.0.1 'echo the phone is in: \$(id -un)' 2>&1 | grep -v Warning"

head_ 'point 6, on this computer: turn Herdr off, then disconnect from the menu'
ui click '^Turn off Herdr$'; sleep 3; ui dialog; shot off-question; ui click 'Continue anyway' 5
ui wait 60 'Review the plan' && go off-anyway; ui click Details 5; sleep 2; ui dialog; shot off-refused; ui click Close 3; dismiss; state
ui menu 'More for Herdr' '#1 ^Disconnect'; sleep 4; ui dialog; shot disconnect; ui last; sleep 6; page; machines
ui click '^Turn off Herdr$'; sleep 3; ui wait 60 'Review the plan' && go off-again; state; dismiss

head_ 'point 4: Orca without Tailscale'
command -v tailscale || echo 'no tailscale here'
page; ui click '^Turn on Orca$'; sleep 15; ui dialog && go orca-on-none
page; ui text | tail -n 8; shot orca-no-tailscale; ui click Details 3; sleep 2; ui dialog; ui click Close 3; dismiss
head_ 'the same with a configured loopback endpoint'
rpc run config set ORCA_ADVERTISE_HOST 127.0.0.1 --scope yard 2>&1 | brief; rpc run orca up 2>&1 | brief; state
ui click Refresh; sleep 12; page; shot orca-loopback
head_ 'a stand-in for the tailscale command: no account, no network of Tailscale, one address on a dummy interface'
rpc run orca down 2>&1 | brief; rpc run config unset ORCA_ADVERTISE_HOST --scope yard 2>&1 | brief
ip link add trial0 type dummy && ip addr add 100.101.102.103/32 dev trial0 && ip link set trial0 up
echo '100.101.102.103 apps-trial.tail.test' >> /etc/hosts
install -m 755 "$T/tailscale-stand-in.sh" /usr/local/bin/tailscale
ui click Refresh; sleep 10; page; ui click '^Turn on Orca$'; ui wait 60 'Review the plan' && go orca-on; state; dismiss
sampler /var/tmp/s2; ui click Refresh; sleep 25; sampled /var/tmp/s2; page; shot orca-ready; procs 'Orca up in the yard, the page read'
head_ 'points 4 and 5: pair Orca of this computer'
ui click '^Connect Orca$'; ui wait 60 'Review the plan'; go pair; sleep 5; ui text | tail -n 12; ui wait 60 'Paired with Orca'; page; shot orca-paired
as tester 'orca-ide environment list --json' | python3 "$T/facts.py" orca
head_ 'point 1: Open Orca, closed before'
procs before; dismiss; ui click '^Open Orca$'; sleep 30; procs 'after Open Orca'; wins; shot orca-open
head_ 'Open Orca again while it runs'
ui click '^Open Orca$'; sleep 12; procs 'second press'; wins; shot orca-again
as tester 'timeout 40 orca-ide open --json; echo "rc $?"' | head -20
head_ 'the link for another device goes to the clipboard'
ui menu 'More for Orca' '#0 ^Connect a phone'; ui wait 60 'Review the plan' && go pair-phone; ui wait 30 'Copied the pairing link'; page
# The link stays in files of this runner that only its account can read, and is never printed.
as tester 'umask 077; timeout 5 xclip -selection clipboard -o > ~/t/link'; install -o phone -g phone -m 600 "$H/tester/t/link" "$H/phone/t/link"
echo "link: $(wc -c < "$H/phone/t/link") bytes, starts as a pairing link: $(grep -c '^orca://pair' "$H/phone/t/link")"
as phone 'orca-ide environment add --name from-phone --pairing-code "$(cat ~/t/link)" --json > ~/t/add.json 2>&1; echo "add rc $?"'
python3 "$T/facts.py" added < "$H/phone/t/add.json"
as phone 'orca-ide status --environment from-phone --json' | python3 "$T/facts.py" status
echo 'the same link once more, and a broken one:'
as phone 'orca-ide environment add --name again --pairing-code "$(cat ~/t/link)" --json 2>&1' | python3 "$T/facts.py" added
as phone 'orca-ide environment add --name broken --pairing-code "orca://pair?code=broken" --json 2>&1' | python3 "$T/facts.py" added
truncate -s 0 "$H/phone/t/link" "$H/phone/t/add.json" "$H/tester/t/link"
echo 'a minute later the clipboard has this many bytes:'; sleep 62; as tester 'timeout 5 xclip -selection clipboard -o 2>/dev/null | wc -c'
head_ 'disconnect Orca here'
dismiss; ui click '^Check again$'; sleep 15; page; ui menu 'More for Orca' '#1 ^Disconnect'; sleep 4; ui dialog; shot orca-disconnect; ui last; sleep 8; page; shot orca-disconnected
as tester 'orca-ide environment list --json' | python3 "$T/facts.py" orca
head_ 'what the log of Veranda says'
tail -n 20 "$H/tester/t/veranda.log"; cut -c1-300 "$H/tester/.local/share/subyard/veranda/rpc-errors.log" | tail -n 20
