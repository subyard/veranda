#!/usr/bin/env python3
"""Private loopback fixture for the native SSH client; no GUI or system changes."""
from functools import partial
import contextlib
import importlib.util
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def validate_version(version):
    if not re.fullmatch(r'\d+\.\d+\.\d+', version):
        raise ValueError('engine version must be MAJOR.MINOR.PATCH')
    return version


ssh_fixture = load('remote_ssh_fixture', 'desktop/ssh-fixture.py')
ssh_owner_argv = partial(ssh_fixture.ssh_owner_argv, agent_only=True)


def login_shell(state, runtime, env, sshd, details, service, probe, run, version):
    """The account's own login shell, with the engine only in ~/.local/bin of a private home."""
    root, home, account = state / 'login', state / 'login/home', details['account']
    probe.private_dir(root)
    probe.private_dir(home)
    run(['ssh-keygen', '-q', '-t', 'ed25519', '-N', '', '-f', root / 'host-key'])
    served = dict(HOME=str(home), **{name: env[name] for name in (
        'SUBYARD_CONFIG_HOME', 'SUBYARD_HOME', 'SUBYARD_OPERATOR_HOME', 'SUBYARD_NO_AUDIT')})
    config = ['ListenAddress 127.0.0.1', 'HostKey ' + str(root / 'host-key'), 'PidFile none',
              'AuthorizedKeysFile ' + str(state / 'authorized_keys'), 'AllowUsers ' + account,
              'AuthenticationMethods publickey', 'PasswordAuthentication no', 'KbdInteractiveAuthentication no',
              'UsePAM no', 'StrictModes no', 'AllowTcpForwarding no', 'AllowAgentForwarding no', 'X11Forwarding no',
              'PermitTTY no', 'PermitUserRC no', 'LogLevel VERBOSE',
              'SetEnv ' + ' '.join('"' + name + '=' + value + '"' for name, value in served.items())]
    if details['sshd_per_source_penalties']:
        config.append('PerSourcePenalties no')
    probe.private_file(root / 'sshd_config', '\n'.join(config) + '\n')
    helper = 'source "$1"\nstart_loopback_sshd "$2" "$3" 43781 || exit 1\n'
    helper += 'trap \'kill "$sshd_pid"; wait "$sshd_pid" || true\' EXIT\n'
    helper += 'printf "%s" "$port" > "$2/port.next"\nmv "$2/port.next" "$2/port"\nwait "$sshd_pid"\n'
    listener, _ = service('login-listener', ['/bin/bash', '-c', helper, 'listener',
                                             str(ROOT / 'dev/e2e/loopback-sshd.sh'), str(root), sshd])
    deadline = time.monotonic() + 15
    while not (root / 'port').exists():
        assert listener.poll() is None and time.monotonic() < deadline
        time.sleep(.05)
    fingerprint = subprocess.check_output(['ssh-keygen', '-lf', root / 'host-key.pub', '-E', 'sha256'], text=True).split()[1]
    check = [state / 'target/debug/examples/remote_check', root / 'client']
    target = [account + '@127.0.0.1:' + (root / 'port').read_text(), fingerprint, version]
    client_env = dict(env, HOME=str(home), PATH='/usr/bin:/bin')
    # The local start needs no variable that names the engine.
    for name in ('SUBYARD_REPOSITORY_ROOT', 'YARD_ENGINE_PATH'):
        del client_env[name]
    run(check + ['absent', *target], client_env)
    (home / '.local/bin').mkdir(parents=True)
    (home / '.local/bin/yard').symlink_to(runtime / 'bin/yard')
    run(check + ['trust', *target], client_env)
    run(check + ['local', *target], client_env)


