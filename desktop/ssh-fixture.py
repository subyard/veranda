#!/usr/bin/env python3
"""Exact disposable SSH routes and read-only manual-attempt attribution."""
import json
import os
from pathlib import Path
import re
import shlex
import socket
import stat
import subprocess
import time
import pwd

ROOT = Path(__file__).resolve().parents[1]

HOST_RPC = ['yard', 'rpc', '--stdio']
# The fixed text of client/src/engine.rs; a test there compares the two.
ENGINE_LOOKUP = """for yard in "$(command -v yard)" "$HOME/.local/bin/yard"; do [ -f "$yard" ] && [ -x "$yard" ] && exec "$yard" "$@"; done; echo "veranda: yard not found" >&2; exit 127"""


def owner_argv(command):
    """The words for yard behind the fixed lookup of the engine; nothing for any other command."""
    argv = shlex.split(command)
    return argv[4:] if argv[:4] == ['exec', 'sh', '-c', ENGINE_LOOKUP] else []


def allowed_rpc(argv, yards):
    assert yards and len(set(yards)) == len(yards) and all(re.fullmatch(r'[a-z0-9][a-z0-9-]{0,62}', name) for name in yards)
    return argv == HOST_RPC or (len(argv) == 5 and argv[:2] == ['yard', '-Y']
                                and argv[2] in yards and argv[3:] == ['rpc', '--stdio'])


def cancel_complete(flow_closed, store_unchanged, attempt_alive):
    return flow_closed and store_unchanged and not attempt_alive


def private_json(path, value):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, 'w') as output:
        os.fchmod(output.fileno(), 0o600)
        json.dump(value, output)


def read_private_json(path):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    with os.fdopen(fd) as source:
        info = os.fstat(source.fileno())
        assert stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and info.st_nlink == 1
        assert stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= 16384
        return json.load(source)


def private_root(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        assert info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700
    except BaseException:
        os.close(fd)
        raise
    return fd


def replace_private_json(path, value):
    """Atomic bounded checkpoint in an exact private, owned, non-symlink root."""
    path = Path(path)
    encoded = json.dumps(value, sort_keys=True).encode()
    assert len(encoded) <= 1024
    root = private_root(path.parent)
    temporary = path.name + '.next'
    created = False
    try:
        try:
            fd = os.open(path.name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=root)
        except FileNotFoundError:
            pass
        else:
            with os.fdopen(fd) as existing:
                info = os.fstat(existing.fileno())
                assert stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and info.st_nlink == 1
                assert stat.S_IMODE(info.st_mode) == 0o600
        fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=root)
        created = True
        with os.fdopen(fd, 'wb') as output:
            os.fchmod(output.fileno(), 0o600)
            output.write(encoded)
        os.replace(temporary, path.name, src_dir_fd=root, dst_dir_fd=root)
        created = False
    finally:
        if created:
            os.unlink(temporary, dir_fd=root)
        os.close(root)


def identity(pid, proc=Path('/proc')):
    try:
        path = proc / str(pid)
        fields = (path / 'stat').read_text().rsplit(')', 1)[1].split()
        return {'pid': pid, 'start': int(fields[19]), 'parent': int(fields[1]), 'uid': path.stat().st_uid}
    except (OSError, ValueError, IndexError):
        return None


def peer_tuple(value):
    fields = value.split()
    assert len(fields) == 4 and fields[0] == fields[2] == '127.0.0.1'
    assert all(part.isdecimal() and 0 < int(part) < 65536 for part in (fields[1], fields[3]))
    return [fields[0], int(fields[1]), fields[2], int(fields[3])]


def tcp_rows(text):
    def address(value):
        host, port = value.split(':')
        return socket.inet_ntoa(bytes.fromhex(host)[::-1]), int(port, 16)
    rows = {}
    for line in text.splitlines()[1:]:
        fields = line.split()
        if len(fields) >= 10 and fields[3] == '01':
            local, remote = address(fields[1]), address(fields[2])
            rows[fields[9]] = [*local, *remote]
    return rows


