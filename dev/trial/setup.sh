#!/usr/bin/env bash
# Root on a disposable runner: the accounts, the released Subyard with a yard, the released Herdr and Orca,
# the built window. setup.sh GUI_DIRECTORY
set -euo pipefail
# shellcheck source=dev/trial/common.sh
. "$(dirname "$0")/common.sh"
V=0.45.0
export DEBIAN_FRONTEND=noninteractive
# The image sets one configuration folder for every login; each account needs its own.
echo "XDG lines in /etc/environment: $(grep -c XDG_ /etc/environment || true)"
sed -i '/^XDG_/d' /etc/environment
systemctl start ssh
head_ accounts
useradd -m -s /bin/bash -G sudo tester
for u in laptop phone; do useradd -m -s /bin/bash "$u"; done
printf 'tester:%s\n' "$PW" | chpasswd
# /opt of the image can be written by everybody, which Veranda refuses for its password helper.
install -d -m 755 /opt/trial /usr/libexec/subyard-veranda
install -m 755 "$T"/ui.py /opt/trial/
install -m 755 "$1/veranda" /usr/bin/veranda
install -m 755 "$1/veranda-askpass" /usr/libexec/subyard-veranda/askpass
for u in tester laptop phone; do
  chmod 711 "$H/$u"; loginctl enable-linger "$u"
  install -d -o "$u" -g "$u" -m 700 "$H/$u/t"
  # shellcheck disable=SC2016
  runuser -l "$u" -c 'echo "$USER: config ${XDG_CONFIG_HOME:-unset}, runtime $XDG_RUNTIME_DIR"; test -S $XDG_RUNTIME_DIR/bus && echo "session bus"'
done
install -o tester -m 755 "$T/rpc.py" "$H/tester/t/rpc.py"
printf '#!/bin/sh\necho %s\n' "$PW" > "$H/tester/t/helper.sh"; chown tester "$H/tester/t/helper.sh"; chmod 700 "$H/tester/t/helper.sh"
# The laptop logs in to the server with a key that its agent holds.
for u in laptop tester; do
  as "$u" 'ssh-keygen -q -t ed25519 -N "" -C computer -f ~/t/k1; ssh-agent -a ~/.agent.sock >/dev/null; SSH_AUTH_SOCK=~/.agent.sock ssh-add -q ~/t/k1'
done
install -d -o tester -g tester -m 700 "$H/tester/.ssh"
install -o tester -g tester -m 600 "$H/laptop/t/k1.pub" "$H/tester/.ssh/authorized_keys"
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | cut -d' ' -f2 > /var/tmp/host-fingerprint
head_ "Subyard $V"
mkdir -p /root/dl
curl -fsSL -o /root/dl/subyard-install.sh "https://github.com/subyard/subyard/releases/download/v$V/subyard-install.sh"
install -o tester -m 755 /root/dl/subyard-install.sh "$H/tester/t/subyard-install.sh"
as tester "./subyard-install.sh --version $V --yes" 2>&1 | tail -5
as tester 'yard version'
rpc run init > /root/init.log 2>&1 || true
brief < /root/init.log | tail -12; tail -3 "$H/tester/t/stderr.log" | cut -c1-400
head_ 'Herdr in the yard, one project'
rpc run herdr up 2>&1 | brief
rpc run clone https://github.com/octocat/Hello-World.git hello 2>&1 | brief
state
head_ 'Herdr and Orca on this computer, from their releases'
for u in laptop tester; do
  as "$u" 'mkdir -p ~/dl; curl -fsSL -o ~/dl/install.sh https://releases.herdr.dev/app/install.sh && sh ~/dl/install.sh' 2>&1 | tail -3
  as "$u" 'hc --version; ls ~/.local/bin'
done
U=https://github.com/stablyai/orca/releases/latest/download; cd /root/dl
curl -fsSL "$U/latest-linux.yml" > latest-linux.yml; grep -E '^version' latest-linux.yml
f=$(grep -oE '[^ ]*amd64\.deb' latest-linux.yml | head -1); curl -fsSL -o orca.deb "$U/$f"
want=$(grep -A1 "url: $f" latest-linux.yml | sed -n 's/.*sha512: //p'); have=$(openssl dgst -sha512 -binary orca.deb | base64 -w0)
if [ "$want" = "$have" ]; then echo 'sha512 ok'; else echo 'sha512 WRONG'; exit 1; fi
apt-get install -y -qq ./orca.deb >/dev/null 2>&1; ls -la /usr/bin/orca-ide
ls /usr/share/vulkan/icd.d
echo '-- nothing of them runs yet:'; pgrep -af 'herdr|[oO]rca' | grep -v setup.sh | cut -c1-150 || true
