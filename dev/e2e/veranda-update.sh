#!/usr/bin/env bash
# Disposable VM only. Run as root with two production DEBs and a test-origin
# veranda-update binary built from the same commit, in that order.
set -euo pipefail
[[ $EUID = 0 && $# = 3 && -f /run/veranda-disposable ]]
export LC_ALL=C DEBIAN_FRONTEND=noninteractive
root=/opt/veranda-update
mkdir "$root"
cp "$1" "$root/old.deb"
cp "$2" "$root/new.deb"
cp "$3" "$root/fixture"
cd "$root"
helper=/usr/libexec/subyard-veranda/update
rule=/etc/polkit-1/rules.d/00-veranda-test.rules
grep -aq VERANDA_UNSIGNED_TEST_ORIGIN fixture
for v in old new; do
    dpkg-deb -R "$v.deb" "$v"
    install -m755 fixture "$v$helper"
    dpkg-deb -Zgzip -b "$v" "test-$v.deb"
done
apt-get install -y --no-install-recommends "$root/test-old.deb"
[[ $(stat -c '%u:%g:%a' "$helper") = 0:0:755 ]]
[[ $(stat -c '%u:%g:%a' /usr/share/polkit-1/actions/org.subyard.Veranda.policy) = 0:0:644 ]]
pkaction --action-id org.subyard.Veranda.install --verbose
pkaction --action-id org.subyard.Veranda.previous --verbose
useradd -m veranda-test
call() {
    # Keep an unprivileged parent for polkit to identify.
    # shellcheck disable=SC2016
    runuser -u veranda-test -- sh -c '/usr/bin/pkexec --disable-internal-agent /usr/libexec/subyard-veranda/update "$1"; exit $?' sh "$1"
}
authorize() {
    cat > "$rule" <<RULE
polkit.addRule(function(action, subject) {
    if (subject.user == "veranda-test" &&
        (action.id == "org.subyard.Veranda.install" || action.id == "org.subyard.Veranda.previous"))
        return polkit.Result.$1;
});
RULE
    systemctl restart polkit
}
status() {
    echo "expected $1"
    test "$(dpkg-query -W -f='${Version} ${db:Status-Status}' subyard-veranda)" = "$1 installed"
    test "$(runuser -u veranda-test -- /usr/bin/subyard-veranda --version)" = "Subyard Veranda $1"
}
frame() {
    python3 - "$@" <<'PY'
import hashlib, json, struct, sys
data = open(sys.argv[1], 'rb').read()
version = sys.argv[2]
name = f'subyard-veranda_{version}_amd64.deb'
bundle = json.dumps({'VERANDA_UNSIGNED_TEST_ORIGIN': 'refs/tags/v' + version,
    'predicateType':'https://slsa.dev/provenance/v1',
    'subject':[{'name':name,'digest':{'sha256':hashlib.sha256(data).hexdigest()}}]}).encode()
sys.stdout.buffer.write(struct.pack('>II',len(bundle),len(data))+bundle+data)
PY
}
expect() {
    local rc=0
    call "$1" >result || rc=$?
    cat result
    grep -q "^result $2 " result
    if [[ $2 = ok ]]; then test "$rc" = 0; else test "$rc" = 1; fi
}
status 0.1.0
frame test-new.deb 0.1.1 > good
runuser -u veranda-test -- "$helper" check <good
for auth in missing NO; do
    if [[ $auth = NO ]]; then authorize NO; fi
    code=0
    call install <good || code=$?
    echo "$auth exit $code"
    test "$code" = 127
done
authorize YES
cp good bad
printf 'x' >>bad
expect install input <bad
cp good bad
printf '!' | dd of=bad bs=1 seek=1000 conv=notrunc status=none
expect install not-original <bad
frame test-old.deb 0.1.0 >old.frame
expect install not-newer <old.frame
frame test-old.deb 0.1.1 >wrong.frame
expect install not-original <wrong.frame
mount -t tmpfs -o size=1M,mode=755 tmpfs /var/cache/subyard-veranda
expect install space <good
umount /var/cache/subyard-veranda
status 0.1.0
time expect install ok <good
status 0.1.1
expect previous ok </dev/null
status 0.1.0
echo 'round trip passed'
code=0
runuser -u veranda-test -- timeout 5s xvfb-run -a /usr/bin/subyard-veranda || code=$?
test "$code" = 124
dpkg --unpack test-new.deb
expect install not-newer <good
expect previous ok </dev/null
status 0.1.0
echo 'interrupted unpack restored'
dpkg --unpack test-old.deb
expect install interrupted <good
expect previous ok </dev/null
status 0.1.0
echo 'ready to retry'
python3 - <<'PY' &
import fcntl, pathlib, time
with open('/var/lib/dpkg/lock-frontend','r+') as lock:
    fcntl.lockf(lock,fcntl.LOCK_EX)
    pathlib.Path('locked').touch()
    time.sleep(180)
PY
locker=$!
for _ in {1..100}; do [[ -e locked ]] && break; sleep .1; done
test -e locked
time expect install busy <good
kill "$locker"
wait "$locker" || :
status 0.1.0
echo 'busy passed'
# Leave the caller as soon as the package manager stage starts. Both pipes close.
runuser -u veranda-test -- python3 - <<'PY'
import os, subprocess
with open("good","rb") as frame:
    child = subprocess.Popen(["/usr/bin/pkexec", "--disable-internal-agent",
        "/usr/libexec/subyard-veranda/update", "install"], stdin=frame,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    for line in child.stdout:
        if line == b"stage install\n":
            os._exit(0)
    raise SystemExit(1)
PY
for _ in {1..120}; do
    flock -n /run/subyard-veranda-update.lock true && break
    sleep 1
done
status 0.1.1
echo 'outlived caller'
expect previous ok </dev/null
status 0.1.0
echo 'update lane passed'