def owned_ssh(gui, proc=Path('/proc')):
    current = identity(gui['pid'], proc)
    assert current and current['start'] == gui['start'] and current['uid'] == os.getuid(), 'owned_gui_changed'
    processes = {int(p.name): value for p in proc.iterdir() if p.name.isdecimal()
                 if (value := identity(int(p.name), proc)) and value['uid'] == os.getuid()}
    chosen = {gui['pid']}
    while True:
        descendants = {pid for pid, value in processes.items() if value['parent'] in chosen}
        if descendants <= chosen:
            break
        chosen |= descendants
    sockets = tcp_rows((proc / 'net/tcp').read_text())
    result = []
    for pid in sorted(chosen - {gui['pid']}):
        path = proc / str(pid)
        try:
            if (path / 'exe').resolve(strict=True).name != 'ssh':
                continue
            argv = (path / 'cmdline').read_bytes().decode().strip('\0').split('\0')
            delimiter = argv.index('--')
            route = owner_argv(argv[delimiter + 2]) if len(argv) == delimiter + 3 else []
            aliases = [value.removeprefix('HostKeyAlias=') for value in argv if value.startswith('HostKeyAlias=')]
            if len(aliases) != 1:
                continue
            tuples = [sockets[match[1]] for fd in (path / 'fd').iterdir()
                      if (match := re.fullmatch(r'socket:\[([0-9]+)\]', os.readlink(fd))) and match[1] in sockets]
            again = identity(pid, proc)
            if again == processes[pid]:
                result.append({**again, 'alias': aliases[0], 'route': route, 'peers': tuples})
        except (OSError, ValueError, UnicodeError):
            continue
    return result


def match_manual(arm, peer, clients):
    assert re.fullmatch(r'[0-9a-f]{32}', arm['nonce']) and peer[3] == arm['port']
    baseline = {tuple(pair) for pair in arm['baseline']}
    matches = [client for client in clients
               if (client['pid'], client['start']) not in baseline
               and re.fullmatch(r'veranda-[0-9a-f]{48}', client['alias'])
               and client['route'] == HOST_RPC and peer in client['peers']]
    assert len(matches) <= 1, 'ambiguous_manual_ssh'
    return matches[0] if matches else None


def maybe_block(root, argv, connection):
    block = root / 'block'
    if argv != HOST_RPC or not block.exists():
        return False
    arm = read_private_json(block)
    peer = peer_tuple(connection)
    client = match_manual(arm, peer, owned_ssh(arm['gui']))
    if client is None:
        return False
    private_json(root / ('blocked-' + arm['nonce'] + '.json'),
                 {'nonce': arm['nonce'], 'gui': arm['gui'], 'peer': peer, 'client': client, 'route': argv})
    return True


def verify_block(arm, receipt, clients):
    assert receipt['nonce'] == arm['nonce'] and receipt['gui'] == arm['gui'] and receipt['route'] == HOST_RPC
    client = match_manual(arm, receipt['peer'], clients)
    assert client is not None and client == receipt['client'], 'blocked_ssh_identity_changed'
    return client


def private_text(path, text):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as output:
        output.write(text)


def sshd_option_supported(sshd, host_key, option, directory, env):
    # OpenSSH before 9.8 (Ubuntu 24.04 has 9.6) rejects PerSourcePenalties, which it does not have.
    # Only that rejection drops the option; any other failure stays for the real config check.
    private_text(directory / 'sshd-option-check', 'HostKey ' + str(host_key) + '\n' + option + '\n')
    check = subprocess.run([sshd, '-t', '-f', str(directory / 'sshd-option-check')], env=env,
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                           text=True, errors='replace', timeout=5)
    return 'Bad configuration option' not in check.stderr


def ssh_owner_argv(state, port, account, *, agent_only=False):
    if not str(port).isdecimal() or not 0 < int(port) < 65536:
        raise ValueError('invalid loopback port')
    if not re.fullmatch(r'[a-z_][a-z0-9_-]*', account):
        raise ValueError('invalid fixture account')
    argv = ['ssh', '-F', 'none', '-T', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
            '-o', 'UserKnownHostsFile=' + str(state / 'known_hosts'), '-o', 'GlobalKnownHostsFile=none',
            '-p', str(port)]
    if agent_only:
        argv += ['-o', 'IdentityFile=none']
    return argv + ['--', account + '@127.0.0.1', "exec sh -c '" + ENGINE_LOOKUP + "' yard"]