def main(version):
    validate_version(version)
    sshd = shutil.which('sshd') or '/usr/sbin/sshd'
    for tool in (sshd, 'ssh', 'ssh-keygen', 'ssh-keyscan', 'ssh-agent', 'ssh-add', 'cargo'):
        if not shutil.which(tool):
            raise RuntimeError('missing prerequisite: ' + tool)
    # Retain private diagnostics; never remove a computed path.
    import tempfile
    (ROOT / '.build').mkdir(exist_ok=True)
    state = Path(tempfile.mkdtemp(prefix='veranda-remote.', dir=ROOT / '.build'))
    os.chmod(state, 0o700)
    def run(argv, env=None):
        with (state / 'commands.log').open('ab') as log:
            subprocess.run(list(map(str, argv)), env=env, stdout=log, stderr=log, check=True, timeout=300)
    subprocess.check_output([sys.executable, ROOT / 'dev/fetch-engines.py', '--release', version, state / 'release'], text=True)
    bundles = list((state / 'release').glob('subyard-*-linux-*.tar.gz'))
    assert len(bundles) == 1
    bundle = bundles[0]
    run(['bash', state / 'release/subyard-install-runtime-release.sh', '--runtime-root', state / 'installed',
         '--bundle', bundle, '--checksum', str(bundle) + '.sha256', '--manifest', str(bundle) + '.manifest.json',
         '--provenance', str(bundle) + '.provenance.json'])
    engine = state / 'installed/current/bin/yard-engine'
    runtime = engine.resolve().parent.parent
    probe = load('probe', 'dev/measure-veranda.py')
    probe.SUBYARD_ROOT = runtime
    for name in ('home', 'config', 'data', 'fleet'):
        probe.private_dir(state / name)
    env = dict(PATH=os.environ['PATH'], LANG='C.UTF-8', HOME=str(state / 'home'), SUBYARD_CONFIG_HOME=str(state / 'config'),
               SUBYARD_HOME=str(state / 'data'), SUBYARD_OPERATOR_HOME=str(state / 'home'),
               SUBYARD_REPOSITORY_ROOT=str(runtime), YARD_ENGINE_PATH=str(engine), SUBYARD_NO_AUDIT='1')
    with (state / 'fleet.log').open('w') as log, contextlib.redirect_stdout(log):
        probe.configured_fleet(state / 'fleet', env, yard_states=('NOT_CREATED', 'UNKNOWN'))
    probe.private_dir(state / 'bin')
    with contextlib.ExitStack() as stack:
        def service(name, argv):
            log = stack.enter_context((state / (name + '.log')).open('ab'))
            process = subprocess.Popen(argv, env=env, stdout=log, stderr=log)
            def stop():
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
            stack.callback(stop)
            return process, None
        def fixture_run(argv, fixture_env, log, timeout):
            with log.open('wb') as output:
                subprocess.run(argv, env=fixture_env, stdout=output, stderr=output, check=True, timeout=timeout)
        details = ssh_fixture.start(state, engine, env, dict(env), fixture_run, service, probe,
                                    sshd=sshd, log_level='VERBOSE')
        port, account = details['port'], details['account']
        owner_module = load('owner', 'dev/e2e/veranda-owner.py')
        owner = owner_module.Owner(ssh_owner_argv(state, port, account), env=env, timeout=10)
        try:
            assert owner.result('rpc.negotiate')['engineVersion'] == version
            assert len(owner.result('owner.inventory')['yards']) == 20
        finally:
            owner.close()
        fingerprint = subprocess.check_output(['ssh-keygen', '-lf', state / 'host-key.pub', '-E', 'sha256'], text=True).split()[1]
        run(['cargo', 'build', '--quiet', '--locked', '--manifest-path', ROOT / 'client/Cargo.toml',
             '--example', 'remote_check', '--target-dir', state / 'target'])
        prefix = [state / 'target/debug/examples/remote_check', state / 'client']
        destination = account + '@127.0.0.1:' + port
        run(prefix + ['trust', destination, fingerprint, version], env)
        assert 'Accepted publickey' in (state / 'sshd.log').read_text()
        (state / 'rotate').touch()
        deadline = time.monotonic() + 15
        while not (state / 'rotated').exists():
            assert details['listener'].poll() is None and time.monotonic() < deadline
            time.sleep(.05)
        run(prefix + ['changed', destination, fingerprint, version], env)
        assert 'Accepted publickey' not in (state / 'sshd.log').read_text()
        login_shell(state, runtime, env, sshd, details, service, probe, run, version)
    print('VERANDA_REMOTE ' + version + ' passed')


if __name__ == '__main__':
    main(sys.argv[1])
