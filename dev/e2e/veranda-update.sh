#!/usr/bin/env bash
# Disposable VM only. Supply both production DEBs, the test-origin helper
# and both test-origin desktops, oldest first, built from this checkout.
set -euo pipefail
umask 022
[[ $EUID = 0 && $# = 5 && -f /run/veranda-disposable ]]
source_tree=$(realpath "$(dirname "$0")/../..")
export LC_ALL=C DEBIAN_FRONTEND=noninteractive
root=/opt/veranda-update
mkdir "$root"
(cd "$source_tree" && cp -r --parents desktop/src/window_tests.rs client/src/vocabulary.rs contract/yard-rpc/v1/fixtures dev/e2e/veranda-update.py "$root")
source_tree=$root
cp "$1" "$root/old.deb"
cp "$2" "$root/new.deb"
cp "$3" "$root/fixture"
cp "$4" "$root/gui-old"
cp "$5" "$root/gui-new"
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
# A trusted repository offers both versions with the same control fields but
# different payloads. A matching version alone cannot prove which file won.
mkdir repo
for v in old new; do
    mkdir -p "$v-twin/DEBIAN" "$v-twin/opt"
    cp "$v/DEBIAN/control" "$v-twin/DEBIAN/control"
    echo "$v" >"$v-twin/opt/veranda-repository-payload"
    dpkg-deb -b "$v-twin" "repo/$v.deb"
done
(cd repo && dpkg-scanpackages --multiversion . >Packages)
echo "deb [trusted=yes] file:$root/repo ./" >/etc/apt/sources.list.d/veranda-test.list
apt-get update -qq
apt-cache madison subyard-veranda | tee versions
for version in 0.1.0 0.1.1; do
    grep -F "$version" versions | grep -F "$root/repo"
done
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
    test ! -e /opt/veranda-repository-payload
    local tree=old
    if [[ $1 = 0.1.1 ]]; then tree=new; fi
    cmp "$tree/usr/bin/subyard-veranda" /usr/bin/subyard-veranda
    cmp fixture "$helper"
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
# Neither a stalled caller nor a second local account can hold the transaction.
runuser -u veranda-test -- python3 - <<'PY'
import os, subprocess
read, write = os.pipe()
os.set_blocking(write, False)
try:
    while True:
        os.write(write, b'x' * 4096)
except BlockingIOError:
    pass
os.set_blocking(write, True)
with open("/dev/null", "rb") as empty:
    result = subprocess.run(["/usr/bin/pkexec", "--disable-internal-agent",
        "/usr/libexec/subyard-veranda/update", "install"], stdin=empty,
        stdout=write, stderr=write, timeout=10)
assert result.returncode == 1
PY
test "$(stat -c '%u:%a' /run/subyard-veranda-update.lock)" = 0:600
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
cp -a new missing
echo 'Pre-Depends: veranda-absent-fixture' >>missing/DEBIAN/control
dpkg-deb -Zgzip -b missing missing.deb
frame missing.deb 0.1.1 >missing.frame
expect install system <missing.frame
status 0.1.0
echo 'missing dependency left Veranda untouched'
# Leave room for the original programs but too little for dpkg's incoming copy.
programs=/usr/libexec/subyard-veranda
mount -t tmpfs -o "size=$(($(du -sb "old$programs" | cut -f1) + 1048576)),mode=755" tmpfs "$programs"
cp -a "old$programs/." "$programs/"
expect install space <good
status 0.1.0
umount "$programs"
echo 'failed unpack kept old programs'
# Without dependencies the lock is encountered by dpkg itself. Release it
# after its first refusal. A wrong payload checksum must still fail the update.
cp -a new mismatch
sed -i '/^Depends:/d' mismatch/DEBIAN/control
echo '00000000000000000000000000000000  usr/bin/subyard-veranda' >mismatch/DEBIAN/md5sums
dpkg-deb -Zgzip -b mismatch mismatch.deb
frame mismatch.deb 0.1.1 >mismatch.frame
touch retry-errors
python3 - <<'PY' &
import fcntl, pathlib, time
with open('/var/lib/dpkg/lock-frontend','r+') as lock:
    fcntl.lockf(lock,fcntl.LOCK_EX)
    pathlib.Path('retry-lock').touch()
    for _ in range(600):
        if 'frontend lock was locked by' in pathlib.Path('retry-errors').read_text():
            break
        time.sleep(.1)
    else:
        raise SystemExit('dpkg did not report its lock')
PY
retry_locker=$!
for _ in {1..100}; do [[ -e retry-lock ]] && break; sleep .1; done
test -e retry-lock
expect install interrupted <mismatch.frame 2>retry-errors
wait "$retry_locker"
cat retry-errors
dpkg --verify subyard-veranda | grep -F /usr/bin/subyard-veranda
expect previous ok </dev/null
status 0.1.0
echo 'dpkg retried and rejected the checksum mismatch'
time expect install ok <good
status 0.1.1
expect previous ok </dev/null
status 0.1.0
echo 'local bytes won both repository collisions'
echo 'path-exclude=/usr/share/doc/*' >/etc/dpkg/dpkg.cfg.d/veranda-test
expect install ok <good
status 0.1.1
dpkg --verify subyard-veranda | grep -E '^missing +/usr/share/doc/'
expect previous ok </dev/null
status 0.1.0
: >/etc/dpkg/dpkg.cfg.d/veranda-test
echo 'excluded documentation passed'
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
for v in old new; do
    grep -aq VERANDA_UNSIGNED_TEST_ORIGIN "gui-$v"
    install -m755 "gui-$v" "$v/usr/bin/subyard-veranda"
    dpkg-deb -Zgzip -b "$v" "gui-$v.deb"
done
install -m755 /usr/bin/false new/usr/bin/subyard-veranda
dpkg-deb -Zgzip -b new broken.deb
dpkg --install gui-old.deb
for case in refused gui-new retry restore broken; do
    if [[ $case = refused ]]; then authorize NO; fi
    if [[ $case = retry || $case = restore ]]; then
        dpkg --unpack gui-new.deb
    fi
    runuser -u veranda-test -- env GDK_BACKEND=x11 GSK_RENDERER=cairo \
        dbus-run-session -- xvfb-run -a python3 "$source_tree/dev/e2e/veranda-update.py" "$case" "$source_tree"
    if [[ $case = refused ]]; then authorize YES; fi
    if [[ $case = refused || $case = broken || $case = restore ]]; then
        status 0.1.0
    else
        cmp gui-new /usr/bin/subyard-veranda
    fi
done
echo 'update lane passed'