def start(state, engine, env, remote_env, run, service, probe, *, sshd='/usr/sbin/sshd', log_level='QUIET'):
    """Start the shared agent and rotating loopback sshd using caller-owned services."""
    details = {}
    for key in ('host-key', 'host-key-next', 'agent-key'):
        run(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-f', str(state / key)], env, state / (key + '.log'), 5)
        (state / key).chmod(0o600)
        (state / (key + '.pub')).chmod(0o600)
    probe.private_file(state / 'authorized_keys', (state / 'agent-key.pub').read_text())
    fingerprints = [subprocess.check_output(['ssh-keygen', '-lf', str(state / (key + '.pub')), '-E', 'sha256'], stderr=subprocess.DEVNULL, timeout=5).decode().split()[1] for key in ('host-key', 'host-key-next')]
    env['SSH_AUTH_SOCK'] = str(state / 'agent.sock')
    service('agent', ['ssh-agent', '-D', '-a', env['SSH_AUTH_SOCK']])
    deadline = time.monotonic() + 5
    while not (state / 'agent.sock').is_socket():
        assert time.monotonic() < deadline
        time.sleep(.05)
    run(['ssh-add', str(state / 'agent-key')], env, state / 'ssh-add.log', 5)
    remote_env['SSH_AUTH_SOCK'] = env['SSH_AUTH_SOCK']
    captured_yards = sorted(path.name for path in (Path(remote_env['SUBYARD_CONFIG_HOME']) / 'yards').iterdir() if path.is_dir() and not path.is_symlink())
    assert len(captured_yards) == 20 and all(re.fullmatch(r'[a-z0-9][a-z0-9-]{0,62}', name) for name in captured_yards)
    details['captured_rpc_yards'] = captured_yards
    forced = '#!/usr/bin/python3\nimport importlib.util,os,pathlib,time\n'
    forced += 'root=pathlib.Path(' + repr(str(state)) + ')\n'
    forced += 'spec=importlib.util.spec_from_file_location("ssh_fixture",' + repr(str(ROOT / 'desktop/ssh-fixture.py')) + ')\nhelper=importlib.util.module_from_spec(spec);spec.loader.exec_module(helper)\n'
    forced += 'args=helper.owner_argv(os.environ.get("SSH_ORIGINAL_COMMAND",""))\n'
    forced += 'assert helper.allowed_rpc(args,' + repr(captured_yards) + ')\n'
    forced += 'if helper.maybe_block(root,args,os.environ.get("SSH_CONNECTION","")):\n time.sleep(60)\n'
    forced += 'engine=' + repr(str(engine.resolve())) + '\nos.execve(engine,[engine]+args[1:],' + repr(remote_env) + ')\n'
    probe.private_file(state / 'bin/owner-rpc', forced)
    (state / 'bin/owner-rpc').chmod(0o700)
    account = pwd.getpwuid(os.getuid()).pw_name
    config = ['ListenAddress 127.0.0.1', 'HostKey ' + str(state / 'host-key'),
              'PidFile ' + str(state / 'sshd.pid'), 'AuthorizedKeysFile ' + str(state / 'authorized_keys'),
              'AllowUsers ' + account, 'AuthenticationMethods publickey', 'PasswordAuthentication no',
              'KbdInteractiveAuthentication no', 'UsePAM no', 'StrictModes no', 'AllowTcpForwarding no',
              'AllowAgentForwarding no', 'X11Forwarding no', 'PermitTTY no', 'PermitUserRC no',
              'LogLevel ' + log_level, 'ForceCommand ' + str(state / 'bin/owner-rpc')]
    details['sshd_per_source_penalties'] = sshd_option_supported(
        sshd, state / 'host-key', 'PerSourcePenalties no', state, env)
    if details['sshd_per_source_penalties']:
        config.append('PerSourcePenalties no')
    probe.private_file(state / 'sshd_config', '\n'.join(config) + '\n')
    for name in ('sshd.log', 'known_hosts', 'port'):
        probe.private_file(state / name, '')
    helper = 'source ' + shlex.quote(str(ROOT / 'dev/e2e/loopback-sshd.sh')) + '\n'
    helper += 'start_loopback_sshd ' + shlex.quote(str(state)) + ' ' + shlex.quote(sshd) + ' 43771 || exit 1\n'
    helper += 'trap \'kill "$sshd_pid"; wait "$sshd_pid" || true\' EXIT\n'
    helper += 'printf "%s" "$port" > ' + shlex.quote(str(state / 'port')) + '\n'
    helper += 'while [ ! -f ' + shlex.quote(str(state / 'rotate')) + ' ]; do kill -0 "$sshd_pid" || exit 1; sleep 0.05; done\n'
    helper += 'kill "$sshd_pid"\nwait "$sshd_pid" || true\n'
    helper += 'cp ' + shlex.quote(str(state / 'host-key-next')) + ' ' + shlex.quote(str(state / 'host-key')) + '\n'
    helper += 'cp ' + shlex.quote(str(state / 'host-key-next.pub')) + ' ' + shlex.quote(str(state / 'host-key.pub')) + '\n'
    helper += 'start_loopback_sshd ' + shlex.quote(str(state)) + ' ' + shlex.quote(sshd) + ' "$port" || exit 1\n'
    helper += 'touch ' + shlex.quote(str(state / 'rotated')) + '\nwait "$sshd_pid"\n'
    listener, _ = service('listener', ['/bin/bash', '-c', helper])
    deadline = time.monotonic() + 15
    while not (state / 'port').read_text():
        assert listener.poll() is None and time.monotonic() < deadline
        time.sleep(.05)
    port = (state / 'port').read_text()
    assert port.isdecimal()
    return dict(details, fingerprints=fingerprints, account=account, port=port, listener=listener)
