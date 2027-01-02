//! The real window with a synthetic owner on a private display. Widgets are found the
//! way a user finds them: by what is shown. Each check runs in its own process.
use super::*;
#[path = "detector_tests.rs"]
mod detector;
#[path = "sharing_tests.rs"]
mod sharing;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};
use subyard_veranda::repository::ADDRESS;
use subyard_veranda::settings::DRAFT;
use subyard_veranda::state::CREATE_NAME;
use subyard_veranda::wording::names;
use veranda_lib::words::{hidden, title, visible};

/// Acts as `yard`, or as `ssh` to a remote owner. Files in its directory steer it.
const OWNER: &str = r#"#!/usr/bin/env python3
import datetime, hashlib, json, os, signal, struct, subprocess, sys, threading, time
root = os.path.dirname(os.path.abspath(sys.argv[0]))
remote = os.path.basename(sys.argv[0]) == 'ssh'
fixtures = os.environ['VERANDA_WINDOW_FRAMES']
def path(name): return os.path.join(root, name)
if remote and os.path.exists(path('ssh-starts')):
    with open(path('ssh-starts'), 'a') as log: log.write('start\n')
if remote and os.path.exists(path('ssh-failure')):
    sys.stderr.write(open(path('ssh-failure')).read())
    sys.exit(255)
arguments = ' '.join(sys.argv).split()
selected = arguments[arguments.index('-Y') + 1] if '-Y' in arguments else 'default'
# Every user of a server has a Subyard of their own there.
account = arguments[arguments.index('-l') + 1] if remote and '-l' in arguments else 'user'
def active_release():
    try: return open(path('release')).read()
    except FileNotFoundError: return ''
release = active_release()
# How each host stands to the shared settings, in a file that a test writes: its settings with the
# layers of each yard, and members of the answers about the repository.
host = account.removeprefix('user') or 'far' if remote else 'here'
def shares():
    try:
        with open(path('shares')) as source: return json.load(source).get(host, {})
    except FileNotFoundError: return None
ROLES = dict(default='shipped', shared='Git scalar settings', exception='Git scalar settings',
             host='scalar settings', yard='scalar settings')
def shared_setting(first, name, facts, yard):
    layers = facts.get('layers', {})
    layers = facts.get('yards', {}).get(yard, layers)
    order = ['default', 'shared', 'exception', 'host', 'yard']
    layers = {place: layers[place] for place in order if place in layers}
    value = list(layers.values())[-1] if layers else None
    top = list(layers)[-1] if layers else None
    return dict(first, name=name, summary=facts.get('summary', ''), type=facts.get('type', 'string'), value=value, syncable=True,
        scopes=['shipped', 'shared', 'host', 'yard', 'command'], application=facts.get('application', 'next command'),
        enum=facts.get('enum', []), minimum=0, maximum=0, provenance=[
            dict(scope='host' if place == 'exception' else place, role=ROLES[place],
                 status='effective' if place == top else 'overridden', value=has)
            for place, has in reversed(layers.items())])
lock, counting, sequence = threading.Lock(), threading.Lock(), 0
running, planned, threads = {}, {}, []
test = os.getppid()
def fixture(name):
    with open(os.path.join(fixtures, name + '.frame'), 'rb') as source:
        return json.loads(source.read()[4:])['result']
# Not free text: names that the contract restricts, words that it lists, times, digests and echoes.
EXACT = """yardName projectId hostId kind type scope scopes role status decision id command arguments confirmation effect
recovery operationId digest head createdAt expiresAt observedAt lastFetch time target cachedAt fingerprint key relation
worktree registration automation fetch fetchFailure change application freshness convergence eligibility provisionScope
action default root protocol mode accessKind yardKind yardInstanceName devUser initialized desired incusAutostart owner
requested effective resources aliases merge list aliases security space""".split()
def turn(value, exact=''):
    if isinstance(value, str): return value and value[:1] + '\u202e' + value[1:]
    if isinstance(value, list): return [turn(part, exact) for part in value]
    if not isinstance(value, dict): return value
    return {key: part if key in EXACT or key in exact else turn(part, exact) for key, part in value.items()}
def reply(request, result=None, code=None):
    if result and request['method'] != 'rpc.negotiate' and os.path.exists(path('turned')):
        # Elsewhere a name is one that the contract restricts.
        free = request['method'].startswith(('host.sync', 'network', 'yard.readiness'))
        result = turn(result, '' if free else 'name')
    value = dict(version=1, type='response', id=request['id'])
    if code: value['error'] = dict(code=code, message='synthetic ' + code)
    else: value['result'] = result
    if request['method'] != 'rpc.negotiate':
        value['operationId'] = request.get('operationId') or request['id']
    send(value)
def send(value):
    body = json.dumps(value).encode()
    with lock:
        sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)
        sys.stdout.buffer.flush()
def event(name, action):
    global sequence
    with open(os.path.join(fixtures, 'incus-lifecycle.frame'), 'rb') as source:
        event = json.loads(source.read()[4:])
    with counting:
        sequence += 1
        event.update(sequence=sequence, revision=sequence, operationId='', event=name)
        event['data']['data'] = dict(event['data']['data'], action=action) if action else dict(id='x', location='none')
        send(event)
def changes():
    while True:
        time.sleep(0.01)
        # A test that was stopped removes no file that something here waits for.
        if os.getppid() != test: os._exit(1)
        for name in ('exit', 'exit-' + selected, 'exit-on-' + host):
            try: os.unlink(path(name))
            except FileNotFoundError: pass
            else: os._exit(1)
        if remote:
            if os.path.exists(path('ssh-failure')): os._exit(255)
            continue
        try: os.unlink(path('change'))
        except FileNotFoundError: continue
        event('incus.lifecycle', 'instance-stopped')
def checks(request):
    while os.path.exists(path('hold-checks')):
        time.sleep(0.01)
        try: os.unlink(path('release-check'))
        except FileNotFoundError: continue
        break
    result = fixture('yard-readiness')
    if os.path.exists(path('outdated')): result['freshness']='outdated'
    if os.path.exists(path('readiness')):
        with open(path('readiness')) as source: result['records'] = json.load(source)
    reply(request, result)
def history(request):
    asked = request['params']
    while asked['refresh'] and os.path.exists(path('hold-look')): time.sleep(0.01)
    result = fixture('host-sync-history')
    result['commits'][0].update(id=asked['range'], subject='A change in ' + asked['range'])
    if asked['refresh']:
        result.pop('fetchFailure')
        result.update(fetch='fresh', ahead=0, behind=3)
    if shares() is not None:
        while os.path.exists(path('hold-shared-' + host)): time.sleep(0.01)
        listed = shares().get('outgoing', {}) if asked['range'] == 'outgoing' else {}
        template = result['commits'][0]
        result.update(ahead=0, behind=0, commits=[dict(template, settings=[
            dict(template['settings'][0], scope='shared', name=name, after=value) for name, value in listed.items()])] if listed else [])
        result.update(shares().get('history', {}))
        if asked['refresh']: open(path('looked-' + host), 'w').close()
    reply(request, result)
def refuse(request, code):
    text = 'a step needs root on the host and did not get it'
    send(dict(version=1, type='response', id=request['id'], operationId=request['operationId'], error=dict(
        code='operation_failed', message='private owner text', data=dict(
            schemaVersion=1, refusals=[dict(source='host', code=code, text=text)]))))
def fits(answer, right):
    return hashlib.sha256(answer).hexdigest() == right
# Asks as the real tool does, which is never started: with the helper that the session names. The
# file has each question with the digest of its right answer.
def ask(request, cancelled):
    with open(path('questions')) as source: questions = json.load(source)
    for _ in range(3):
        for prompt, right in questions:
            while os.path.exists(path('hold-questions')) and not cancelled.is_set(): time.sleep(0.01)
            helper = subprocess.Popen([os.environ['SUDO_ASKPASS'], prompt], stdin=subprocess.DEVNULL,
                                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
            while helper.poll() is None:
                time.sleep(0.01)
                late = os.path.exists(path('no-answer'))
                if late or cancelled.is_set():
                    os.killpg(helper.pid, signal.SIGKILL)
                    helper.wait()
                    return late and 'root-authorization-timed-out'
            if not fits(helper.stdout.read()[:-1], right): break
        else: return None
    return 'root-authorization-failed'
# The one plan and execution of a stream that takes a password, or a value to store.
def stream(stores=False):
    def read():
        prefix = sys.stdin.buffer.read(4)
        if not prefix: sys.exit()
        body = sys.stdin.buffer.read(struct.unpack('>I', prefix)[0])
        request = json.loads(body)
        with open(path('frames'), 'ab') as log: log.write(body + b'\n')
        with open(path('requests'), 'a') as log: log.write('stream ' + request['method'] + '\n')
        return request
    def lost():
        while True:
            time.sleep(0.01)
            if os.getppid() != test or os.path.exists(path('stream-lost')): os._exit(1)
    threading.Thread(target=lost, daemon=True).start()
    plan(read(), stream='value' if stores else 'password')
    request = read()
    size = request['params'].get('inputBytes', 0)
    if size:
        send(dict(version=1, type='event', event='input.ready', sequence=1, revision=1,
                  operationId=request['operationId'], data={}))
        answer = sys.stdin.buffer.read(size)
        if stores:
            # The value itself is kept nowhere.
            store('received', hashlib.sha256(answer).hexdigest())
            if os.path.exists(path('lose-answer')): os._exit(1)
            while not os.path.exists(path('finish')): time.sleep(0.01)
            return finish(request)
        with open(path('questions')) as source: right = json.load(source)[0][1]
        if not fits(answer, right): return refuse(request, 'root-authorization-failed')
    # A closed input cancels the operation.
    threading.Thread(target=lambda: sys.stdin.buffer.read(1) or os._exit(1), daemon=True).start()
    if os.path.exists(path('late-refusal')): return refuse(request, 'root-authorization-unavailable')
    while not os.path.exists(path('finish')): time.sleep(0.01)
    finish(request)
def refused(request, name):
    if not os.path.exists(path(name)): return False
    with open(path(name)) as source: error = json.load(source)
    send(dict(version=1, type='response', id=request['id'], operationId=request['operationId'], error=error))
    return True
def plan(request, stream=False):
    with open(path('asked'), 'w') as log: json.dump(request['params']['arguments'], log)
    while os.path.exists(path('hold-plan')): time.sleep(0.01)
    if os.path.exists(path('refuse')):
        with open(os.path.join(fixtures, 'error-root-refusal.frame'), 'rb') as source:
            error = json.loads(source.read()[4:])['error']
        return send(dict(version=1, type='response', id=request['id'], error=error, operationId=request['operationId']))
    if os.path.exists(path('stuck')) and '--set-aside' not in request['params']['arguments']:
        with open(os.path.join(fixtures, 'error-config-checkout-diverged.frame'), 'rb') as source:
            error = json.loads(source.read()[4:])['error']
        return send(dict(version=1, type='response', id=request['id'], error=error, operationId=request['operationId']))
    if refused(request, 'refuse-plan'): return
    connects = request['params']['arguments'][:1] == ['setup'] and not stream
    if connects and not os.path.exists(path('connected')): return reply(request, code='plan_failed')
    result = fixture('operation-exact')
    planned[request['operationId']] = (request['params']['command'], request['params']['arguments'])
    if os.path.exists(path('activates')):
        with open(path('activates')) as source:
            result['plan']['steps'][0]['consequence'] = 'activate and verify release ' + source.read() + '-0123456789ab'
    if os.path.exists(path('new-text')):
        result['plan']['steps'][0]['consequence'] = 'write HOST_LINKS, then run yard keys sync'
    if os.path.exists(path('steps')):
        with open(path('steps')) as source:
            result['plan']['steps'] = [dict(result['plan']['steps'][0], **step) for step in json.load(source)]
    result['plan'].pop('privilege')
    if os.path.exists(path('privilege')):
        with open(path('privilege')) as source: result['plan']['privilege'] = json.load(source)
    if stream == 'password': result['input'] = dict(kind='root-password', maxBytes=511)
    if stream == 'value':
        result['input'] = dict(maxBytes=65536)
        result['plan'].update(consequences=['host host-0123456789abcdef can read the value',
                                            'host host-fedcba9876543210 can read the value'])
        if os.path.exists(path('readers')):
            with open(path('readers')) as source: result['plan']['consequences'] = json.load(source)
    if connects:
        for step in result['plan']['steps']: step['decision'] = 'skip'
    result['plan'].update(operationId=request['operationId'], command=request['params']['command'],
                          arguments=request['params']['arguments'])
    expires = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(
        seconds=float(open(path('plan-seconds')).read()) if os.path.exists(path('plan-seconds')) else 60)
    result['plan']['assessment'] = dict(action='stop', effect='mutation', changed=True, recovery='reversible')
    if os.path.exists(path('nothing-new')):
        result['plan']['assessment'].update(action='pull', effect='none', changed=False)
        for step in result['plan']['steps']: step['decision'] = 'skip'
    if os.path.exists(path('recovery')): result['plan']['assessment']['recovery'] = open(path('recovery')).read()
    if os.path.exists(path('silent')):
        del result['plan']['assessment']
        result['plan'].update(confirmation='never')
    if os.path.exists(path('privilege')):
        with open(path('privilege')) as source: result['plan']['privilege'].update(json.load(source))
    if os.path.exists(path('deliberate')): result['plan'].update(confirmation='prompt-default-no')
    result['expiresAt'] = expires.isoformat().replace('+00:00', 'Z')
    reply(request, result)
def store(name, value):
    with open(path(name + '-new'), 'w') as target: target.write(value)
    os.replace(path(name + '-new'), path(name))
settings_file = 'settings-version-' + host
def settings_version():
    return os.stat(path(settings_file)).st_mtime_ns if os.path.exists(path(settings_file)) else None
opened_version = settings_version()
def credentials():
    listed = json.dumps(fixture('credential-status'))
    if os.path.exists(path('credentials')):
        with open(path('credentials')) as source: listed = source.read()
    # No key looks like the placeholder of the public fixture, which a test can start from too.
    return json.loads(listed.replace('A' * 43, 'mXq3' * 10 + 'Zs8'))
def carry_out(command, arguments):
    """The state of the owner has the result, unless `kept` says that nothing comes of it."""
    if os.path.exists(path('kept')): return
    if command == 'keys':
        listed = credentials()
        if arguments[0] == 'add':
            new = dict(listed['credentials'][0], label=arguments[1], credentialId='cred-' + '1' * 32)
            listed['credentials'].append(new)
        for has in listed['credentials']:
            if has['credentialId'] == arguments[1]: has['heads'] = ['host-0123456789abcdef-000000000002-bbbbbbbb']
        store('credentials', json.dumps(listed))
    if command == 'profile' and arguments[0] == 'setup': store('connected', '')
    if command in ('profile', 'config', 'init') and os.path.exists(path('github')):
        with open(path('github')) as source: github = json.load(source)
        if arguments[:1] == ['enable']: github.update(selected=True, effective=True)
        if arguments[:2] == ['set', 'GITHUB_GIT_MODE']: github.update(mode=arguments[2], convergence='changes-required')
        if command == 'init': github.update(convergence='current')
        store('github', json.dumps(github))
    if command in ('herdr','orca','init','config','integration'): store(settings_file, command)
    if command in ('update', 'migrate') and os.path.exists(path('next-subyard')):
        with open(path('next-subyard')) as source: store('subyard', source.read())
    if command in ('update', 'migrate') and os.path.exists(path('release-state')): os.unlink(path('release-state'))
    name = 'remote-yards' if remote else 'yards'
    with open(path(name)) as source: yards = json.load(source)
    for yard in [yard for yard in yards if yard[0] == selected]:
        facts = yard[2]
        listed = facts.get('projects', [dict(projectId=has, name=has, mode='sync', target=selected) for has in yard[1]])
        if command in ('start', 'stop'): facts['state'] = 'RUNNING' if command == 'start' else 'STOPPED'
        elif command == 'teardown': yards.remove(yard)
        elif command == 'clone':
            facts['projects'] = listed + [dict(projectId='added', name=arguments[1], mode='clone', target=selected)]
        elif command == 'remove': facts['projects'] = [has for has in listed if has['name'] != arguments[0]]
    store(name, json.dumps(yards))
def finish(request):
    result = fixture('operation-execute-follow-ups' if os.path.exists(path('follow-up')) else 'operation-execute')
    result['plan']['operationId'] = result['result']['operationId'] = request['operationId']
    carry_out(*planned[request['operationId']])
    if os.path.exists(path('left')):
        with open(path('left')) as source: result['result'].setdefault('output', {})['followUps'] = json.load(source)
    reply(request, result)
def execute(request):
    if settings_version() != opened_version: return reply(request, code='plan_stale')
    cancelled = running[request['operationId']]
    refusal = None
    if remote and os.path.exists(path('questions')): refusal = 'root-authorization-unavailable'
    elif os.path.exists(path('questions')): refusal = ask(request, cancelled)
    if refusal: return refuse(request, refusal)
    while not cancelled.is_set():
        if os.path.exists(path('crash')): os._exit(1)
        if os.path.exists(path('fail-send')): return reply(request, code='owner_request_failed')
        if refused(request, 'refuse-execute'): return
        if os.path.exists(path('finish')):
            return finish(request)
        time.sleep(0.01)
    time.sleep(1)
    open(path('unwound'), 'w').close()
    reply(request, code='cancelled')
if '--protected-input' in arguments:
    stream(stores=True)
    sys.exit()
if '--root-password' in arguments:
    stream()
    sys.exit()
threading.Thread(target=changes, daemon=True).start()
while True:
    prefix = sys.stdin.buffer.read(4)
    if not prefix: break
    body = sys.stdin.buffer.read(struct.unpack('>I', prefix)[0])
    with lock, open(path('frames'), 'ab') as log: log.write(body + b'\n')
    request = json.loads(body)
    if request['type'] == 'cancel':
        if request['operationId'] in running: running[request['operationId']].set()
        continue
    method = request['method']
    with lock, open(path('requests'), 'a') as log: log.write(method + '\n')
    if method in ('operation.plan', 'operation.execute', 'session.prepare') and active_release() != release:
        reply(request, code='owner_context_changed')
        continue
    if method in ('operation.plan', 'operation.execute'):
        if method == 'operation.execute': running[request['operationId']] = threading.Event()
        threads.append(threading.Thread(target=plan if method == 'operation.plan' else execute, args=[request]))
        threads[-1].start()
        continue
    if method == 'host.sync.history':
        threads.append(threading.Thread(target=history, args=[request]))
        threads[-1].start()
        continue
    if method == 'resource.list':
        while os.path.exists(path('hold-apps')): time.sleep(0.01)
        with open(path('apps')) as source: result = json.load(source)
        reply(request, dict(result, schemaVersion=1, yardName=selected))
        continue
    if method == 'integration.status':
        reply(request, dict(yard=selected, selection=dict(requested=['lathe'], effective=['lathe'],
            allows_coding_tools=True, suppressed=False)))
        continue
    if method == 'access.list':
        reply(request, dict(fixture('access-list'), yard=selected))
        continue
    if method == 'yard.readiness':
        threads.append(threading.Thread(target=checks, args=[request]))
        threads[-1].start()
        continue
    if method == 'rpc.negotiate':
        while os.path.exists(path('hold-open')): time.sleep(0.01)
    names = {'rpc.negotiate': 'negotiate', 'owner.inventory': 'owner-inventory', 'context.get': 'context',
             'profile.list': 'profile-list', 'settings.list': 'settings-list',
             'host.sync.status': 'host-sync-status', 'yard.status': 'yard-status',
             'credential.status': 'credential-status', 'network.status': 'network-status', 'host.list': 'host-list',
             'settings.validate': 'settings-validate', 'settings.applied': 'settings-applied'}
    while method == 'host.sync.status' and os.path.exists(path('hold-status-' + host)): time.sleep(0.01)
    if method == 'owner.inventory' and os.path.exists(path('unloaded')):
        reply(request, code='owner_inventory_failed')
        continue
    if method == 'release.readiness':
        state = open(path('release-state')).read() if os.path.exists(path('release-state')) else 'ready'
        reply(request, {'status': state, 'next': 'yard migrate'})
        continue
    result = fixture(names[method]) if method in names else {'pong': True}
    if method == 'owner.inventory':
        while os.path.exists(path('hold-reads')):
            time.sleep(0.01)
            try: os.unlink(path('release-read'))
            except FileNotFoundError: continue
            break
        template = result['yards'][0]
        template.pop('readiness', None)
        with open(path('remote-yards' if remote else 'yards')) as source: yards = json.load(source)
        result['yards'] = [dict(template, name=name, projects=[
            dict(template['projects'][0], name=project, projectId=project, target=name) for project in projects])
            for name, projects, _ in yards]
        for yard, (_, _, facts) in zip(result['yards'], yards): yard.update(facts)
    # The golden negotiation keeps an older revision.
    if method == 'rpc.negotiate':
        result['contractRevision'] = CONTRACT_REVISION
        result['capabilities'] += ['resource-list-v1','yard-access-v1','yard-readiness-detail-v1', 'network-status-v1', 'host-list-v1', 'host-sync-history-v1', 'settings-review-v1', 'release-readiness-v1',
                                   'root-authorization-v1', 'root-password-input-v1',
                                   'settings-applied-v1', 'config-set-pull-v1', 'config-sync-set-aside-v1']
        if os.path.exists(path('stores')):
            result['capabilities'] += ['operation-input-v1', 'credential-trust-v1', 'profile-setup-input-v1']
        if os.path.exists(path('subyard')):
            with open(path('subyard')) as source: version, revision, *lacks = source.read().split()
            result.update(engineVersion=version, contractRevision=int(revision),
                          capabilities=[has for has in result['capabilities'] if has not in lacks])
    if method == 'profile.list':
        while os.path.exists(path('hold-profiles')) or not remote and os.path.exists(path('hold-profiles-here')):
            time.sleep(0.01)
    if method == 'settings.list':
        while os.path.exists(path('hold-details')): time.sleep(0.01)
    if method == 'settings.list' and os.path.exists(path('persist')):
        with open(path('persist')) as source: result['settings'][1]['value'] = source.read()
    # Further settings and environments, each as the members that differ from the first one.
    for listed, part in (('settings.list', 'settings'), ('profile.list', 'profiles')):
        if method == listed and os.path.exists(path(part)):
            with open(path(part)) as source: more = json.load(source)
            named = [has['name'] for has in more]
            result[part] = [has for has in result[part] if has['name'] not in named] + [
                dict(result[part][0], **has) for has in more]
    if method == 'credential.status': result = credentials()
    # An environment with a connection, its switch for Git and what its yard has of them.
    if os.path.exists(path('github')):
        with open(path('github')) as source: github = json.load(source)
        mode = github.pop('mode')
        if method == 'profile.list':
            result['profiles'].append(dict(result['profiles'][0], name='github', summary='GitHub access', **github))
        if method == 'settings.list':
            result['settings'].append(dict(result['settings'][0], name='GITHUB_GIT_MODE', kind='scalar', type='string', default='off',
                value=mode, application='yard init', enum=['off', 'broker-first', 'broker-last'], scopes=['shipped', 'yard', 'command'],
                editable=True, provenance=[dict(scope='yard', role='scalar settings', status='effective' if mode != 'off' else 'unset', value=mode)]))
    if method == 'profile.list':
        used = [has['name'] for has in result['profiles'] if has['effective']]
        result['selection'].update(requested=used, effective=used)
    if method == 'host.sync.status' and os.path.exists(path('sync')):
        with open(path('sync')) as source: result.update(json.load(source))
    if method == 'network.status' and os.path.exists(path('network')):
        with open(path('network')) as source: result.update(json.load(source))
    if method == 'settings.list' and os.path.exists(path('without')):
        with open(path('without')) as source: gone = source.read()
        result['settings'] = [has for has in result['settings'] if has['name'] != gone]
    share = shares()
    if share is not None:
        asked = request['params'].get('yard', selected) if method == 'settings.list' else selected
        if method == 'settings.list':
            result['settings'] += [shared_setting(result['settings'][0], name, facts, asked)
                                   for name, facts in share.get('settings', {}).items()]
        if method == 'host.sync.status':
            git = dict(result['git'], relation='up-to-date', worktree='clean', staged=0, unstaged=0,
                       untracked=0, conflicts=0, ahead=0, behind=0, paths=[])
            result['git'] = dict(git, **share.get('git', {}))
            result.update(share.get('sync', {}))
        if method == 'settings.applied':
            result.update(yards=[], tracked=[])
            result.update(share.get('applied', {}))
    if remote and 'hostId' in result: result['hostId'] = 'remote-owner' + account.removeprefix('user')
    if method in ('context.get', 'profile.list'): result['yardName'] = selected
    if method == 'settings.list': result['yardName'] = request['params'].get('yard', selected)
    if method == 'settings.list' and os.path.exists(path('wrong-yard')): result['yardName'] = 'another'
    if method == 'yard.status': result['context']['yardName'] = selected
    # The owner looks into a running yard with commands, and Incus reports each of them.
    if method in ('yard.status', 'profile.list') and os.path.exists(path('commands')):
        for name, action in [('incus.operation', None), ('incus.lifecycle', 'instance-exec'), ('incus.operation', None)] * 3:
            event(name, action)
    reply(request, result)
for thread in threads: thread.join()
"#;

/// Two of the settings.
const PORT: &str = "Host port for SSH connections to the yard";
const LINKS: &str = "Data of the coding tool kept on the host when the yard is rebuilt (fixture)";

fn entries_of(menu: &gtk::gio::MenuModel, text: &mut String) {
    for index in 0..menu.n_items() {
        let label = menu.item_attribute_value(index, "label", None);
        text.push_str(label.as_ref().and_then(|label| label.str()).unwrap_or(""));
        text.push('\n');
        for link in ["section", "submenu"] {
            if let Some(link) = menu.item_link(index, link) {
                entries_of(&link, text);
            }
        }
    }
}

/// How the bar starts to tell of a yard that was stopped.
const DONE: &str = "Stopped yard ";

struct Fixture {
    root: PathBuf,
    app: Application,
    /// Whether advanced details are shown.
    advanced: std::cell::Cell<bool>,
    #[cfg(feature = "measurement")]
    probe: Probe,
}

impl Fixture {
    fn open(yards: &[&str]) -> Self {
        let root = std::env::temp_dir().join(format!("veranda-window-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let owner = OWNER.replace(
            "CONTRACT_REVISION",
            &veranda_lib::vocabulary::CONTRACT_REVISION.to_string(),
        );
        for (tool, script) in [
            ("yard", owner.as_str()),
            ("ssh", &owner),
            ("ssh-add", "#!/bin/sh\necho 256 synthetic key\n"),
            (
                "ssh-keyscan",
                "#!/bin/sh\necho host ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB\n",
            ),
        ] {
            fs::write(root.join(tool), script).unwrap();
            fs::set_permissions(root.join(tool), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let path = std::env::join_paths(
            std::iter::once(root.clone())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        std::env::set_var("PATH", path);
        std::env::set_var("SSH_AUTH_SOCK", root.join("agent"));
        // This computer never asks a window that was started over SSH.
        std::env::remove_var("SSH_CONNECTION");
        std::env::set_var(
            "VERANDA_WINDOW_FRAMES",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../contract/yard-rpc/v1/fixtures"
            ),
        );
        register_resources();
        let app = Application::builder()
            .application_id("org.subyard.VerandaWindowTest")
            .resource_base_path(RESOURCES)
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        std::env::set_var("SUBYARD_VERANDA_TRACE", root.join("trace"));
        let probe = Probe::from_environment();
        let fixture = Self {
            root,
            app,
            advanced: false.into(),
            #[cfg(feature = "measurement")]
            probe: probe.clone(),
        };
        fixture.yards("yards", yards);
        fixture.yards("remote-yards", &["default"]);
        build_ui(&fixture.app, fixture.root.join("state"), probe);
        fixture.fits("the page");
        fixture.wait("the local owner", || fixture.connected());
        fixture.wait("the details", || {
            fixture.shows("Environments: ")
                && !fixture.shows("being checked")
                && fixture
                    .button("Stop…")
                    .is_some_and(|stop| stop.is_sensitive())
        });
        fixture
    }
    /// Every yard has two projects.
    fn yards(&self, file: &str, yards: &[&str]) {
        let yards: Vec<_> = yards.iter().map(|name| (*name, "{}".into())).collect();
        self.yards_with(file, &yards);
    }
    /// Yards with further inventory fields as JSON.
    fn yards_with(&self, file: &str, yards: &[(&str, String)]) {
        let yards: Vec<_> = yards
            .iter()
            .map(|(name, facts)| format!("[{name:?}, [\"{name}-one\", \"{name}-two\"], {facts}]"))
            .collect();
        self.set(file, &format!("[{}]", yards.join(",")));
    }
    /// An owner that reads the file meanwhile gets all of it, or what was there before.
    fn set(&self, file: &str, text: &str) {
        let new = self.root.join("being-written");
        fs::write(&new, text).unwrap();
        fs::rename(new, self.root.join(file)).unwrap();
    }
    fn unset(&self, file: &str) {
        fs::remove_file(self.root.join(file)).unwrap();
    }
    fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let context = glib::MainContext::default();
        let end = Instant::now() + Duration::from_secs(8);
        while !done() {
            assert!(
                Instant::now() < end,
                "no {what}; focus: {:?}; shown: {}",
                self.focus().map(|focus| (focus.type_(), focus.css_name())),
                self.text()
            );
            while context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.reads_plain(what);
    }
    /// While advanced details are off nothing on the screen is a raw name or a command. Every
    /// check looks at every state that it waits for.
    fn reads_plain(&self, what: &str) {
        for text in self
            .said()
            .into_iter()
            .chain(self.fields().map(|(_, text)| text))
        {
            assert!(!text.contains(hidden), "{what}: hidden in {text:?}");
        }
        if self.advanced.get() {
            return;
        }
        let names = self.setting_names();
        for text in self.said().into_iter().chain(self.prefilled()) {
            let raw = detector::raw(&text, &names);
            assert!(raw.is_none(), "{what}: {raw:?} in {text:?}");
        }
    }
    /// Every text for a user: on the screen, under the pointer, for a screen reader, in a menu
    /// or in the hint of a field.
    fn said(&self) -> Vec<String> {
        let mut texts = vec![];
        let mut widgets = self.widgets();
        // What is folded in is one press away.
        for index in 0..widgets.len() {
            let row = widgets[index].clone().downcast::<adw::ExpanderRow>();
            let mut open: Vec<gtk::Widget> = row.into_iter().map(|row| row.upcast()).collect();
            while let Some(widget) = open.pop() {
                let mut child = widget.first_child();
                while let Some(widget) = child {
                    child = widget.next_sibling();
                    open.push(widget);
                }
                widgets.push(widget);
            }
        }
        for widget in widgets {
            texts.extend(widget.tooltip_text().map(String::from));
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                texts.push(label.text().into());
            } else if let Some(button) = widget.downcast_ref::<gtk::Button>() {
                // The name for a screen reader.
                texts.push(button.widget_name().into());
            } else if let Some(more) = widget.downcast_ref::<gtk::MenuButton>() {
                texts.push(more.widget_name().into());
                let mut menu = String::new();
                if let Some(entries) = more.menu_model() {
                    entries_of(&entries, &mut menu);
                }
                // The underscore marks the key of an entry.
                texts.extend(menu.lines().map(|entry| entry.replacen('_', "", 1)));
            } else if let Some(entry) = widget.downcast_ref::<gtk::SearchEntry>() {
                texts.extend(entry.placeholder_text().map(String::from));
            } else if let Some(row) = widget.downcast_ref::<adw::ComboRow>() {
                // The choices, of which only one is on the screen.
                let items = row.model().unwrap();
                let items = (0..items.n_items()).filter_map(|index| items.item(index));
                let items = items.filter_map(|item| item.downcast::<gtk::StringObject>().ok());
                texts.extend(items.map(|item| item.string().into()));
            } else if let Some(page) = widget.downcast_ref::<adw::NavigationPage>() {
                texts.push(page.title().into());
            }
        }
        texts
    }
    /// The names of the settings that the host has.
    fn setting_names(&self) -> Vec<String> {
        let listed = include_str!("../../contract/yard-rpc/v1/fixtures/settings-list.json");
        let more = fs::read_to_string(self.root.join("settings")).unwrap_or("[]".into());
        let listed: serde_json::Value = serde_json::from_str(listed).unwrap();
        let more: serde_json::Value = serde_json::from_str(&more).unwrap();
        let all = [&listed["result"]["settings"], &more];
        let all = all.into_iter().flat_map(|list| list.as_array().unwrap());
        all.map(|setting| setting["name"].as_str().unwrap().into())
            .collect()
    }
    /// The fields on the screen: the name of the draft that each one has, and its text.
    fn fields(&self) -> impl Iterator<Item = (String, String)> {
        let widgets = self.widgets();
        let titles = widgets.iter().filter_map(|widget| {
            let title = widget.has_css_class("title-2");
            let label = widget.downcast_ref::<gtk::Label>().filter(|_| title)?;
            Some(String::from(label.text()))
        });
        let titles: Vec<_> = titles.collect();
        let names = self.setting_names().into_iter();
        let setting = names.into_iter().find(|name| {
            let title = visible(&title(name).0).into_owned();
            titles.contains(&title)
        });
        let setting = setting.map(|name| format!("{DRAFT}{name}"));
        let fields = widgets.into_iter().filter_map(move |widget| {
            if let Some(row) = widget.downcast_ref::<adw::EntryRow>() {
                let draft = match &*row.title() {
                    "Yard name" => CREATE_NAME.into(),
                    "Git address of the repository" => ADDRESS.into(),
                    _ => setting.clone().unwrap_or_default(),
                };
                Some((draft, row.text().into()))
            } else {
                let buffer = widget.downcast_ref::<gtk::TextView>()?.buffer();
                let (start, end) = buffer.bounds();
                let text = buffer.text(&start, &end, false).into();
                Some((setting.clone().unwrap_or_default(), text))
            }
        });
        fields.collect::<Vec<_>>().into_iter()
    }
    /// The owner of the drafts on the screen, as they are saved with it.
    fn draft_scope(&self) -> serde_json::Value {
        let open = serde_json::from_str(&self.stored("navigation"));
        let open: serde_json::Value = open.unwrap_or_default();
        let page = self.page();
        // The synthetic owner is named after the account on its server.
        let host = match page.split(" / ").next().unwrap().split_once('@') {
            Some((user, _)) => format!("remote-owner{}", user.trim_start_matches("user")),
            None => "example-owner".into(),
        };
        let yard = match (&open["yardId"], &open["yardName"]) {
            (serde_json::Value::String(id), _) => serde_json::json!({ "id": id }),
            (_, serde_json::Value::String(name)) => serde_json::json!({ "name": name }),
            _ => serde_json::Value::Null,
        };
        serde_json::json!({"connection": open["connectionId"], "host": host, "yard": yard})
    }
    /// What fields were filled with. Only the draft of the same field of the same object is of the
    /// user.
    fn prefilled(&self) -> Vec<String> {
        let state = self.stored("desktop");
        let state = serde_json::from_str(&state).unwrap_or(serde_json::Value::Null);
        let drafts = state["drafts"].as_array().cloned().unwrap_or_default();
        let scope = self.draft_scope();
        let fields = self.fields().filter(|(field, text)| {
            let own = |draft: &serde_json::Value| {
                draft["scope"] == scope && draft["field"] == **field && draft["value"] == **text
            };
            !text.is_empty() && !drafts.iter().any(own)
        });
        fields.map(|(_, text)| text).collect()
    }
    fn show_advanced(&self) {
        assert!(WidgetExt::activate_action(&self.window(), "window.advanced", None).is_ok());
        self.advanced.set(!self.advanced.get());
    }
    fn pump(&self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn window(&self) -> gtk::Window {
        self.app
            .windows()
            .into_iter()
            .next()
            .expect("the window is open")
    }
    /// Mapped widgets of every open window, dialogs included.
    fn widgets(&self) -> Vec<gtk::Widget> {
        fn collect(widget: gtk::Widget, all: &mut Vec<gtk::Widget>) {
            // A tooltip comes with the pointer and not with what the test does.
            if widget.type_().name() == "GtkTooltipWindow" {
                return;
            }
            let mut child = widget.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                collect(widget, all);
            }
            if widget.is_mapped() {
                all.push(widget);
            }
        }
        let mut all = vec![];
        for window in gtk::Window::list_toplevels() {
            collect(window, &mut all);
        }
        all
    }
    /// Nothing that is shown needs more than a window that still has both sides.
    fn fits(&self, what: &str) {
        let split = self.find::<adw::NavigationSplitView>();
        let needed = split.measure(gtk::Orientation::Horizontal, -1).0;
        // What asks for the room, from the outside.
        let widest = || {
            let widgets = self.widgets().into_iter().rev();
            let widths = widgets.map(|part| {
                let needed = part.measure(gtk::Orientation::Horizontal, -1).0;
                (needed, part.type_().name(), part.widget_name())
            });
            let wide = widths.filter(|(needed, ..)| *needed > 300);
            wide.collect::<Vec<_>>()
        };
        assert!(needed <= 640, "{what}: {needed}: {:?}", widest());
    }
    /// The same for the narrowest windows, with the dialog that is open.
    fn fits_folded(&self, what: &str) {
        let window = self.window();
        let size = window.default_size();
        window.set_default_size(360, 640);
        let split = self.find::<adw::NavigationSplitView>();
        self.wait("the folded window", || split.is_collapsed());
        self.pump(Duration::from_millis(300));
        let mut parts = vec![split.clone().upcast::<gtk::Widget>()];
        parts.extend(split.content().and_upcast());
        let dialogs = self.widgets().into_iter();
        let dialogs = dialogs.filter(|part| part.is::<adw::Dialog>());
        parts.extend(dialogs.filter_map(|dialog| dialog.first_child()));
        for part in parts {
            let needed = part.measure(gtk::Orientation::Horizontal, -1).0;
            let kind = part.type_();
            assert!(needed <= 360, "{what}: {kind} needs {needed}");
        }
        // The names of the sections and of the page to connect stand there whole.
        for label in self.labels() {
            let section = label.ancestor(adw::ViewSwitcherBar::static_type());
            let named = section.is_some() || label.text() == "Connect a server";
            if named && label.is_mapped() {
                assert!(
                    !label.layout().is_ellipsized(),
                    "{what}: {} has {} of {}",
                    label.text(),
                    label.width(),
                    label.measure(gtk::Orientation::Horizontal, -1).1
                );
            }
        }
        // The narrowest one with both sides.
        window.set_default_size(660, 640);
        self.wait("both sides", || !split.is_collapsed());
        self.pump(Duration::from_millis(300));
        self.fits(what);
        window.set_default_size(size.0, size.1);
        self.pump(Duration::from_millis(300));
    }
    /// With text of twice the size every button at the bottom is inside of the narrowest window, and
    /// as many of them are shown as `count` says.
    fn fits_large(&self, what: &str, count: usize) {
        let window = self.window();
        let settings = gtk::Settings::default().unwrap();
        let (size, usual) = (window.default_size(), settings.gtk_xft_dpi());
        settings.set_gtk_xft_dpi(2 * 96 * 1024);
        // The frame, which a desktop without a compositor draws inside of that size.
        let content = window.first_child().unwrap();
        let area = || content.compute_bounds(&window).unwrap();
        let frame = size.0 - area().width() as i32;
        window.set_default_size(360 + frame, 640);
        self.wait("the narrow window", || area().width() == 360.0);
        self.pump(Duration::from_millis(500));
        let in_dialog = self.dialogs() > 0;
        let buttons = self.widgets().into_iter();
        let buttons = buttons.filter(|one| {
            let above = |class| one.ancestor(class).is_some();
            let mut parents = std::iter::successors(one.parent(), |one| one.parent());
            one.is::<gtk::Button>()
                && parents.any(|one| one.has_css_class("operation"))
                && above(adw::Dialog::static_type()) == in_dialog
        });
        let buttons: Vec<_> = buttons
            .filter(|one| one.ancestor(adw::PasswordEntryRow::static_type()).is_none())
            .collect();
        assert_eq!(buttons.len(), count, "{what}");
        let narrow = area();
        let mut seen: Vec<gtk::graphene::Rect> = vec![];
        for button in &buttons {
            let place = button.compute_bounds(&window).unwrap();
            let inside = narrow.contains_rect(&place);
            assert!(inside, "{what}: {place:?} is not in {narrow:?}");
            let needed = button.measure(gtk::Orientation::Horizontal, -1).0;
            assert!(
                place.width() >= needed as f32,
                "{what}: a button is cut off"
            );
            let covered = seen
                .iter()
                .any(|other| other.intersection(&place).is_some());
            assert!(!covered, "{what}: buttons overlap");
            seen.push(place);
        }
        // In a wide window they leave room for the text, with either size of it.
        window.set_default_size(1100, 780);
        for size in [settings.gtk_xft_dpi(), usual] {
            settings.set_gtk_xft_dpi(size);
            self.pump(Duration::from_millis(500));
            let of_bar = |label: &&gtk::Label| {
                let mut parents = std::iter::successors(label.parent(), |one| one.parent());
                label.wraps() && parents.any(|one| one.has_css_class("operation"))
            };
            for label in self.labels().iter().filter(of_bar) {
                assert!(label.width() > 100, "{what}: {}", label.text());
            }
            for button in &buttons {
                let place = button.compute_bounds(&window).unwrap();
                assert!(area().contains_rect(&place), "{what}: {place:?}");
            }
        }
        window.set_default_size(size.0, size.1);
        self.pump(Duration::from_millis(300));
    }
    /// The height that a part needs with the width that it has.
    fn needs(&self, part: &impl IsA<gtk::Widget>) -> i32 {
        part.measure(gtk::Orientation::Vertical, part.width()).1
    }
    fn labels(&self) -> Vec<gtk::Label> {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast().ok())
            .collect()
    }
    fn text(&self) -> String {
        let labels: Vec<_> = self.labels().iter().map(|label| label.text()).collect();
        labels.join("\n")
    }
    fn shows(&self, text: &str) -> bool {
        self.text().contains(text)
    }
    fn button(&self, name: &str) -> Option<gtk::Button> {
        self.buttons(name).into_iter().next()
    }
    fn buttons(&self, name: &str) -> Vec<gtk::Button> {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Button>().ok())
            .filter(|button| {
                let label = button.label().map(|label| label.replace('_', ""));
                label.as_deref() == Some(name) || button.widget_name() == name
            })
            .collect()
    }
    fn row(&self, title: &str) -> adw::ActionRow {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast::<adw::ActionRow>().ok())
            .find(|row| row.title() == title)
            .unwrap()
    }
    fn stack(&self) -> adw::ViewStack {
        self.find()
    }
    fn find<T: IsA<gtk::Widget>>(&self) -> T {
        let mut widgets = self.widgets().into_iter();
        widgets
            .find_map(|widget| widget.downcast().ok())
            .expect("the widget is shown")
    }
    /// Runs what the window does for a key.
    fn press(&self, trigger: &str) {
        self.press_in(self.window().upcast_ref(), trigger);
    }
    fn press_in(&self, widget: &gtk::Widget, trigger: &str) {
        let controllers = widget.observe_controllers();
        let shortcut = (0..controllers.n_items())
            .filter_map(|index| {
                let keys = controllers
                    .item(index)
                    .and_downcast::<gtk::ShortcutController>()?;
                (0..keys.n_items())
                    .filter_map(|index| keys.item(index).and_downcast::<gtk::Shortcut>())
                    .find(|shortcut| {
                        shortcut
                            .trigger()
                            .is_some_and(|keys| keys.to_str() == trigger)
                    })
            })
            .next()
            .expect("the key does something");
        let done =
            shortcut
                .action()
                .unwrap()
                .activate(gtk::ShortcutActionFlags::EXCLUSIVE, widget, None);
        assert!(done);
    }
    /// An entry of the menu of the selected object.
    fn act(&self, action: &str) {
        let action = format!("object.{action}");
        assert!(WidgetExt::activate_action(&self.window(), &action, None).is_ok());
    }
    /// All texts in the menu of the selected object.
    fn menu(&self) -> String {
        let mut text = String::new();
        let more = self.widgets().into_iter().find_map(|widget| {
            let more = widget.downcast::<gtk::MenuButton>().ok()?;
            (more.widget_name() == "More actions").then_some(more)
        });
        entries_of(&more.unwrap().menu_model().unwrap(), &mut text);
        text
    }
    /// Host and yard in the header, or the title of the page that is there instead.
    fn page(&self) -> String {
        let titles = self.widgets().into_iter().filter_map(|widget| {
            let title = widget.downcast::<adw::WindowTitle>().ok()?;
            Some(match title.subtitle().as_str() {
                "" => title.title().to_string(),
                host => format!("{host} / {}", title.title()),
            })
        });
        titles.last().unwrap_or_default()
    }
    /// The state of a navigator row in words.
    fn state(&self, row: usize) -> String {
        self.rows()[row].tooltip_text().unwrap_or_default().into()
    }
    /// The host of the selection was read and nothing is pending.
    fn connected(&self) -> bool {
        let Some(selected) = self.navigation().selected_row() else {
            return false;
        };
        let rows = self.rows();
        let Some(place) = rows.iter().position(|row| *row == selected) else {
            return false;
        };
        let mut before = rows[..=place].iter();
        let host = before.rfind(|row| row.has_css_class("host"));
        host.unwrap().tooltip_text().as_deref() == Some("Connected")
    }
    fn click(&self, name: &str) {
        self.wait(name, || {
            self.button(name)
                .is_some_and(|button| button.is_sensitive())
        });
        let button = self.button(name).unwrap();
        button.grab_focus();
        button.emit_clicked();
    }
    fn focus(&self) -> Option<gtk::Widget> {
        RootExt::focus(&self.window())
    }
    fn navigation(&self) -> gtk::ListBox {
        self.widgets()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::ListBox>().ok())
            .find(|list| list.has_css_class("navigator"))
            .unwrap()
    }
    /// The hosts and their yards, which follow "Hosts and yards".
    fn rows(&self) -> Vec<gtk::Widget> {
        let mut rows = vec![];
        let all = self.navigation().first_child().unwrap();
        assert_eq!(all.widget_name(), "Hosts and yards");
        let mut child = all.next_sibling();
        while let Some(row) = child {
            child = row.next_sibling();
            // It comes with the second host.
            if row.widget_name() != names::SHARED {
                rows.push(row);
            }
        }
        rows
    }
    /// Opens a host or a yard, or the page of all hosts for -1.
    fn select(&self, index: i32) {
        let navigation = self.navigation();
        let row = match usize::try_from(index) {
            Ok(index) => self.rows().swap_remove(index),
            Err(_) => navigation.first_child().unwrap(),
        };
        let row = row.downcast::<gtk::ListBoxRow>().unwrap();
        row.grab_focus();
        navigation.select_row(Some(&row));
    }
    /// Closes the window and opens it again.
    fn reopen(&self) {
        self.window().close();
        self.wait("the closed window", || self.app.windows().is_empty());
        build_ui(
            &self.app,
            self.root.join("state"),
            Probe::from_environment(),
        );
        self.wait("the local owner", || self.connected());
    }
    /// A read of an unchanged owner, from the first notice to usable actions.
    fn refresh(&self) {
        self.button("Refresh").unwrap().emit_clicked();
        self.pump(Duration::from_millis(400));
        self.wait("a finished read", || self.connected());
    }
    /// The owner reports a change: actions are disabled until it was read again.
    fn owner_changes(&self, action: &str) {
        self.set("hold-reads", "");
        self.set("change", "");
        let disabled = || {
            self.button(action)
                .is_some_and(|button| !button.is_sensitive())
        };
        self.wait("disabled actions", disabled);
        self.unset("hold-reads");
        self.wait("enabled actions", || !disabled() && self.connected());
    }
    fn plan(&self, action: &str) {
        self.click(action);
        self.wait("the plan", || self.reviewing());
    }
    /// The dialog with the plan is open.
    fn reviewing(&self) -> bool {
        self.button("Stop yard").is_some()
    }
    fn discard(&self) {
        self.click("Discard");
        self.wait("the discard", || {
            !self.reviewing() && self.button("Discard").is_none()
        });
    }
    fn execute(&self) {
        self.plan("Stop…");
        self.click("Stop yard");
        // While its dialog is there, closing the window closes that instead.
        self.wait("a running operation", || {
            !self.reviewing()
                && self
                    .button("Cancel")
                    .is_some_and(|cancel| cancel.is_sensitive())
        });
    }
    /// Somebody else starts the only yard, which was stopped.
    fn starts_again(&self) {
        self.yards("yards", &["default"]);
        self.set("change", "");
    }
    /// The requests that the owners got since `requests` was set.
    fn requested(&self, method: &str) -> usize {
        let requests = fs::read_to_string(self.root.join("requests")).unwrap();
        requests.lines().filter(|line| *line == method).count()
    }
    fn connect(&self) {
        self.connect_to("user@owner.test");
    }
    fn connect_to(&self, address: &str) {
        self.click("Connect a server");
        self.find::<adw::EntryRow>().set_text(address);
        self.click("Continue");
        self.click("Accept and connect");
        self.click("Open server");
        self.wait("the remote owner", || {
            self.page() == address && self.connected()
        });
    }
    /// Another Subyard, by version, contract revision and missing capabilities, answers after the
    /// connection was lost.
    fn install(&self, subyard: &str) {
        self.set("requests", "");
        self.set("subyard", subyard);
        self.set("exit", "");
        self.wait("another Subyard", || {
            let requests = fs::read_to_string(self.root.join("requests")).unwrap();
            requests.contains("rpc.negotiate")
        });
    }
    /// Opens one setting of the open object.
    fn edit(&self, title: &str) {
        self.stack().set_visible_child_name("Settings");
        let all = || {
            let mut widgets = self.widgets().into_iter();
            widgets.find_map(|widget| {
                let toggle = widget.downcast::<gtk::ToggleButton>().ok()?;
                let label = toggle.label()?;
                (label.starts_with("All ") && toggle.is_sensitive()).then_some(toggle)
            })
        };
        self.wait("the settings", || all().is_some());
        all().unwrap().set_active(true);
        self.wait(title, || self.shows(title));
        ActionRowExt::activate(&self.row(title));
        self.wait("the setting", || self.shows("Where the value comes from"));
    }
    /// The host reports which environments the yard turns on and off itself.
    fn environments(&self) {
        self.set(
            "settings",
            r#"[{"name": "ENVIRONMENT_PROFILES", "type": "name-list", "value": "sample", "application": "yard init"}]"#,
        );
        self.refresh();
    }
    fn check(&self, name: &str) -> gtk::CheckButton {
        let row = self.row(name);
        let check = row.activatable_widget().and_downcast();
        check.expect("the row has a tick")
    }
    /// Closes the dialog on the screen.
    fn leave(&self) {
        self.find::<adw::Dialog>().close();
        self.wait("the closed dialog", || self.dialogs() == 0);
    }
    fn dialogs(&self) -> usize {
        let widgets = self.widgets().into_iter();
        widgets.filter(|widget| widget.is::<adw::Dialog>()).count()
    }
    /// Whether any button of this name can be used.
    fn is_open(&self, name: &str) -> bool {
        self.buttons(name).iter().any(WidgetExt::is_sensitive)
    }
    fn stored(&self, file: &str) -> String {
        let mut text = String::new();
        // The first thing that is saved makes the directory.
        let Ok(entries) = fs::read_dir(self.root.join("state")) else {
            return text;
        };
        for entry in entries {
            let entry = entry.unwrap();
            if entry.file_name().to_string_lossy().contains(file) {
                // A file that is just being replaced is gone in between.
                text.push_str(&fs::read_to_string(entry.path()).unwrap_or_default());
            }
        }
        text
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn refreshes_and_selection_keep_rows_buttons_focus_and_scroll() {
    let names: Vec<_> = std::iter::once("default".to_string())
        .chain((0..30).map(|index| format!("yard-{index:02}")))
        .collect();
    let mut yards: Vec<_> = names.iter().map(String::as_str).collect();
    let fixture = Fixture::open(&yards);
    let before = fixture.rows();
    assert_eq!(before.len(), 32);
    fixture.select(20);
    fixture.wait("another yard", || {
        fixture.page() == "This computer / yard-18"
    });
    fixture.refresh();
    assert!(
        fixture.rows() == before,
        "selecting and reading replaced rows"
    );
    assert_eq!(fixture.focus().as_ref(), Some(&before[20]));

    // The user scrolled away; a refresh with other yards keeps that position.
    let scroll = fixture
        .navigation()
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap()
        .vadjustment();
    assert!(scroll.value() > 0.0);
    scroll.set_value(0.0);
    yards.remove(30);
    yards.insert(1, "added");
    fixture.yards("yards", &yards);
    fixture.refresh();
    let after = fixture.rows();
    assert_eq!(after.len(), 32);
    assert_eq!((&after[0], &after[1]), (&before[0], &before[1]));
    assert!(after[3..] == before[2..31], "kept yards got new rows");
    assert_eq!(fixture.focus().as_ref(), Some(&before[20]));
    assert_eq!(scroll.value(), 0.0);

    // Buttons that a read disables get their focus back.
    let start = fixture.button("Stop…").unwrap();
    start.grab_focus();
    fixture.owner_changes("Stop…");
    fixture.wait("focus on the same action", || {
        fixture.focus().as_ref() == Some(start.upcast_ref())
    });

    const CODE: &str = "Open yard-18-one in VS Code";
    let code = fixture.button(CODE).unwrap();
    code.grab_focus();
    fixture.owner_changes(CODE);
    fixture.wait("focus on the same project", || {
        fixture.focus().as_ref() == Some(code.upcast_ref())
    });
    assert!(fixture.button(CODE).as_ref() == Some(&code));
}

fn yard_id(digit: char) -> String {
    let group = digit.to_string();
    format!(
        r#"{{"id": "{}-0000-4000-8000-000000000000"}}"#,
        group.repeat(8)
    )
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn rows_and_plans_follow_the_yard_and_not_its_name() {
    let fixture = Fixture::open(&["default"]);
    let show = |yards: &[(&str, String)]| {
        fixture.yards_with("yards", yards);
        fixture.refresh();
    };
    show(&[("default", yard_id('d')), ("work", yard_id('a'))]);
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    let before = fixture.rows();

    // Renamed, with a check result: the same row with new texts.
    let checked = yard_id('a').replace(
        '}',
        r#", "readiness": {"freshness": "current", "findings": 2, "unknown": 0}}"#,
    );
    show(&[("default", yard_id('d')), ("lab", checked)]);
    assert!(fixture.rows() == before, "a rename replaced rows");
    assert!(fixture.page() == "This computer / lab" && !fixture.shows("work-"));
    // The page read one of them, and the row says the same.
    fixture.wait("the problems", || fixture.state(2) == "Running, 1 problem");
    let row = &before[2];
    let described = || gtk::test_accessible_has_property(row, gtk::AccessibleProperty::Description);
    assert!(described());
    assert_eq!(fixture.focus().as_ref(), Some(row));
    assert_eq!(
        fixture.navigation().selected_row().as_ref(),
        row.downcast_ref()
    );
    show(&[("default", yard_id('d')), ("lab", yard_id('a'))]);
    assert!(described() && fixture.state(2) == "Running");

    // Another yard under the same name: a new row, and the selection does not pass on.
    show(&[("default", yard_id('d')), ("lab", yard_id('b'))]);
    let after = fixture.rows();
    assert!(after[..2] == before[..2] && after[2] != before[2]);
    assert!(fixture.page() == "This computer");
    assert!(fixture.shows("Yard “lab” is no longer here"));
    assert!(fixture.shows("Another one has its name now."));
    assert_eq!(fixture.focus().as_ref(), Some(&after[0]));
    // It stays until something is opened, and reading again does not change that.
    fixture.refresh();
    fixture.click("Show yards");
    assert!(fixture.page() == "This computer" && !fixture.shows("no longer here"));
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });

    // A reviewed plan cannot reach the yard that took over its name.
    fixture.plan("Stop…");
    assert!(fixture.button("Stop yard").unwrap().is_sensitive());
    show(&[("default", yard_id('c')), ("lab", yard_id('b'))]);
    fixture.wait("the page for the yard that is gone", || {
        fixture.shows("Yard “default” is no longer here")
    });
    assert!(fixture.page() == "This computer" && fixture.rows()[1] != before[1]);
    assert!(!fixture.is_open("Stop yard"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_refresh_without_changes_keeps_every_widget_and_reads_details_once() {
    let fixture = Fixture::open(&["default", "work"]);
    let quiet = || {
        fixture.wait("usable actions", || {
            fixture
                .button("Refresh")
                .is_some_and(|refresh| refresh.is_sensitive())
                && fixture.connected()
        });
        fixture.pump(Duration::from_millis(300));
    };
    // A yard, then its owner host.
    for (row, details) in [(1, "yard.status"), (0, "host.sync.status")] {
        fixture.select(row);
        quiet();
        let before = fixture.widgets();
        fixture.set("requests", "");
        fixture.refresh();
        quiet();
        assert!(fixture.widgets() == before, "row {row}: replaced widgets");
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        let count = |method| requests.lines().filter(|line| *line == method).count();
        assert_eq!(
            (count("owner.inventory"), count(details)),
            (1, 1),
            "{requests}"
        );
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_yard_that_is_read_with_commands_becomes_current_and_its_stop_outside_is_noticed() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("commands", "");
    fixture.select(1);
    fixture.set("requests", "");
    fixture.refresh();
    let current = || fixture.connected() && fixture.is_open("Refresh") && fixture.is_open("Stop…");
    fixture.wait("usable actions", current);
    let reads = || {
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        let count = |method| requests.lines().filter(|line| *line == method).count();
        (count("owner.inventory"), count("yard.status"))
    };
    for _ in 0..10 {
        fixture.pump(Duration::from_millis(100));
        assert!(current());
    }
    assert_eq!(reads(), (1, 1));
    // Somebody stops it.
    let stopped = r#"{"state": "STOPPED"}"#.into();
    fixture.yards_with("yards", &[("default", stopped)]);
    fixture.set("change", "");
    fixture.wait("the stopped yard", || {
        fixture.connected() && fixture.is_open("Start") && !fixture.is_open("Stop…")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_update_outside_the_window_reconnects_once_and_repeats_no_plan() {
    let fixture = Fixture::open(&["default"]);
    let stack = fixture.stack();
    fixture.edit(PORT);
    let line = || fixture.find::<adw::EntryRow>();
    line().set_text("2300");
    fixture.leave();
    stack.set_visible_child_name("Overview");
    let count = |method: &str| {
        let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
        requests.lines().filter(|line| *line == method).count()
    };
    let reconnected = || {
        fixture.wait("a new session", || count("rpc.negotiate") == 1);
        fixture.wait("usable actions", || {
            fixture
                .button("Stop…")
                .is_some_and(|stop| stop.is_sensitive())
        });
        // Long enough for a loop to show.
        fixture.pump(Duration::from_millis(1500));
        assert_eq!(count("rpc.negotiate"), 1);
        assert!(!fixture.shows("Connection lost"));
        fixture.edit(PORT);
        assert_eq!(line().text(), "2300");
        fixture.leave();
        assert!(fixture.stored("desktop").contains("2300"));
        stack.set_visible_child_name("Overview");
    };

    // Another program updated Subyard: the plan is refused and not sent again.
    fixture.set("requests", "");
    fixture.set("release", "2");
    fixture.click("Stop…");
    fixture.wait("the refusal", || {
        fixture.shows("Not possible now: Stop yard")
    });
    reconnected();
    assert_eq!(
        (count("operation.plan"), count("operation.execute")),
        (1, 0)
    );

    // The next change works. It reports that the session is outdated.
    fixture.set("follow-up", "");
    fixture.execute();
    fixture.set("requests", "");
    fixture.set("release", "3");
    fixture.set("finish", "");
    fixture.wait("the outcome", || fixture.shows(DONE));
    fixture.starts_again();
    reconnected();
    assert_eq!(
        (count("operation.plan"), count("operation.execute")),
        (0, 0)
    );
    fixture.plan("Stop…");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_older_or_newer_subyard_keeps_the_page_and_names_the_side_to_update() {
    let fixture = Fixture::open(&["default"]);
    let stack = fixture.stack();
    let tab = |name: &str| stack.set_visible_child_name(name);
    let reason = |name: &str| {
        let button = fixture.button(name).unwrap();
        (button.is_sensitive(), button.tooltip_text())
    };
    let install = |subyard: &str| fixture.install(subyard);
    let settled = |button: &str| {
        fixture.wait("the details", || {
            fixture.connected() && fixture.button(button).is_some_and(|b| b.is_sensitive())
        });
    };
    let tabs = || {
        let pages = stack.pages();
        let pages = (0..pages.n_items()).filter_map(|index| pages.item(index));
        let shown = pages.filter(|page| page.property::<bool>("visible"));
        if stack.is_mapped() {
            shown.count()
        } else {
            0
        }
    };
    fixture.edit(PORT);
    fixture.find::<adw::EntryRow>().set_text("2300");
    fixture.leave();
    tab("Overview");

    // With settings, sessions and live updates missing, the rest works.
    let missing = "This computer does not offer this.";
    install("0.44.0 7 settings-list-v1 session-prepare-v1 ordered-events");
    settled("Stop…");
    assert_eq!(tabs(), 4);
    assert!(fixture.menu().contains(missing));
    assert_eq!(
        reason("Open default-one in VS Code"),
        (false, Some(missing.into()))
    );
    tab("Settings");
    fixture.wait("the placeholder", || fixture.shows(missing));
    assert!(!fixture.shows(PORT));
    tab("Environments");
    fixture.wait("the reason", || {
        fixture.shows("Environments cannot be changed without the settings of this yard.")
    });
    tab("Overview");
    fixture.plan("Stop…");
    fixture.discard();

    // Newer: only the reviewed changes wait for Veranda. The draft is still there, and an editor
    // without one has the value of now.
    fixture.set("persist", "changed meanwhile");
    let new = "This computer has a newer Subyard that works differently. Update Veranda.";
    install("future 8 operation-steps-v1");
    settled("Open default-one in VS Code");
    assert_eq!(reason("Stop…"), (false, Some(new.into())));
    assert_eq!(tabs(), 4);
    fixture.edit(PORT);
    assert_eq!(fixture.find::<adw::EntryRow>().text(), "2300");
    fixture.wait("the reason", || {
        reason("Review change") == (false, Some(new.into()))
    });
    fixture.leave();
    fixture.edit(LINKS);
    let buffer = fixture.find::<gtk::TextView>().buffer();
    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
    assert_eq!(text, "changed meanwhile");
    fixture.leave();
    assert!(!fixture.stored("desktop").contains("changed meanwhile"));
    tab("Overview");
    fixture.select(0);
    fixture.wait("the reason at the row for new yards", || {
        fixture.connected() && fixture.shows(new)
    });

    // Newer without a difference is no problem.
    install("future 8");
    fixture.wait("the row for new yards", || {
        fixture.connected() && !fixture.shows(new)
    });
    ActionRowExt::activate(&fixture.row("Create yard…"));
    fixture.wait("the form for new yards", || {
        fixture.shows("The plan shows what is created before anything happens.")
    });
    fixture.leave();
    assert!(!fixture.shows("Update Veranda") && !fixture.shows("Needs Subyard"));

    // Refused: the host stays, and its page is the answer for all of it.
    install("0.42.1 6");
    let refused = "Needs Subyard 0.44.0 or newer. This computer has 0.42.1.";
    fixture.wait("the refusal", || fixture.shows(refused));
    for row in 0..2 {
        assert_eq!(fixture.rows().len(), 2);
        assert_eq!(fixture.text().matches(refused).count(), 1);
        assert!(!fixture.shows("incompatible_engine"));
        assert!(tabs() == 0 && fixture.button("Stop…").is_none());
        fixture.select(row);
    }
    fixture.unset("subyard");
    fixture.click("Refresh");
    settled("Open default-one in VS Code");
    assert!(tabs() > 0 && !fixture.shows(refused));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_finished_operation_is_read_without_live_updates_and_the_open_yard() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.install("0.44.0 7 ordered-events cancellation");
    fixture.wait("the connection", || fixture.connected());
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.wait("the operation", || {
        fs::read_to_string(fixture.root.join("requests"))
            .unwrap()
            .contains("operation.execute")
    });
    let cancel = fixture.button("Cancel").unwrap();
    let missing = "This computer does not offer this.";
    assert_eq!(cancel.tooltip_text().as_deref(), Some(missing));
    fixture.pump(Duration::from_millis(200));
    assert!(!cancel.is_sensitive());

    // Another yard is open when it finishes; the session that ran it is no longer read.
    fixture.select(1);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    fixture.pump(Duration::from_millis(400));
    fixture.yards("yards", &["default", "work", "added"]);
    fixture.pump(Duration::from_millis(400));
    assert_eq!(fixture.rows().len(), 3, "nothing tells about a change");
    fixture.set("finish", "");
    fixture.wait("the inventory after the operation", || {
        fixture.rows().len() == 4 && fixture.connected()
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn cancellation_depends_on_the_session_that_runs_the_operation() {
    let fixture = Fixture::open(&["default", "work", "lab"]);
    let select = |row, yard: &str| {
        fixture.select(row);
        fixture.wait("the yard", || {
            fixture.page() == format!("This computer / {yard}")
        });
    };
    // Only the owner's session is replaced; the one of the yard runs on.
    let replace_owner = |subyard: &str| {
        fixture.set("requests", "");
        fixture.set("subyard", subyard);
        fixture.set("exit-default", "");
        fixture.wait("another Subyard", || {
            let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
            requests.contains("owner.inventory") && fixture.connected()
        });
        fixture.pump(Duration::from_millis(400));
    };
    let cancel = || {
        let button = fixture.button("Cancel").unwrap();
        (button.is_sensitive(), button.tooltip_text())
    };
    select(2, "work");
    fixture.execute();
    replace_owner("0.44.0 7 cancellation");
    assert_eq!(cancel(), (true, None));
    fixture.click("Cancel");
    fixture.wait("the outcome", || fixture.shows("Cancelled: Stop yard"));

    select(3, "lab");
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.wait("the operation", || fixture.shows("Stopping yard lab"));
    replace_owner("0.44.0 7");
    let missing = "This computer does not offer this.";
    assert_eq!(cancel(), (false, Some(missing.into())));
    fixture.set("finish", "");
    fixture.wait("the outcome", || fixture.shows(DONE));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_review_ends_with_its_renewed_or_lost_session() {
    let fixture = Fixture::open(&["default"]);
    for lost in [false, true] {
        fixture.plan("Stop…");
        fixture.set("requests", "");
        if lost {
            fixture.set("exit", "");
        } else {
            // Another request learns that Subyard was updated.
            fixture.set("release", "2");
            fixture.act("terminal");
        }
        fixture.wait("the dropped review", || {
            fixture.shows("Not started: Stop yard") && fixture.shows("lost or renewed")
        });
        fixture.wait("the closed plan", || !fixture.reviewing());
        let requests = || fs::read_to_string(fixture.root.join("requests")).unwrap();
        fixture.wait("the new session", || {
            requests().contains("rpc.negotiate")
                && fixture
                    .button("Stop…")
                    .is_some_and(|stop| stop.is_sensitive())
                && fixture.connected()
        });
        assert!(!requests().contains("operation."));
    }
    fixture.plan("Stop…");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_opens_only_if_the_user_stayed_and_never_focuses_the_confirming_button() {
    let fixture = Fixture::open(&["default", "work"]);
    let stop = fixture.button("Stop…").unwrap();
    fixture.plan("Stop…");
    let fact = fixture.row("Can be undone");
    assert_eq!(
        fact.subtitle().as_deref(),
        Some("Yes. To go back, start it again.")
    );
    assert_eq!(fixture.focus().as_ref(), Some(fact.upcast_ref()));
    let window = fixture.window();
    assert!(window.default_widget().is_none(), "Enter confirms nothing");
    assert!(fixture.shows("Stop yard default on this computer?"));

    // Closing the dialog discards the plan and leads back.
    fixture.set("requests", "");
    fixture.find::<adw::Dialog>().close();
    fixture.wait("the discard", || {
        !fixture.reviewing() && fixture.button("Discard").is_none()
    });
    fixture.wait("the way back", || {
        fixture.focus().as_ref() == Some(stop.upcast_ref())
    });
    let requests = fs::read_to_string(fixture.root.join("requests")).unwrap();
    assert!(!requests.contains("operation.execute"), "{requests}");

    // The user went on: the bar offers the plan and leads to its yard.
    fixture.set("hold-plan", "");
    fixture.click("Stop…");
    fixture.wait("the bar", || {
        fixture.shows("The host is preparing the plan")
    });
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    let row = fixture.focus();
    fixture.unset("hold-plan");
    fixture.wait("the offer", || fixture.shows("Waits for your review"));
    fixture.pump(Duration::from_millis(100));
    assert!(!fixture.reviewing());
    assert_eq!(fixture.focus(), row);
    fixture.click("Review");
    fixture.wait("the plan", || fixture.reviewing());
    assert_eq!(fixture.page(), "This computer / default");
    fixture.wait("a usable plan", || {
        fixture.button("Stop yard").unwrap().is_sensitive()
    });

    // The page of another yard has the same button, and the focus is on it.
    fixture.discard();
    fixture.set("hold-plan", "");
    fixture.click("Stop…");
    fixture.wait("the bar", || {
        fixture.shows("The host is preparing the plan")
    });
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    assert!(stop.grab_focus());
    fixture.unset("hold-plan");
    fixture.wait("the offer", || fixture.shows("Waits for your review"));
    fixture.pump(Duration::from_millis(100));
    assert!(!fixture.reviewing() && fixture.page() == "This computer / work");
    fixture.click("Review");
    fixture.wait("a usable plan", || {
        fixture
            .button("Stop yard")
            .is_some_and(|stop| stop.is_sensitive())
    });

    // The confirming button had the focus when a change disabled it.
    fixture.button("Stop yard").unwrap().grab_focus();
    fixture.owner_changes("Stop yard");
    fixture.wait("the focus on the plan", || {
        fixture.focus().as_ref() == Some(fixture.row("Can be undone").upcast_ref())
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_page_does_not_wait_for_its_slow_checks() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.set("hold-checks", "");
    fixture.select(2);
    fixture.wait("the page", || {
        fixture.page() == "This computer / work"
            && fixture.shows("Settings: ")
            && !fixture.shows("Settings: being checked")
    });
    assert!(fixture.shows("Problems: being checked") && fixture.shows("Network: being checked"));
    let row = fixture.row("Problems: being checked");
    let code = fixture.button("Open work-one in VS Code").unwrap();
    code.grab_focus();
    fixture.unset("hold-checks");
    fixture.wait("the answers", || !fixture.shows("being checked"));
    assert!(row.title().starts_with("Problems: 1 found"));
    assert_eq!(fixture.focus().as_ref(), Some(code.upcast_ref()));

    // A yard that Subyard only knows by its settings: its page and its row offer the same plan.
    let missing = r#"{"state": "NOT_CREATED"}"#.to_owned();
    fixture.yards_with("yards", &[("default", "{}".into()), ("work", missing)]);
    fixture.refresh();
    assert!(fixture.button("Start").is_none() && fixture.button("Stop…").is_none());
    let plan = |button: &str| {
        fixture.click(button);
        fixture.wait("the plan", || {
            fixture.shows("Create yard work on this computer?")
        });
        fixture.discard();
    };
    plan("Create…");
    fixture.select(0);
    fixture.wait("the host", || fixture.page() == "This computer");
    plan("Create work");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn every_icon_is_drawn_and_known_to_the_check_of_the_package() {
    let fixture = Fixture::open(&["default", "work"]);
    let known = crate::icons::all();
    assert_eq!(crate::icons::missing(known.clone()), [""; 0]);
    // The check itself notices what is not there.
    let wrong = ["no-such-symbolic".to_owned()];
    assert_eq!(crate::icons::missing(wrong.clone()), wrong);
    fixture.plan("Stop…");
    let widgets = fixture.widgets().into_iter();
    let images = widgets.filter_map(|widget| widget.downcast::<gtk::Image>().ok());
    let shown: Vec<_> = images.filter_map(|image| image.icon_name()).collect();
    assert!(shown.len() > 20, "{shown:?}");
    for icon in shown {
        assert!(known.iter().any(|name| *name == icon), "{icon}");
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_answer_on_its_way_concludes_nothing_and_ends_on_any_yard() {
    let fixture = Fixture::open(&["default", "work"]);
    let problems = r#"{"readiness": {"freshness": "current", "findings": 2, "unknown": 0}}"#;
    fixture.yards_with(
        "yards",
        &[("default", problems.into()), ("work", problems.into())],
    );
    fixture.refresh();
    // The page has read one problem, so the lists do not say two.
    fixture.wait("the same number everywhere", || {
        fixture.shows("Problems: 1 found") && fixture.state(1) == "Running, 1 problem"
    });
    let height = fixture.row("Problems: 1 found").height();

    // The host reports a change and answers late: nothing old looks like a result.
    fixture.set("hold-reads", "");
    fixture.set("change", "");
    fixture.wait("no conclusion", || {
        fixture.shows("Problems: being checked")
            && fixture.state(1) == "Running, 1 problem, being checked"
    });
    for said in ["Problems: 1 found", "Settings: all", "Environments: 1"] {
        assert!(!fixture.shows(said), "{said}");
    }
    assert_eq!(fixture.row("Problems: being checked").height(), height);

    // The user asks as well, and goes on to another yard before the answer.
    fixture.click("Refresh");
    fixture.select(2);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / work"
    });
    fixture.unset("hold-reads");
    fixture.wait("the end of the read", || {
        fixture.connected() && !fixture.shows("being checked")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_answer_counts_only_for_the_inventory_it_was_asked_with() {
    let fixture = Fixture::open(&["default"]);
    let stack = fixture.stack();
    let text = fixture.text();
    let mut lines = text.lines();
    let old = lines.find(|line| line.starts_with("Settings: ")).unwrap();
    let waiting = || {
        // The rows stay, and nothing old is a result or can be confirmed.
        stack.set_visible_child_name("Overview");
        fixture.wait("the checks", || {
            fixture.shows("Settings: being checked") && fixture.shows("Problems: being checked")
        });
        assert!(!fixture.shows(old));
        for tab in ["Settings", "Environments"] {
            stack.set_visible_child_name(tab);
            fixture.wait(tab, || fixture.shows("being checked"));
            assert!(fixture.button("Review change").is_some());
            assert!(!fixture.is_open("Review change"), "{tab}");
        }
    };
    fixture.environments();
    stack.set_visible_child_name("Environments");
    fixture.wait("the environments", || {
        fixture.shows("Turned on for this yard.")
    });
    fixture.check("sample").set_active(false);
    fixture.wait("the form", || fixture.is_open("Review change"));
    fixture.edit(PORT);
    let draft: adw::EntryRow = fixture.find();
    draft.set_text("2300");
    assert!(fixture.is_open("Review change"));

    // The user reads again, without any change on the host, and the details take their time.
    fixture.set("hold-details", "");
    fixture.set("requests", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the newer inventory", || {
        fixture.requested("settings.list") == 1 && fixture.connected()
    });
    waiting();
    // A draft can be written on; it stays where it is.
    stack.set_visible_child_name("Settings");
    fixture.wait("the draft", || draft.is_mapped());
    assert!(draft.is_sensitive());

    // Now the host changes while they are on their way: they are about the time before that.
    fixture.set("hold-reads", "");
    fixture.set("change", "");
    fixture.wait("the change", || !fixture.connected());
    fixture.unset("hold-details");
    fixture.wait("the next inventory read", || {
        fixture.requested("owner.inventory") == 2
    });
    fixture.pump(Duration::from_millis(200));
    waiting();
    assert_eq!(fixture.requested("settings.list"), 1);

    fixture.unset("hold-reads");
    stack.set_visible_child_name("Settings");
    fixture.wait("the form for the last inventory", || {
        fixture.is_open("Review change")
    });
    // One change can be reported twice, so there can be more than one further read.
    assert!(fixture.requested("settings.list") > 1);
    assert!(draft.is_mapped() && draft.text() == "2300");
    fixture.leave();
    stack.set_visible_child_name("Overview");
    fixture.wait("the same results", || fixture.shows(old));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_draft_outlives_its_dialog_refreshes_and_other_yards_and_ends_when_it_is_dropped() {
    let fixture = Fixture::open(&["default", "work"]);
    let line = || fixture.find::<adw::EntryRow>();
    let saved = |value| fixture.stored("desktop").contains(value);
    fixture.edit(PORT);
    assert_eq!(line().text(), "2222");
    // The value comes from elsewhere, so that it can be saved for this yard as it is.
    assert!(fixture.is_open("Review change") && !fixture.is_open("Discard draft"));
    line().set_text("2300");
    fixture.wait("the draft", || saved("2300"));
    // A read behind the dialog leaves the entry, its caret and its selection.
    let entry = line();
    entry.select_region(1, 3);
    let reads = fixture.requested("settings.list");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the read", || {
        fixture.requested("settings.list") > reads && fixture.connected()
    });
    assert_eq!(line(), entry);
    assert_eq!(
        (&*entry.text(), entry.selection_bounds()),
        ("2300", Some((1, 3)))
    );
    fixture.leave();
    assert!(fixture.shows("not saved yet"));
    fixture.select(2);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / work" && fixture.connected()
    });
    fixture.edit(PORT);
    assert_eq!(line().text(), "2222");
    fixture.leave();
    assert!(!fixture.shows("not saved yet"));
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    // The host has another value now. The draft stays, and the review is made with it.
    fixture.set("settings", r#"[{"name": "SSH_PORT", "value": "2230"}]"#);
    fixture.refresh();
    fixture.edit(PORT);
    fixture.wait("the new value", || fixture.shows("this computer: 2230"));
    assert_eq!(line().text(), "2300");
    fixture.click("Review change");
    fixture.wait("the plan", || fixture.button("Save change").is_some());
    fixture.wait("the plan alone", || fixture.dialogs() == 1);
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.dialogs() == 0);
    assert!(saved("2300"), "a discarded plan leaves the draft");

    // Writing the old value again or dropping the draft ends it.
    fixture.edit(PORT);
    line().set_text("2230");
    fixture.wait("no draft", || {
        !saved("2300") && !fixture.is_open("Discard draft")
    });
    line().set_text("2301");
    fixture.click("Discard draft");
    fixture.wait("the value in force", || line().text() == "2230");
    fixture.wait("no draft", || !saved("2301"));

    // A setting that the host does not have any more takes its dialog with it.
    fixture.set("without", "SSH_PORT");
    fixture.refresh();
    fixture.wait("the closed dialog", || fixture.dialogs() == 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn settings_are_filtered_searched_reset_and_only_changed_where_veranda_knows_them() {
    let fixture = Fixture::open(&["default"]);
    fixture.set(
        "settings",
        r#"[{"name": "LIMITS_CPU", "summary": "Processor cores", "owner": "yard-resources", "type": "string", "value": "6", "provenance": [
              {"scope": "default", "role": "shipped", "status": "overridden", "value": "2"},
              {"scope": "yard", "role": "scalar settings", "status": "effective", "value": "6"}]},
            {"name": "NEST", "summary": "Containers inside", "owner": "yard-security", "type": "boolean", "value": "1"},
            {"name": "ODD", "summary": "Neither yes nor no", "owner": "yard-security", "type": "boolean", "value": "maybe"},
            {"name": "NEWER", "summary": "Of a later release", "type": "hologram"}]"#,
    );
    fixture.refresh();
    fixture.stack().set_visible_child_name("Settings");
    fixture.wait("the changed one", || fixture.shows("Processor cores"));
    assert!(!fixture.shows(PORT) && !fixture.shows("Containers inside"));
    let search: gtk::SearchEntry = fixture.find();
    search.grab_focus();
    let focus = fixture.focus();
    search.set_text("inside");
    fixture.wait("the hint", || {
        fixture.shows("No changed setting matches “inside”. All settings have 1 that does.")
    });
    let toggles = || {
        let widgets = fixture.widgets().into_iter();
        let toggles = widgets.filter_map(|widget| widget.downcast::<gtk::ToggleButton>().ok());
        let labels = toggles.filter_map(|toggle| Some((toggle.label()?.to_string(), toggle)));
        labels.collect::<std::collections::HashMap<_, _>>()
    };
    toggles()["All 7"].set_active(true);
    fixture.wait("the match", || fixture.shows("Containers inside"));
    // The focus and the text stay while the page is read again.
    fixture.refresh();
    assert_eq!((fixture.focus(), &*search.text()), (focus, "inside"));
    assert!(fixture.shows("Containers inside") && !fixture.shows("Processor cores"));
    search.set_text("");

    // In a narrow window a value has a line of its own below the title.
    // While the window changes its layout, no row is on the screen for a moment.
    let nest = "Nest (Subyard says: “NEST”)";
    let place = |text: &str| {
        fixture.shows("Containers inside").then_some(())?;
        let row = fixture.row(nest);
        let labels = fixture.widgets().into_iter().filter_map(|widget| {
            let label = widget.downcast::<gtk::Label>().ok()?;
            (label.is_ancestor(&row) && label.is_mapped() && label.text() == text).then_some(label)
        });
        let mut places = labels.map(|label| label.compute_bounds(&row).unwrap());
        places.next().map(|place| (place.x(), place.y()))
    };
    let both = || place(nest).zip(place("yes"));
    let beside = || both().is_some_and(|(title, value)| value.0 > title.0 + 100.0);
    fixture.wait("the wide row", beside);
    fixture.window().set_default_size(400, 780);
    fixture.wait("the narrow row", || {
        both().is_some_and(|(title, value)| value.1 > title.1 && value.0 == title.0)
    });
    fixture.window().set_default_size(1100, 780);
    fixture.wait("the wide row", beside);

    // Yes and no are words, and another choice is a change.
    fixture.edit(nest);
    let choice: adw::ComboRow = fixture.find();
    assert_eq!(choice.selected(), 0);
    choice.set_selected(1);
    let changed = || fixture.is_open("Review change") && fixture.is_open("Discard draft");
    fixture.wait("the draft", changed);
    fixture.leave();

    // A value that is not among the choices leaves them when another one is chosen.
    fixture.edit("Odd (Subyard says: “ODD”)");
    fixture.wait("the value", || fixture.shows("maybe (now)"));
    let choice: adw::ComboRow = fixture.find();
    let chosen = choice.model().unwrap().n_items() - 1;
    choice.set_selected(chosen);
    fixture.wait("the draft", changed);
    fixture.leave();

    fixture.edit("Newer (Subyard says: “NEWER”)");
    assert!(fixture.button("Review change").is_none());
    fixture.leave();

    fixture.edit("Number of CPUs the yard may use");
    assert!(!fixture.is_open("Review change"), "this is saved already");
    assert!(fixture.shows("Reset goes back to 2 from: Built-in default"));
    fixture.click("Reset");
    fixture.wait("the plan", || {
        fixture.shows("Reset a setting of yard default on this computer?")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn environments_are_turned_on_together_and_set_up_one_by_one() {
    let fixture = Fixture::open(&["default"]);
    fixture.set(
        "profiles",
        r#"[{"name": "sample", "convergence": "changes-required"}, {"name": "locked", "effective": false, "eligible": false, "eligibility": "dedicated-role-required"}]"#,
    );
    fixture.environments();
    fixture.stack().set_visible_child_name("Environments");
    fixture.wait("the environments", || fixture.shows("Needs setup"));
    assert!(fixture.button("Review change").is_none());
    assert!(!fixture.check("locked").is_sensitive());
    fixture.check("resource-only").set_active(true);
    fixture.check("sample").set_active(false);
    fixture.wait("the change", || {
        fixture.shows("Selection changed: +resource-only −sample.")
    });
    // A section with a dot says what it stands for, wherever the sections are.
    let told = |section: &str| {
        let widgets = fixture.widgets().into_iter();
        let buttons = widgets.filter(|widget| widget.type_().name() == "AdwViewSwitcherButton");
        let told = buttons.filter(|button| {
            button.property::<Option<String>>("label").as_deref() == Some(section)
        });
        let told: Vec<_> = told.map(|button| button.tooltip_text()).collect();
        assert!(!told.is_empty());
        told
    };
    fixture.wait("the reason of the dot", || {
        let dot = "Needs attention\nEnvironments: sample needs setup";
        told("Environments")
            .iter()
            .all(|text| text.as_deref() == Some(dot))
    });
    assert!(told("Settings").iter().all(Option::is_none));
    // Another read keeps the ticks.
    fixture.refresh();
    assert!(!fixture.check("sample").is_active() && fixture.check("resource-only").is_active());
    fixture.click("Discard draft");
    fixture.wait("the saved selection", || {
        fixture.check("sample").is_active() && fixture.button("Review change").is_none()
    });
    fixture.check("sample").set_active(false);
    fixture.click("Review change");
    fixture.wait("the plan", || {
        fixture.shows("Change the environments of yard default on this computer?")
    });
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.dialogs() == 0);
    fixture.check("sample").set_active(true);
    fixture.wait("the plan for the setup", || {
        // A press meets a full queue while the discard is on its way, and says so.
        if !fixture.shows("Set up sample in yard default") {
            fixture.click("Set up sample");
            fixture.pump(Duration::from_millis(100));
        }
        fixture.shows("Set up sample in yard default on this computer?")
    });
}

/// The repository as a host reports it when nothing is to be done.
const IN_ORDER: &str = r#"{"git": {"branch": "main", "upstream": "origin/main", "head": "1", "relation": "up-to-date",
    "worktree": "clean", "remote": "ssh://git.example/config.git", "staged": 0, "unstaged": 0, "untracked": 0,
    "conflicts": 0, "ahead": 0, "behind": 0, "lastFetch": "2026-01-02T03:04:05Z", "available": true}}"#;

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_look_at_the_git_server_happens_only_when_asked_and_counts_until_something_changes() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.set("sync", IN_ORDER);
    fixture.select(0);
    fixture.refresh();
    let same = "Up to date with the shared copy";
    let checked = "Shared settings: up to date";
    fixture.wait("the check", || fixture.shows(checked));
    fixture.stack().set_visible_child_name("Repository");
    fixture.wait("the history", || {
        fixture.shows(same) && fixture.shows("A change in history")
    });
    assert!(fixture.shows(
        "Operating system image for a new yard: yard build · images:debian/12 → images:debian/13"
    ));
    // Nothing is to be saved, and receiving asks the host for a plan.
    assert!(!fixture.is_open("Save to the shared settings"));
    assert!(fixture.is_open("Receive the shared settings"));

    let look = "Refresh from the Git server";
    fixture.set("hold-look", "");
    fixture.set("requests", "");
    fixture.click(look);
    fixture.wait("the question", || fixture.shows("is being asked"));
    assert!(!fixture.is_open(look));
    fixture.unset("hold-look");
    fixture.wait("the answer", || {
        fixture.shows("3 newer changes are waiting in the shared copy")
    });
    assert!(fixture.shows("A change in incoming") && fixture.shows("and 2 more"));
    // Two lists, the second one from the host alone; the page and the inventory are not read again.
    assert_eq!(fixture.requested("host.sync.history"), 2);
    assert_eq!(fixture.requested("host.sync.status"), 0);
    fixture.stack().set_visible_child_name("Overview");
    fixture.wait("the same in the check", || {
        fixture.shows("Shared settings: 3 newer changes are waiting")
    });

    // After a change the host is asked anew, and it only knows of the earlier look.
    fixture.set("change", "");
    fixture.wait("the earlier look", || fixture.shows(checked));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_repository_is_connected_by_an_address_and_nothing_else_is_kept_of_it() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("sync", r#"{"registration": "not-configured", "git": null}"#);
    fixture.select(0);
    fixture.refresh();
    fixture.stack().set_visible_child_name("Repository");
    let connect = "Connect a repository…";
    fixture.wait("the offer", || fixture.is_open(connect));
    assert!(fixture.button("Receive the shared settings").is_none());
    let open = || {
        fixture.click(connect);
        fixture.wait("the dialog", || {
            fixture.shows("Git address of the repository")
        });
    };
    open();
    let line = || fixture.find::<adw::EntryRow>();
    let saved = |value| fixture.stored("desktop").contains(value);
    line().set_text("https://user:word@git.example/a.git");
    fixture.wait("the reason", || {
        fixture.shows("Use an SSH or HTTPS address without a password")
    });
    assert!(!fixture.is_open("Review plan"));
    line().set_text("ssh://git.example/a.git");
    fixture.wait("the draft", || {
        saved("ssh://git.example/a.git") && fixture.is_open("Review plan")
    });
    line().set_text("ssh://git.example/a.git?word");
    fixture.wait("no draft", || !saved("git.example"));
    line().set_text("ssh://git.example/b.git");
    fixture.wait("the draft", || saved("b.git"));
    fixture.leave();
    fixture.refresh();
    open();
    assert_eq!(line().text(), "ssh://git.example/b.git");
    fixture.wait("the read", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.wait("the plan in place of the address", || {
        fixture.button("Connect").is_some() && fixture.dialogs() == 1
    });
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.dialogs() == 0);

    // Once it is connected, the address is no draft any more.
    fixture.set("sync", IN_ORDER);
    fixture.refresh();
    fixture.wait("the connection", || !saved("b.git"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_new_yard_has_a_free_name_and_a_choice_that_the_host_still_offers() {
    let fixture = Fixture::open(&["default"]);
    fixture.set(
        "profiles",
        r#"[{"name": "small", "hasYardPreset": true}, {"name": "large", "hasYardPreset": true}]"#,
    );
    fixture.select(0);
    fixture.refresh();
    let line = || fixture.find::<adw::EntryRow>();
    let preset = || fixture.find::<adw::ComboRow>();
    let saved = |value: &str| fixture.stored("desktop").contains(value);
    let open = || {
        ActionRowExt::activate(&fixture.row("Create yard…"));
        fixture.wait("the dialog", || fixture.shows("Yard name"));
    };
    open();
    assert!(!fixture.is_open("Review plan"));
    line().set_text("default");
    fixture.wait("the reason", || {
        fixture.shows("has a yard with that name already")
    });
    assert!(!fixture.is_open("Review plan"));
    line().set_text("other");
    let names = preset().model().unwrap();
    let large = (0..names.n_items()).find(|index| {
        let name = names.item(*index).and_downcast::<gtk::StringObject>();
        name.is_some_and(|name| name.string() == "large")
    });
    preset().set_selected(large.unwrap());
    fixture.wait("the drafts", || saved("other") && saved("large"));
    assert!(fixture.is_open("Review plan"));
    fixture.leave();

    // The choice is gone on the host. Nothing takes its place by itself.
    fixture.set("profiles", r#"[{"name": "small", "hasYardPreset": true}]"#);
    fixture.refresh();
    open();
    assert_eq!(line().text(), "other");
    fixture.wait("no choice", || {
        fixture.shows("Choose…") && !fixture.is_open("Review plan")
    });
    preset().set_selected(1);
    fixture.wait("a choice", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.wait("the plan", || {
        fixture.shows("Create yard other on this computer?")
    });
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.dialogs() == 0);

    fixture.yards("yards", &["default", "other"]);
    fixture.refresh();
    fixture.wait("no drafts", || !saved("other") && !saved("create:"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn keys_and_network_say_what_the_host_knows_and_an_empty_network_has_no_page() {
    let fixture = Fixture::open(&["default"]);
    let quiet =
        r#"{"convergence": "converged", "links": [], "ports": [], "services": [], "unread": []}"#;
    fixture.set("network", quiet);
    fixture.set("sync", r#"{"credentials": {"state": "available", "records": 2, "conflicts": 1, "peers": [
        {"name": "harbor", "role": "active", "manualOnly": true, "trusted": true, "lastAttempt": 2, "lastSuccess": 2,
         "consecutiveFailures": 0, "nextRetry": 0, "failed": false}]}}"#);
    // Only how many there are is known.
    fixture.set(
        "credentials",
        r#"{"credentials": [], "self": null, "peers": []}"#,
    );
    fixture.select(0);
    fixture.refresh();
    let stack = fixture.stack();
    let page = |name: &str| stack.page(&stack.child_by_name(name).unwrap());
    stack.set_visible_child_name("Keys and secrets");
    fixture.wait("the keys", || {
        fixture.shows("example-build") && fixture.shows("harbor")
    });
    for text in [
        "Veranda talks to Subyard here directly.",
        "its key is not confirmed",
        "syncs only when asked",
        "2 secrets are stored on this host",
        "1 secret was changed on two hosts at once",
    ] {
        assert!(fixture.shows(text), "{text}");
    }
    assert!(page("Keys and secrets").needs_attention());
    assert!(!page("Network").is_visible());
    fixture.click("Sync now");
    fixture.wait("the plan", || fixture.dialogs() == 1);
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.dialogs() == 0);

    fixture.unset("network");
    fixture.refresh();
    fixture.wait("the page", || page("Network").is_visible());
    stack.set_visible_child_name("Network");
    fixture.wait("the ways", || fixture.shows("alpha ⇄ default"));
    assert!(fixture.shows("The network could not be compared"));
    assert!(fixture.shows("beta could not be read"));
    assert!(
        !fixture.shows("config.env"),
        "the reason of the host is its own text"
    );

    // Without anything to say the page is gone, and the Overview takes its place.
    fixture.set("network", quiet);
    fixture.refresh();
    fixture.wait("the Overview", || {
        !page("Network").is_visible() && stack.visible_child_name().as_deref() == Some("Overview")
    });

    // What Subyard does not offer keeps its place and says so.
    fixture.yards("yards", &["default", "other"]);
    fixture.set("sync", IN_ORDER);
    fixture.install("0.44.0 7 network-status-v1 host-list-v1 host-sync-history-v1");
    let missing = "This computer does not offer this.";
    for name in ["Repository", "Keys and secrets", "Network"] {
        fixture.wait(name, || page(name).is_visible() && fixture.connected());
        stack.set_visible_child_name(name);
        fixture.wait("the reason", || fixture.shows(missing));
        let look = fixture.button("Refresh from the Git server");
        assert!(look.is_none_or(|look| {
            !look.is_sensitive() && look.tooltip_text().as_deref() == Some(missing)
        }));
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_planning_can_be_cancelled_and_the_next_one_follows_at_once() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("hold-plan", "");
    fixture.set("requests", "");
    fixture.click("Stop…");
    fixture.wait("the planning", || {
        fixture.requested("operation.plan") == 1 && fixture.is_open("Cancel")
    });
    fixture.click("Cancel");
    // Nothing waits for the host.
    fixture.wait("the end", || fixture.button("Cancel").is_none());
    assert!(!fixture.shows("Not possible now"));
    fixture.unset("hold-plan");
    fixture.pump(Duration::from_millis(300));
    assert!(!fixture.reviewing(), "the late answer is dropped");
    fixture.plan("Stop…");
    assert_eq!(fixture.requested("operation.plan"), 2);
    assert_eq!(fixture.requested("operation.execute"), 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_late_press_sends_nothing_from_a_page_that_was_replaced() {
    let fixture = Fixture::open(&["default"]);
    let stack = fixture.stack();
    fixture.edit(PORT);
    fixture.find::<adw::EntryRow>().set_text("2300");
    let ready = || fixture.is_open("Review change");
    fixture.wait("the form", ready);
    fixture.set("hold-reads", "");
    fixture.set("hold-details", "");
    fixture.set("requests", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the read", || fixture.requested("owner.inventory") == 1);
    // The keyboard presses it now, and it answers a moment later.
    assert!(ready());
    fixture.button("Review change").unwrap().emit_activate();
    fixture.unset("hold-reads");
    fixture.wait("the reason", || {
        fixture.shows("The host is being read. Ask again in a moment.")
    });
    assert!(!ready() && fixture.connected());
    fixture.unset("hold-details");
    fixture.wait("the form", ready);
    assert_eq!(fixture.requested("operation.plan"), 0);
    fixture.click("Review change");
    fixture.wait("the plan", || fixture.button("Save change").is_some());
    fixture.click("Discard");
    fixture.wait("the discard", || fixture.button("Discard").is_none());

    // A failed read says so until it is asked again, and not of what comes after it.
    stack.set_visible_child_name("Overview");
    fixture.set("wrong-yard", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    let failed = || fixture.shows("does not understand the answer of Subyard");
    fixture.wait("the failure", failed);
    fixture.unset("wrong-yard");
    fixture.set("hold-details", "");
    fixture.set("requests", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the next question", || {
        fixture.requested("settings.list") == 1
    });
    fixture.wait("the checks", || fixture.shows("Settings: being checked"));
    assert!(!failed());
    fixture.unset("hold-details");
    fixture.wait("the answers", || !fixture.shows("being checked"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn storage_that_fails_closes_the_editors_and_gives_every_refused_press_its_reason() {
    let fixture = Fixture::open(&["default"]);
    // Another program updated Subyard, so that this plan is refused.
    fixture.set("release", "2");
    fixture.click("Stop…");
    fixture.wait("the refusal", || fixture.is_open("Review again"));
    fixture.wait("the next session", || fixture.is_open("Stop…"));
    fixture.edit(PORT);
    let draft: adw::EntryRow = fixture.find();
    draft.set_text("2300");
    let file = fixture.root.join("state/desktop.json");
    fixture.wait("the draft", || fixture.stored("desktop").contains("2300"));
    // A banner that does not apply is not there for a screen reader either.
    let banners = || {
        let widgets = fixture.widgets().into_iter();
        widgets.filter(|widget| widget.is::<adw::Banner>()).count()
    };
    assert_eq!(banners(), 0);
    // Another program writes there.
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text} ")).unwrap();
    draft.set_text("2301");
    fixture.wait("the closed editor", || !draft.is_sensitive());
    assert!(!fixture.button("Review change").unwrap().is_sensitive());
    assert_eq!(banners(), 1);
    let reason = "Veranda cannot save on this computer";
    let told = || {
        let text = fixture.text();
        text.lines().filter(|line| line.contains(reason)).count()
    };
    fixture.leave();
    let before = told();
    fixture.set("requests", "");
    fixture.click("Review again");
    fixture.wait("the reason", || told() > before);
    assert_eq!(fixture.requested("operation.plan"), 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn review_again_asks_for_the_same_yard_at_the_press_and_never_later() {
    let fixture = Fixture::open(&["default"]);
    let show = |name: &str, id: char| {
        fixture.yards_with("yards", &[("default", yard_id('d')), (name, yard_id(id))]);
        fixture.refresh();
    };
    let expire = || {
        fixture.set("plan-seconds", "1");
        fixture.click("Stop…");
        fixture.wait("the end", || fixture.button("Review again").is_some());
        fixture.unset("plan-seconds");
        fixture.set("requests", "");
    };
    let unasked = || {
        fixture.pump(Duration::from_millis(400));
        assert_eq!(fixture.requested("operation.plan"), 0);
        assert!(!fixture.reviewing());
    };
    show("work", 'a');
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    expire();

    // It has another name now: the same yard is asked about.
    show("lab", 'a');
    fixture.click("Review again");
    fixture.wait("the plan for the same yard", || {
        fixture.reviewing() && fixture.shows("Stop yard lab on this computer?")
    });
    fixture.discard();
    // Another yard has its name now: nothing is asked for that one.
    expire();
    show("lab", 'b');
    fixture.set("requests", "");
    fixture.click("Review again");
    fixture.wait("the reason", || fixture.shows("Nothing was asked for it"));
    unasked();
    // Closing a plan whose time is over ends it.
    fixture.click("Discard");
    fixture.wait("the end", || fixture.button("Review again").is_none());

    // Its own server is just being read.
    fixture.select(1);
    fixture.wait("the yard", || fixture.page() == "This computer / default");
    expire();
    fixture.set("hold-reads", "");
    fixture.set("change", "");
    fixture.wait("the change", || !fixture.connected());
    fixture.click("Review again");
    fixture.wait("the reason", || {
        fixture.shows("The host is being read. Ask again in a moment.")
    });
    fixture.unset("hold-reads");
    fixture.wait("the read", || fixture.connected());
    unasked();

    // Another server is open: this one is opened, and the user asks again after its read.
    fixture.click("Discard");
    fixture.wait("the page", || fixture.button("Review again").is_none());
    fixture.connect();
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    expire();
    fixture.select(3);
    fixture.wait("the remote owner", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    // Nothing leads away from a server that is being connected.
    fixture.click("Connect a server");
    let again = fixture.button("Review again").unwrap();
    assert!(!again.is_sensitive());
    again.emit_clicked();
    unasked();
    assert!(fixture.shows("Finish or cancel that first."));
    fixture.click("Cancel");
    fixture.click("Review again");
    fixture.wait("the server", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    fixture.wait("the reason", || {
        fixture.shows("Opened. Ask again when it is read.")
    });
    unasked();
    fixture.click("Review again");
    fixture.wait("the plan", || fixture.reviewing());
    assert_eq!(fixture.requested("operation.plan"), 1);
    fixture.discard();

    // Its server does not answer: that is said, and nothing is asked for later.
    fixture.select(3);
    fixture.wait("the remote owner", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    fixture.plan("Stop default");
    fixture.set("ssh-failure", "Connection refused\n");
    fixture.wait("the lost session", || fixture.shows("lost or renewed"));
    fixture.wait("the failure", || {
        fixture
            .button("Review again")
            .is_some_and(|again| again.is_sensitive())
            && !fixture.connected()
    });
    fixture.set("requests", "");
    // During an attempt to reconnect it says that the server is being read.
    let end = Instant::now() + Duration::from_secs(8);
    while !fixture.shows("does not answer now, so nothing was asked") {
        assert!(Instant::now() < end, "{}", fixture.text());
        fixture.click("Review again");
        fixture.pump(Duration::from_millis(100));
    }
    unasked();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_without_anything_to_weigh_shows_no_warning_and_keeps_the_focus() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("silent", "");
    fixture.plan("Stop…");
    assert!(!fixture.shows("Can be undone") && !fixture.shows("does not say whether"));
    fixture.wait("the focus on the plan", || {
        fixture.focus().as_ref() == Some(fixture.row("Changes").upcast_ref())
    });
    fixture.discard();
    // The next one has it again.
    fixture.unset("silent");
    fixture.plan("Stop…");
    fixture.wait("the focus on the plan", || {
        fixture.focus().as_ref() == Some(fixture.row("Can be undone").upcast_ref())
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_confirmed_plan_that_was_not_started_stays_under_review_when_its_dialog_is_gone() {
    let fixture = Fixture::open(&["default"]);
    let settings = gtk::Settings::default().unwrap();
    settings.set_gtk_enable_animations(true);
    // The first choice makes the directory of the saved state.
    fixture.select(0);
    fixture.wait("the host", || fixture.page() == "This computer");
    fixture.select(1);
    let lock = fixture.root.join("state/connections.lock");
    fixture.wait("the saved choice", || {
        fixture.page() == "This computer / default" && lock.exists() && fixture.connected()
    });
    fixture.pump(Duration::from_millis(200));
    // As a sheet in a narrow window it leaves in another way than as a dialog.
    for width in [1000, 420] {
        fixture.window().set_default_size(width, 640);
        fixture.pump(Duration::from_millis(400));
        fixture.plan("Stop…");
        fixture.pump(Duration::from_millis(400));
        fixture.set("requests", "");
        // Another program saves in this moment, which refuses at once.
        let held = fs::File::open(&lock).unwrap();
        held.lock().unwrap();
        fixture.click("Stop yard");
        fixture.wait("the refusal", || fixture.shows("Nothing was started"));
        fixture.pump(Duration::from_millis(800));
        assert!(!fixture.reviewing(), "the dialog is gone");
        assert!(fixture.shows("Nothing was started"));
        drop(held);
        fixture.click("Review");
        fixture.wait("the same plan", || {
            fixture
                .button("Stop yard")
                .is_some_and(|stop| stop.is_sensitive())
        });
        for method in ["operation.discard", "operation.plan", "operation.execute"] {
            assert_eq!(fixture.requested(method), 0, "{method}");
        }
        // The user closes it: that discards the plan.
        fixture.pump(Duration::from_millis(400));
        fixture.find::<adw::Dialog>().close();
        fixture.wait("the discard", || {
            fixture.requested("operation.discard") == 1 && fixture.button("Review").is_none()
        });
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_unknown_outcome_is_looked_up_where_it_belongs() {
    let fixture = Fixture::open(&["default"]);
    let unknown = |said: &str| {
        fixture.set("crash", "");
        fixture.wait(said, || fixture.shows(said));
        fixture.unset("crash");
    };
    fixture.execute();
    unknown("Outcome unknown: Stop yard default on this computer");
    fixture.wait("the reconnected owner", || fixture.connected());
    fixture.connect();
    // Another operation runs on the other host: its outcome is awaited, not unknown.
    fixture.plan("Stop default");
    fixture.click("Stop yard");
    fixture.wait("a running operation", || {
        fixture
            .button("Cancel")
            .is_some_and(|cancel| cancel.is_sensitive())
    });

    // While a server is being connected nothing leads away from that.
    fixture.click("Connect a server");
    fixture.click("Details of unknown outcomes");
    fixture.wait("the details", || {
        fixture.shows("does not know whether the host accepted the plan")
    });
    fixture.set("requests", "");
    let buttons = fixture.widgets().into_iter().filter_map(|widget| {
        let button = widget.downcast::<gtk::Button>().ok()?;
        (button.label().as_deref() == Some("Refresh state")).then_some(button)
    });
    let buttons: Vec<_> = buttons.collect();
    assert_eq!(buttons.len(), 2);
    for button in buttons {
        assert!(!button.is_sensitive());
        button.emit_clicked();
    }
    fixture.pump(Duration::from_millis(200));
    assert_eq!(fixture.requested("owner.inventory"), 0);
    fixture.find::<adw::Dialog>().close();
    fixture.pump(Duration::from_millis(400));
    fixture.click("Cancel");
    fixture.wait("the page", || fixture.page() == "user@owner.test");

    fixture.click("Refresh state");
    fixture.wait("the host of the unknown outcome", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });

    // Only the outcome on a removed server is left: the reason stands in place of the refresh.
    unknown("Outcome unknown of 2 operations");
    fixture.click("Details of unknown outcomes");
    fixture.click("Dismiss");
    fixture.wait("one outcome", || {
        fixture.shows("Outcome unknown: Stop yard default on user@owner.test")
    });
    fixture.find::<adw::Dialog>().close();
    fixture.pump(Duration::from_millis(400));
    fixture.select(2);
    fixture.wait("the remote owner", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    fixture.act("remove");
    fixture.click("Remove server");
    fixture.wait("the reason", || {
        fixture.page() == "This computer / default"
            && fixture.shows("its state cannot be read from here any more")
    });
    assert!(!fixture.button("Refresh state").unwrap().is_sensitive());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_ends_with_its_time_and_can_be_asked_for_again() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("plan-seconds", "2");
    fixture.plan("Stop…");
    assert!(fixture.button("Stop yard").unwrap().is_sensitive());
    fixture.unset("plan-seconds");
    fixture.wait("the end", || fixture.button("Review again").is_some());
    assert!(!fixture.reviewing() && fixture.shows("no longer valid"));
    fixture.click("Review again");
    fixture.wait("another plan", || {
        fixture
            .button("Stop yard")
            .is_some_and(|stop| stop.is_sensitive())
    });
    // The host asks for a deliberate decision: the focus is on the safe button.
    fixture.discard();
    fixture.set("deliberate", "");
    fixture.plan("Stop…");
    let focus = fixture.focus().and_downcast::<gtk::Button>().unwrap();
    assert_eq!(focus.label().as_deref(), Some("_Discard"));
    assert!(fixture
        .button("Stop yard")
        .unwrap()
        .has_css_class("destructive-action"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn closing_during_an_operation_asks_and_records_the_real_outcome() {
    const QUESTION: &str = "An operation is still running";
    let fixture = Fixture::open(&["default"]);
    fixture.execute();
    fixture.window().close();
    fixture.wait("the question", || fixture.shows(QUESTION));
    fixture.click("Keep window open");
    fixture.wait("the window", || !fixture.shows(QUESTION));
    assert!(fixture.button("Cancel").unwrap().is_sensitive());

    // An outcome that arrives first withdraws the question and stays readable.
    fixture.window().close();
    fixture.wait("the question", || fixture.shows(QUESTION));
    fixture.set("finish", "");
    fixture.wait("the outcome", || {
        !fixture.shows(QUESTION) && fixture.shows(DONE)
    });
    fixture.unset("finish");
    fixture.starts_again();
    fixture.wait("the running yard", || fixture.is_open("Stop…"));

    fixture.execute();
    fixture.window().close();
    fixture.click("Cancel operation and close");
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
    assert!(fixture.root.join("unwound").exists());
    let state = fixture.stored("desktop");
    assert!(
        state.contains("cancelled") && !state.contains("unknown"),
        "{state}"
    );
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn unknown_outcomes_wait_for_dismissal_and_a_removed_remote_is_forgotten() {
    let fixture = Fixture::open(&["default"]);
    fixture.execute();
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.wait("the reconnected owner", || {
        fixture.connected()
            && fixture
                .button("Stop…")
                .is_some_and(|stop| stop.is_sensitive())
    });
    fixture.plan("Stop…");
    assert!(fixture.shows("Outcome unknown: Stop yard default on this computer"));
    fixture.discard();
    fixture.click("Refresh state");
    fixture.wait("the state of now", || fixture.connected());
    assert!(fixture.shows("Outcome unknown"), "only the user ends it");
    fixture.click("Details of unknown outcomes");
    fixture.click("Dismiss");
    fixture.wait("the dismissal", || !fixture.shows("Outcome unknown"));
    fixture.wait("the keyboard back on the page", || {
        fixture
            .focus()
            .is_some_and(|focus| focus.widget_name() == "Refresh")
    });
    fixture.wait("the saved dismissal", || {
        !fixture.stored("desktop").contains("unknown")
    });

    fixture.connect();
    // F6 leaves the navigator for the control last used in the page, and a reply that
    // arrives afterwards does not move the focus.
    let used = fixture.button("Stop default").unwrap();
    assert!(used.grab_focus());
    fixture.set("hold-reads", "");
    fixture.click("Refresh");
    fixture.wait("a pending read", || !fixture.connected());
    assert!(fixture.navigation().selected_row().unwrap().grab_focus());
    fixture.press("F6");
    assert_eq!(fixture.focus().as_ref(), Some(used.upcast_ref()));
    fixture.unset("hold-reads");
    fixture.wait("the late reply", || fixture.connected());
    assert_eq!(fixture.focus().as_ref(), Some(used.upcast_ref()));
    // A removal waits behind a blocked read; no other trust request may replace it.
    fixture.set("hold-reads", "");
    fixture.click("Refresh");
    fixture.pump(Duration::from_millis(100));
    fixture.act("remove");
    let add = fixture.button("Connect a server").unwrap();
    assert!(!add.is_sensitive());
    add.emit_clicked();
    assert!(!fixture.is_open("Continue"));
    fixture.unset("hold-reads");
    fixture.wait("the question", || fixture.shows("Remove user@owner.test?"));
    fixture.click("Keep server");
    let asked = || fixture.shows("Remove user@owner.test?");
    fixture.wait("the kept connection", || add.is_sensitive() && !asked());
    fixture.set(
        "ssh-failure",
        "private-marker\nHost key verification failed.\n",
    );
    fixture.wait("the reason and the next action", || {
        fixture.shows("The key of user@owner.test changed") && fixture.is_open("Review new key…")
    });
    fixture.find::<adw::ExpanderRow>().set_expanded(true);
    fixture.show_advanced();
    fixture.wait("the code", || fixture.shows("ssh_host_key_changed"));
    fixture.show_advanced();
    fixture.wait("the plain text", || !fixture.shows("ssh_host_key_changed"));
    assert!(!fixture.shows("private-marker"));
    // Another machine may answer there, so nothing known of the old one is shown.
    assert_eq!(fixture.rows().len(), 3);
    assert!(!fixture.shows("Yards as last seen"));
    fixture.act("remove");
    fixture.wait("the question", || fixture.shows("Remove user@owner.test?"));
    assert!(fixture.shows("Nothing changes on the server."));
    fixture.click("Keep server");
    fixture.wait("the kept connection", || {
        let add = fixture.button("Connect a server");
        add.is_some_and(|add| add.is_sensitive()) && !asked()
    });
    assert!(fixture.stored("connections").contains("owner.test"));
    fixture.act("remove");
    fixture.click("Remove server");
    fixture.wait("the local owner", || {
        !fixture.shows("owner.test") && fixture.page() == "This computer / default"
    });
    assert!(!fixture.stored("connections").contains("owner.test"));
    // The crashed owner runs nothing any more, so closing does not ask.
    fixture.window().close();
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_server_is_connected_in_steps_and_its_key_is_read_before_anything_is_pressed() {
    let fixture = Fixture::open(&["default"]);
    fixture.click("Connect a server");
    fixture.find::<adw::EntryRow>().set_text("not an address");
    fixture.click("Continue");
    fixture.wait("the reason", || {
        fixture.shows("This is not the address of a server") && fixture.is_open("Try again")
    });
    assert!(!fixture.shows("Error code"));
    fixture.show_advanced();
    fixture.wait("the code", || {
        fixture.shows("Error code: invalid_destination")
    });
    fixture.find::<adw::EntryRow>().set_text("user@owner.test");
    fixture.click("Try again");
    fixture.wait("the review", || fixture.is_open("Accept and connect"));
    assert!(!fixture.shows("Error code"));
    fixture.show_advanced();
    assert!(fixture.shows("This is the first connection to user@owner.test."));
    let focus = fixture.focus().and_downcast::<gtk::Label>();
    assert!(focus.is_some_and(|print| print.text().starts_with("SHA256:")));
    assert!(!fixture.is_open("Continue"));
    fixture.click("Accept and connect");
    fixture.wait("what was found", || {
        fixture.shows("Found 1 yard") && fixture.shows("Subyard works with this Veranda")
    });

    // The page is about this server until something is opened, from here or from the list.
    fixture.select(0);
    fixture.wait("the other host", || fixture.page() == "This computer");
    fixture.select(2);
    fixture.wait("the server", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    // A saved server is reviewed at its own address, so its key comes at once.
    fixture.act("review-key");
    fixture.wait("the review", || {
        fixture.shows("is the one you confirmed before") && fixture.is_open("Connect")
    });
    fixture.click("Connect");
    fixture.wait("its page", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_that_fails_says_why_in_place_of_its_sections_and_an_open_yard_stays() {
    let fixture = Fixture::open(&["default"]);
    let reads = "What has to be corrected";
    fixture.set("unloaded", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the banner", || {
        fixture.shows(
            "The settings of yards lab, research and work do not load. This is what was last seen.",
        )
    });
    assert!(!fixture.is_open("Stop…") && !fixture.shows(reads));
    fixture.select(0);
    fixture.wait("the page", || {
        fixture.shows(reads)
            && fixture
                .shows("The value of “Host port for SSH connections to the yard” is not valid.")
    });
    assert!(fixture.shows("Its block storage has no size."));
    let sections = || fixture.shows("Checks");
    assert!(!sections() && fixture.shows("Details for support"));
    // No command of the host is an answer for the user.
    assert!(!fixture.shows("config validate"));

    // The yard as it was seen can be opened from here.
    fixture.wait("the end of the read", || fixture.is_open("Try again"));
    ActionRowExt::activate(&fixture.row("default"));
    assert_eq!(fixture.page(), "This computer / default");
    fixture.select(0);
    fixture.wait("the end of the read", || fixture.is_open("Try again"));
    fixture.unset("unloaded");
    fixture.click("Try again");
    fixture.wait("the sections", || {
        fixture.connected() && sections() && !fixture.shows(reads)
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn saved_servers_are_read_in_the_background_and_what_is_open_stays() {
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    // The local host is not open now. What happens there is read all the same.
    fixture.yards("yards", &["default", "lab"]);
    fixture.set("change", "");
    let named = |name: &str| {
        let rows = fixture.rows();
        rows.iter().any(|row| row.widget_name() == name)
    };
    fixture.wait("the new yard", || named("This computer / lab"));
    assert_eq!(fixture.page(), "user@owner.test");
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    let saved = || fixture.stored("navigation").contains("default");
    fixture.wait("the saved choice", saved);

    fixture.reopen();
    fixture.wait("the server", || named("user@owner.test / default"));
    assert_eq!(fixture.page(), "This computer / default");
    // Its connection is closed again, so nothing is lost when the server goes away.
    fixture.set("ssh-failure", "Connection refused\n");
    fixture.pump(Duration::from_millis(500));
    assert!(fixture.state(3).starts_with("Seen "));

    // A server that does not answer is asked once and says so in its row.
    fixture.set("ssh-starts", "");
    fixture.reopen();
    fixture.wait("the end of the attempt", || {
        fixture.state(3).starts_with("Can’t be reached")
    });
    fixture.pump(Duration::from_millis(500));
    let starts = fs::read_to_string(fixture.root.join("ssh-starts")).unwrap();
    assert_eq!(starts.lines().count(), 1);
    assert_eq!(fixture.page(), "This computer / default");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn all_hosts_are_on_one_page_and_the_last_object_waits_behind_it() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.connect();
    fixture.select(2);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / work" && fixture.is_open("Stop…")
    });
    fixture.select(-1);
    fixture.wait("the page", || {
        fixture.shows("2 hosts · 3 yards · 3 running")
    });
    assert_eq!(fixture.page(), "Hosts and yards");
    // It leads to objects and does nothing with them.
    assert!(!fixture.is_open("Stop…") && !fixture.shows("Checks"));
    assert!(fixture.button("More actions").is_none());

    // It follows what happens, and Refresh reads every host.
    fixture.yards("yards", &["default", "work", "lab"]);
    fixture.set("change", "");
    fixture.wait("the new yard", || fixture.shows("2 hosts · 4 yards"));
    fixture.set("requests", "");
    fixture.yards("remote-yards", &["default", "docs"]);
    fixture.click("Refresh");
    fixture.wait("the yard of the server", || {
        fixture.shows("2 hosts · 5 yards")
    });
    assert_eq!(fixture.page(), "Hosts and yards");
    assert_eq!(
        fixture.requested("yard.status"),
        0,
        "nobody looks at details"
    );

    // The last object is opened again although its row was the selected one.
    ActionRowExt::activate(&fixture.row("lab"));
    fixture.wait("the yard", || {
        fixture.page() == "This computer / lab" && fixture.is_open("Stop…")
    });
    fixture.select(-1);
    fixture.click("Connect a server");
    fixture.click("Cancel");
    fixture.wait("the page", || fixture.shows("2 hosts · 5 yards"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_search_opens_places_and_starts_nothing() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.set("requests", "");
    let search = |query: &str| {
        fixture.click("Search");
        fixture.wait("the hosts", || fixture.shows("Go to"));
        let entries = fixture.widgets().into_iter();
        let mut entries = entries.filter_map(|widget| widget.downcast::<gtk::SearchEntry>().ok());
        let entry = entries
            .find(|entry| entry.placeholder_text().as_deref() == Some("Hosts, yards, settings…"));
        let entry = entry.unwrap();
        fixture.wait("the focus", || {
            fixture
                .focus()
                .is_some_and(|focus| focus.is_ancestor(&entry))
        });
        entry.set_text(query);
        entry
    };
    let entry = search("nothing like it");
    fixture.wait("the empty list", || fixture.shows("Nothing matches."));
    entry.emit_activate();
    entry.set_text("work");
    entry.emit_activate();
    fixture.wait("the yard", || {
        fixture.page() == "This computer / work" && fixture.dialogs() == 0
    });
    search("keys and").emit_activate();
    fixture.wait("the section", || {
        fixture.page() == "This computer"
            && fixture.stack().visible_child_name().as_deref() == Some("Keys and secrets")
    });
    fixture.select(1);
    fixture.wait("the settings", || {
        fixture.connected() && fixture.shows("Environments: ")
    });
    // The settings can still be on their way when the search is opened.
    let entry = search("ssh_port");
    fixture.wait("the result", || fixture.shows(PORT));
    entry.emit_activate();
    fixture.wait("the setting", || {
        fixture.shows("Where the value comes from")
    });
    assert_eq!(fixture.requested("operation.plan"), 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn chosen_colours_are_kept() {
    let fixture = Fixture::open(&["default"]);
    let scheme = || adw::StyleManager::default().color_scheme();
    let choose = |name: &str| {
        let action = WidgetExt::activate_action(
            &fixture.window(),
            "window.appearance",
            Some(&name.to_variant()),
        );
        assert!(action.is_ok());
    };
    choose("dark");
    assert_eq!(scheme(), adw::ColorScheme::ForceDark);
    fixture.wait("the saved choice", || {
        fixture.stored("desktop").contains("dark")
    });
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::Default);
    fixture.reopen();
    assert_eq!(scheme(), adw::ColorScheme::ForceDark);
    choose("system");
    assert_eq!(scheme(), adw::ColorScheme::Default);
    // An earlier Veranda does not know the field.
    fixture.wait("the default", || {
        !fixture.stored("desktop").contains("appearance")
    });
}

/// `Fixture::wait` reads every text of what it waited for, here and in all the other checks.
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn raw_names_and_codes_stand_beside_the_words_only_with_advanced_details() {
    for raw_text in [
        "SSH_PORT · takes effect with the next action of Subyard",
        "Run yard init first",
        "Error code: owner_inventory_failed",
        "1111111111111111111111111111111111111111",
        "atlas (local-owner)",
    ] {
        assert!(detector::raw(raw_text, &[]).is_some(), "{raw_text}");
    }
    let fixture = Fixture::open(&["default"]);
    fixture.yards_with("yards", &[("default", yard_id('d'))]);
    fixture.set("profiles", PRESETS);
    fixture.set("sync", IN_ORDER);
    fixture.environments();
    // What each page and dialog adds. The words stay as they are.
    let look = |what: &str, open: &dyn Fn(), close: &dyn Fn(), adds: &[&str]| {
        open();
        fixture.wait(what, || true);
        let plain = fixture.said();
        for text in adds {
            assert!(
                !plain.iter().any(|said| said.contains(text)),
                "{what}: {text}"
            );
        }
        close();
        fixture.show_advanced();
        open();
        let all = || fixture.said().join("\n");
        fixture.wait(what, || adds.iter().all(|text| all().contains(text)));
        close();
        fixture.show_advanced();
    };
    let section = |name: &'static str| {
        let fixture = &fixture;
        move || {
            fixture.stack().set_visible_child_name(name);
            fixture.pump(Duration::from_millis(300));
        }
    };
    let stay = || {};
    look(
        "the overview",
        &section("Overview"),
        &stay,
        &["core-stopped", "Yard ID", "Copy shell command"],
    );
    look(
        "a setting",
        &|| fixture.edit(PORT),
        &|| fixture.leave(),
        &["SSH_PORT", "default (shipped)"],
    );
    look(
        "the settings",
        &section("Settings"),
        &stay,
        &["SSH_PORT · "],
    );
    section("Overview")();
    look(
        "a plan",
        &|| {
            fixture.plan("Stop…");
            fixture.pump(Duration::from_millis(400));
        },
        &|| fixture.discard(),
        &[
            "config.write",
            "save yard profile selection",
            "local-owner",
            "aaaaaaaaaaaaaaaa",
        ],
    );
    // A text that Veranda does not know is marked, and a refused plan says what is missing.
    fixture.set("new-text", "");
    fixture.plan("Stop…");
    fixture.wait("the marked text", || {
        fixture.shows("Subyard says: “write HOST_LINKS, then run yard keys sync”")
    });
    fixture.discard();
    fixture.unset("new-text");
    fixture.set("refuse", "");
    fixture.click("Stop…");
    fixture.wait("the refusal", || fixture.is_open("Details"));
    fixture.fits_folded("a refused plan");
    look(
        "the refusal",
        &|| {
            fixture.click("Details");
            fixture.wait("the missing function", || {
                fixture.shows("Veranda cannot do this yet")
                    && fixture.shows("This needs administrator rights on the host, and it did not get them.")
                    && fixture.shows("What helps, as Subyard says: “run yard init in an operator terminal on this host”")
            });
        },
        &|| fixture.leave(),
        &["Error code"],
    );
    fixture.unset("refuse");
    fixture.click("Dismiss");
    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    look("the host", &section("Overview"), &stay, &["Host ID"]);
    look(
        "the repository",
        &section("Repository"),
        &stay,
        &["YARD_IMAGE", "example-build · outgoing"],
    );
    section("Overview")();
    fixture.set("unloaded", "");
    fixture.click("Refresh");
    fixture.wait("the failure", || {
        fixture.state(0) == "Settings do not load" && fixture.is_open("Refresh")
    });
    look("a failure", &stay, &stay, &["owner_inventory_failed"]);
    fixture.unset("unloaded");

    // The choice is kept.
    fixture.show_advanced();
    fixture.wait("the saved choice", || {
        fixture.stored("desktop").contains("\"advanced\":true")
    });
    fixture.reopen();
    let id = || fixture.said().iter().any(|text| text == "Host ID");
    fixture.wait("the identifier", id);
    fixture.show_advanced();
    fixture.wait("the default", || {
        !id() && !fixture.stored("desktop").contains("advanced")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_folded_window_keeps_the_object_and_the_keyboard_stays_on_the_page() {
    let fixture = Fixture::open(&["default", "work"]);
    // The arrow keys work from the start.
    assert_eq!(
        fixture.focus().unwrap().widget_name(),
        "This computer / default"
    );
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    let window = fixture.window();
    let split = fixture.find::<adw::NavigationSplitView>();
    let width = |width| {
        window.set_default_size(width, 640);
        fixture.wait("the width", || split.is_collapsed() == (width < 640));
        fixture.pump(Duration::from_millis(300));
    };
    // Folding shows the open yard, and the way back leads to its row.
    width(420);
    assert!(split.shows_content());
    assert_eq!(fixture.page(), "This computer / work");
    split.set_show_content(false);
    fixture.wait("the focus on the row", || {
        let row = split.sidebar().and_then(|_| fixture.focus());
        row.is_some_and(|row| row.widget_name() == "This computer / work")
    });
    // The focus alone opens nothing; Enter opens the row that has it.
    let host = fixture.navigation().row_at_index(1).unwrap();
    host.grab_focus();
    fixture.pump(Duration::from_millis(100));
    assert!(!split.shows_content());
    assert_eq!(fixture.navigation().selected_row().unwrap().index(), 3);
    host.activate();
    fixture.wait("the host", || {
        split.shows_content() && fixture.page() == "This computer"
    });
    width(1000);
    assert_eq!(fixture.page(), "This computer");
    assert_eq!(fixture.navigation().selected_row().as_ref(), Some(&host));

    // Tab leaves the list at once, in both directions, and opens nothing on its way.
    let list = fixture.navigation();
    let mut places = vec![];
    for key in ["Tab", "<Shift>Tab"] {
        host.grab_focus();
        fixture.press_in(list.upcast_ref(), key);
        let focus = fixture.focus().expect("the focus is somewhere");
        assert!(!focus.is_ancestor(&list), "{key}: {}", focus.widget_name());
        places.push(focus);
        fixture.pump(Duration::from_millis(100));
        assert_eq!(fixture.page(), "This computer");
        assert_eq!(list.selected_row().as_ref(), Some(&host));
    }
    assert_ne!(places[0], places[1]);
    // The way back selects the row of the open object once more, which leaves its section open.
    fixture.press("<Alt>2");
    let section = || fixture.stack().visible_child_name();
    assert_eq!(section().as_deref(), Some("Settings"));
    list.emit_by_name::<()>("row-selected", &[&host]);
    fixture.pump(Duration::from_millis(100));
    assert_eq!(section().as_deref(), Some("Settings"));
    fixture.press("<Alt>1");

    // The yards fold away with a key and their selection goes nowhere.
    let fold = |key| {
        let controllers = fixture.navigation().observe_controllers();
        let keys = (0..controllers.n_items()).find_map(|index| {
            let keys = controllers.item(index)?;
            let keys = keys.downcast::<gtk::EventControllerKey>().ok()?;
            Some(keys)
        });
        host.grab_focus();
        let none = gtk::gdk::ModifierType::empty();
        assert!(keys
            .unwrap()
            .emit_by_name::<bool>("key-pressed", &[&key, &0u32, &none]));
    };
    let (left, right) = (
        gtk::gdk::ffi::GDK_KEY_Left as u32,
        gtk::gdk::ffi::GDK_KEY_Right as u32,
    );
    fold(left);
    assert_eq!(fixture.rows().len(), 1);
    fold(left);
    assert_eq!(fixture.rows().len(), 1);
    fold(right);
    assert_eq!(fixture.rows().len(), 3);
    assert_eq!(fixture.focus().as_ref(), Some(host.upcast_ref()));

    // The yard stopped meanwhile: its Stop button is gone, and the focus stays near it.
    fixture.wait("the actions", || fixture.connected());
    fixture.button("Stop work").unwrap().grab_focus();
    let stopped = r#"{"state": "Stopped"}"#.to_owned();
    fixture.yards_with("yards", &[("default", "{}".into()), ("work", stopped)]);
    fixture.refresh();
    fixture.wait("the other action", || {
        fixture.button("Start work").is_some()
    });
    let focus = fixture.focus().expect("the focus is not lost");
    let near = focus.ancestor(adw::ActionRow::static_type());
    let near = near.and_downcast::<adw::ActionRow>().unwrap();
    assert_eq!(near.title(), "work");

    // A section that the next object does not have leads to its Overview.
    let stack = fixture.stack();
    stack.set_visible_child_name("Repository");
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default"
            && stack.visible_child_name().as_deref() == Some("Overview")
    });
    fixture.wait("the saved section", || {
        fixture.stored("navigation").contains("Overview")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn text_of_a_host_is_never_markup() {
    const STATE: &str = "<a href='https://example.test'>on</a> &amp;";
    let fixture = Fixture::open(&["default"]);
    let state = format!(r#"{{"state": "{STATE}"}}"#);
    fixture.yards_with("yards", &[("default", state)]);
    fixture.refresh();
    let literal = |text: &str| {
        let labels = fixture.labels();
        let mut found = labels.iter().filter(|label| label.text().contains(text));
        assert!(found.clone().count() > 0, "{text}: {}", fixture.text());
        assert!(found.all(|label| label.label().contains(text) || !label.uses_markup()));
    };
    literal(STATE);
    fixture.fits("the page");
    fixture.select(0);
    fixture.wait("the host", || fixture.page() == "This computer");
    literal(STATE);
}

#[cfg(feature = "measurement")]
impl Fixture {
    /// Milliseconds of every measured latency of a kind, and how many are unknown.
    fn measured(&self, kind: &str) -> (Vec<u64>, u64) {
        self.probe.write(true);
        let trace: serde_json::Value =
            serde_json::from_slice(&fs::read(self.root.join("trace")).unwrap()).unwrap();
        self.unset("trace");
        let latencies = trace["latencies"].as_array().unwrap().iter();
        (
            latencies
                .filter(|latency| latency["kind"] == kind)
                .map(|latency| latency["micros"].as_u64().unwrap() / 1000)
                .collect(),
            trace["unknown"][kind].as_u64().unwrap(),
        )
    }
    fn inventories(&self) -> usize {
        let requests = fs::read_to_string(self.root.join("requests")).unwrap();
        requests
            .lines()
            .filter(|line| *line == "owner.inventory")
            .count()
    }
}

#[cfg(feature = "measurement")]
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_refresh_is_measured_to_its_own_answer() {
    let fixture = Fixture::open(&["default"]);
    fixture.refresh();
    let (first, unknown) = fixture.measured("local_request");
    assert_eq!((first.len(), unknown), (1, 0));

    // An event leads to a read of the client, to one of the window that this overtakes, and
    // to a second one. The user refreshes while that one waits for the owner.
    fixture.set("requests", "");
    fixture.set("hold-reads", "");
    fixture.set("change", "");
    for read in 1..3 {
        fixture.wait("the read", || fixture.inventories() == read);
        fixture.pump(Duration::from_millis(100));
        fixture.set("release-read", "");
    }
    fixture.wait("the automatic read", || fixture.inventories() == 3);
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("the pending read", || !fixture.connected());
    fixture.set("release-read", "");
    fixture.wait("the automatic answer", || fixture.connected());
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.inventories(), 4, "the owner has the refresh");
    assert_eq!(
        fixture.measured("local_request"),
        (first.clone(), 1),
        "it still waits"
    );
    fixture.unset("hold-reads");
    fixture.wait("its latency", || {
        fixture.measured("local_request").0.len() == 2
    });
    let (both, unknown) = fixture.measured("local_request");
    assert!(both[1] >= 300 && unknown == 0, "{both:?} {unknown}");
}

#[cfg(feature = "measurement")]
#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn nothing_is_measured_for_a_view_that_was_hidden_or_replaced() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.select(2);
    fixture.wait("a frame", || fixture.measured("selection").0.len() == 1);
    // Hidden in the same turn, before a frame showed the selection.
    fixture.select(1);
    fixture.click("Connect a server");
    fixture.click("Cancel");
    fixture.wait("the workspace", || {
        fixture.page() == "This computer / default"
    });
    fixture.pump(Duration::from_millis(300));
    let (selections, unknown) = fixture.measured("selection");
    assert_eq!((selections.len(), unknown), (1, 1));

    // After the refresh the selected yard is gone, so its page is not what comes to the screen.
    fixture.select(2);
    fixture.wait("the yard", || fixture.page() == "This computer / work");
    fixture.yards("yards", &["default"]);
    fixture.refresh();
    assert!(fixture.page() == "This computer" && fixture.shows("no longer here"));
    assert_eq!(fixture.measured("local_request"), (vec![], 1));
    fixture.select(1);
    fixture.refresh();
    let (requests, unknown) = fixture.measured("local_request");
    assert_eq!((requests.len(), unknown), (1, 1));
}

/// Two presets for a new yard.
const PRESETS: &str =
    r#"[{"name": "small", "hasYardPreset": true}, {"name": "large", "hasYardPreset": true}]"#;

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn every_page_and_dialog_fits_the_narrowest_window() {
    let fixture = Fixture::open(&["default", "a-yard-with-quite-a-long-name"]);
    let fits = |what: &str| fixture.fits_folded(what);
    let sections = |yard: bool, what: &str| {
        for section in subyard_veranda::sections::Section::of(yard, true) {
            fixture.stack().set_visible_child_name(section.title());
            fits(&format!("{what} {}", section.title()));
        }
        fixture.stack().set_visible_child_name("Overview");
    };
    fixture.set("profiles", PRESETS);
    fixture.set("sync", IN_ORDER);
    fixture.environments();
    sections(true, "the yard");
    fixture.edit(LINKS);
    fits("a setting");
    fixture.leave();
    fixture.stack().set_visible_child_name("Overview");
    fixture.plan("Stop…");
    fits("a plan");
    fixture.discard();
    fixture.execute();
    fits("a running operation");
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.wait("the owner", || {
        fixture.connected() && fixture.is_open("Stop…")
    });
    fits("an unknown outcome");
    fixture.click("Details of unknown outcomes");
    fixture.wait("the details", || fixture.button("Dismiss").is_some());
    fits("the unknown outcomes");
    fixture.click("Dismiss");
    fixture.wait("the dismissal", || !fixture.shows("Outcome unknown"));
    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    sections(false, "the host");
    ActionRowExt::activate(&fixture.row("Create yard…"));
    fixture.wait("the dialog", || fixture.shows("Yard name"));
    fits("a new yard");
    fixture.leave();
    fixture.set("sync", r#"{"registration": "not-configured", "git": null}"#);
    fixture.refresh();
    fixture.stack().set_visible_child_name("Repository");
    fixture.click("Connect a repository…");
    fixture.wait("the dialog", || fixture.shows("Git address"));
    fits("a repository");
    fixture.leave();
    fixture.click("Search");
    fixture.wait("the hosts", || fixture.shows("Go to"));
    fits("the search");
    fixture.leave();

    let server = "administrator@build-server-of-the-team.example";
    fixture.click("Connect a server");
    fits("the address");
    fixture.find::<adw::EntryRow>().set_text(server);
    fixture.click("Continue");
    fixture.wait("the key", || fixture.is_open("Accept and connect"));
    fits("the key");
    fixture.click("Accept and connect");
    fixture.wait("what was found", || fixture.shows("Found 1 yard"));
    fits("the connected server");
    fixture.click("Open server");
    fixture.wait("the server", || fixture.connected());
    sections(false, "the server");
    let all = |what: &str| {
        fixture.select(-1);
        fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
        fits(what);
    };
    all("all hosts");
    let state = || {
        let page = fixture.find::<adw::NavigationSplitView>().content();
        let texts = fixture.labels().into_iter().filter(|label| {
            let page = page.as_ref().unwrap();
            label.is_ancestor(page) && label.tooltip_text().is_some()
        });
        let texts = texts.map(|label| {
            assert_eq!(label.tooltip_text(), Some(label.text()));
            label.text().to_string()
        });
        texts.collect::<Vec<_>>()
    };
    assert!(state().contains(&server.to_owned()));
    for (file, text, what) in [
        ("unloaded", "", "Settings do not load"),
        (
            "ssh-failure",
            "Host key verification failed.\n",
            "Server key changed",
        ),
        ("ssh-failure", "Connection refused\n", "Can’t be reached"),
    ] {
        fixture.select(3);
        fixture.click("Refresh");
        fixture.wait("the server", || fixture.connected());
        fixture.select(4);
        fixture.wait("the yard", || {
            fixture.connected() && !fixture.shows("being checked")
        });
        fixture.set(file, text);
        fixture.click("Refresh");
        fixture.wait("the failure", || {
            fixture.state(3) == what && fixture.is_open("Refresh")
        });
        fits(&format!("a yard, {what}"));
        fixture.select(3);
        fixture.click("Refresh");
        fixture.wait("the failure", || {
            fixture.state(3) == what && fixture.is_open("Refresh")
        });
        fits(what);
        all(what);
        fixture.wait("the state in the list", || {
            state().contains(&what.to_owned())
        });
        fixture.unset(file);
    }
    // Filters come with more yards than fit on a page.
    let mut many = vec!["default".to_owned()];
    many.extend((10..24).map(|number| format!("yard-{number}")));
    fixture.yards(
        "yards",
        &many.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    fixture.click("Refresh");
    fixture.wait("the filters", || fixture.shows("With problems "));
    all("many yards");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_dialog_that_serves_every_host_never_mixes_what_was_written_for_them() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("profiles", PRESETS);
    fixture.set("sync", r#"{"registration": "not-configured", "git": null}"#);
    fixture.connect();
    let open = |row, page: &str| {
        fixture.select(row);
        fixture.wait(page, || fixture.page() == page && fixture.connected());
        fixture.wait("its details", || !fixture.shows("being checked"));
    };
    let here = || open(0, "This computer");
    let there = || open(2, "user@owner.test");
    let entry = || fixture.find::<adw::EntryRow>();

    // A new yard: its name and what it starts from. "large" and "small" follow another one.
    let create = || {
        ActionRowExt::activate(&fixture.row("Create yard…"));
        fixture.wait("the dialog", || fixture.shows("Yard name"));
    };
    let preset = || fixture.find::<adw::ComboRow>();
    let chosen = || {
        let item = preset().selected_item();
        item.and_downcast::<gtk::StringObject>().unwrap().string()
    };
    let offered = || preset().model().map_or(0, |model| model.n_items());
    // What one host offers is not shown for another one that did not answer yet.
    here();
    create();
    fixture.wait("the choice", || offered() > 2);
    fixture.leave();
    fixture.set("hold-profiles", "");
    fixture.select(2);
    fixture.wait("the server", || fixture.page() == "user@owner.test");
    create();
    fixture.pump(Duration::from_millis(300));
    assert_eq!(offered(), 0);
    fixture.leave();
    fixture.unset("hold-profiles");
    for (go, name, index) in [
        (&here as &dyn Fn(), "here", 1),
        (&there as &dyn Fn(), "there", 2),
    ] {
        go();
        create();
        fixture.wait("the choice", || offered() > 2);
        // The name is saved at once and writes the page again, before the choice is saved.
        preset().set_selected(index);
        entry().set_text(name);
        fixture.pump(Duration::from_millis(100));
        fixture.leave();
    }
    for (go, name, preset) in [
        (&here as &dyn Fn(), "here", "small"),
        (&there as &dyn Fn(), "there", "large"),
        (&here as &dyn Fn(), "here", "small"),
    ] {
        go();
        create();
        assert_eq!((entry().text().as_str(), chosen().as_str()), (name, preset));
        fixture.leave();
    }
    create();
    fixture.click("Review plan");
    fixture.wait("the plan", || {
        fixture.shows("Create yard here on this computer?")
    });
    // The plan of the host does not name it.
    let start = fixture.row("Starts from");
    assert_eq!(start.subtitle().as_deref(), Some("small"));
    fixture.discard();

    // The address of a repository.
    let repository = || {
        fixture.stack().set_visible_child_name("Repository");
        fixture.click("Connect a repository…");
        fixture.wait("the dialog", || fixture.shows("Git address"));
    };
    let addresses = ["git@git.example:here/a.git", "git@git.example:there/b.git"];
    here();
    repository();
    entry().set_text(addresses[0]);
    fixture.leave();
    there();
    repository();
    assert_eq!(entry().text(), "");
    entry().set_text(addresses[1]);
    fixture.leave();
    for (go, address) in [(&here as &dyn Fn(), addresses[0]), (&there, addresses[1])] {
        go();
        repository();
        assert_eq!(entry().text(), address);
        fixture.leave();
    }

    // A setting of two yards with the same name.
    let yards = [
        (1, "This computer / default", "2301"),
        (3, "user@owner.test / default", "2302"),
    ];
    for (row, page, port) in yards {
        open(row, page);
        fixture.edit(PORT);
        assert!(!entry().text().starts_with("230"));
        entry().set_text(port);
        fixture.leave();
    }
    for (row, page, port) in yards {
        open(row, page);
        fixture.edit(PORT);
        assert_eq!(entry().text(), port);
        fixture.leave();
    }

    // The address of a server: a repair has its own one, and a new one starts empty.
    fixture.act("review-key");
    fixture.wait("the address", || fixture.shows("Server address"));
    assert_eq!(entry().text(), "user@owner.test");
    fixture.click("Cancel");
    fixture.wait("the server", || !fixture.shows("Server address"));
    fixture.click("Connect a server");
    assert_eq!(entry().text(), "");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_cancelled_connection_leads_back_to_where_it_was_opened() {
    let fixture = Fixture::open(&["default"]);
    let window = fixture.window();
    let split = fixture.find::<adw::NavigationSplitView>();
    let cancel = || {
        fixture.wait("the page", || fixture.shows("Server address"));
        fixture.pump(Duration::from_millis(400));
        fixture.click("Cancel");
        fixture.wait("the end", || !fixture.shows("Server address"));
        fixture.pump(Duration::from_millis(600));
    };
    let name = || {
        let focus = fixture.focus().expect("something has the focus");
        assert!(focus.is_mapped() && focus.is_sensitive());
        focus.downcast::<gtk::Button>().ok().map(|focus| {
            let label = focus.label().map(|label| label.replace('_', ""));
            label.unwrap_or_else(|| focus.widget_name().into())
        })
    };
    fixture.click("Connect a server");
    cancel();
    assert_eq!(name().as_deref(), Some("Connect a server"));

    window.set_default_size(400, 640);
    fixture.wait("the folded window", || split.is_collapsed());
    split.set_show_content(false);
    fixture.pump(Duration::from_millis(500));
    fixture.click("Connect a server");
    cancel();
    assert!(!split.shows_content(), "the list was open");
    assert_eq!(name().as_deref(), Some("Connect a server"));

    // From the search, which is gone by then: something on the page that is shown.
    split.set_show_content(true);
    fixture.pump(Duration::from_millis(500));
    fixture.press("<Control>k");
    fixture.wait("the hosts", || fixture.shows("Go to"));
    let entry = fixture.find::<gtk::SearchEntry>();
    entry.set_text("connect a server");
    entry.emit_activate();
    cancel();
    assert!(split.shows_content());
    let focus = fixture.focus().expect("something has the focus");
    assert!(focus.is_mapped() && focus.is_ancestor(&split.content().unwrap()));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_dialog_says_that_its_host_is_read_only_while_it_is() {
    const READ: &str = "The host is being read again. One moment.";
    let fixture = Fixture::open(&["default"]);
    fixture.set("sync", r#"{"registration": "not-configured", "git": null}"#);
    fixture.set("profiles", PRESETS);
    fixture.connect();
    let seen = || {
        let labels = fixture.labels().into_iter();
        let mut labels = labels.filter(|label| label.text() == "This is what was last seen.");
        labels.any(|label| label.ancestor(adw::Dialog::static_type()).is_some())
    };
    let open: [(i32, &dyn Fn()); 3] = [
        (2, &|| {
            fixture.stack().set_visible_child_name("Overview");
            ActionRowExt::activate(&fixture.row("Create yard…"));
            fixture.wait("the dialog", || fixture.shows("Yard name"));
        }),
        (2, &|| {
            fixture.stack().set_visible_child_name("Repository");
            fixture.click("Connect a repository…");
            fixture.wait("the dialog", || fixture.shows("Git address"));
        }),
        (3, &|| fixture.edit(PORT)),
    ];
    for (row, open) in open {
        fixture.select(row);
        fixture.wait("the server", || {
            fixture.page().contains("user@owner.test") && fixture.connected()
        });
        open();
        fixture.pump(Duration::from_millis(300));
        assert!(!fixture.shows(READ) && !seen());
        fixture.set("ssh-failure", "Connection refused\n");
        fixture.wait("what was seen", seen);
        assert!(!fixture.shows(READ));
        fixture.unset("ssh-failure");
        fixture.set("hold-reads", "");
        let again = || {
            let mut buttons = fixture.buttons("Try again").into_iter();
            buttons.find(|again| again.ancestor(adw::Dialog::static_type()).is_some())
        };
        let button = again().expect("the way to a new answer");
        button.grab_focus();
        button.emit_clicked();
        fixture.wait("the read", || fixture.shows(READ));
        assert!(!seen() && again().is_none());
        let focus = fixture.focus().expect("the keyboard stays");
        assert!(focus.ancestor(adw::Dialog::static_type()).is_some());
        fixture.unset("hold-reads");
        fixture.wait("the answer", || {
            fixture.connected() && !fixture.shows(READ) && !seen()
        });
        fixture.leave();
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_review_opens_its_object_from_the_page_of_all_hosts() {
    let fixture = Fixture::open(&["default", "work"]);
    fixture.set("hold-plan", "");
    fixture.click("Stop…");
    fixture.select(-1);
    fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
    fixture.unset("hold-plan");
    fixture.click("Review");
    fixture.wait("the plan", || fixture.reviewing());
    assert_eq!(fixture.page(), "This computer / default");
    fixture.wait("the confirming button", || fixture.is_open("Stop yard"));
    fixture.click("Stop yard");
    fixture.wait("the operation", || fixture.shows("Stopping yard default"));
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.select(-1);
    fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
    fixture.click("Refresh state");
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_server_without_a_session_says_when_it_was_seen() {
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    assert_eq!(fixture.state(2), "Connected", "its session stays open");
    fixture.wait("the saved place", || {
        fixture.stored("navigation").contains("\"default\"")
    });
    fixture.reopen();
    fixture.wait("the server", || fixture.rows().len() == 4);
    // Nothing would tell of a change there.
    let state = fixture.state(2);
    assert!(state.starts_with("Seen "), "{state}");
    let time = state.strip_prefix("Seen ").unwrap();
    assert_eq!(fixture.state(3), format!("Running, seen {time}"));
    fixture.select(-1);
    fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
    assert!(fixture.shows(&state) && fixture.shows(&format!("Running, seen {time} · ")));
    fixture.select(2);
    fixture.wait("the server", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    assert_eq!(fixture.state(3), "Running");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_server_whose_session_made_room_for_another_is_not_called_connected() {
    let fixture = Fixture::open(&["default"]);
    for server in 1..9 {
        fixture.connect_to(&format!("user{server}@owner.test"));
    }
    // This computer and eight servers, each with one yard below it.
    let hosts: Vec<usize> = (0..9).map(|host| host * 2).collect();
    let seen = || {
        let seen = hosts.iter().copied();
        seen.filter(|row| fixture.state(*row).starts_with("Seen "))
            .collect::<Vec<_>>()
    };
    let connected = || {
        let hosts = hosts.iter();
        hosts
            .filter(|row| fixture.state(**row) == "Connected")
            .count()
    };
    fixture.wait("the ninth session", || !seen().is_empty());
    assert_eq!(connected() + seen().len(), 9);
    let left = seen()[0];
    fixture.select(left as i32);
    fixture.wait("its session", || {
        fixture.connected() && fixture.state(left) == "Connected"
    });
    fixture.wait("another one that left", || !seen().is_empty());
    assert!(!seen().contains(&left));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_offers_to_try_again_only_when_an_answer_is_missing() {
    let fixture = Fixture::open(&["default", "work"]);
    let again = || {
        let mut buttons = fixture.buttons("Try again").into_iter();
        buttons.find(|again| again.ancestor(adw::Dialog::static_type()).is_some())
    };
    let shows = |text: &str| {
        let labels = fixture.labels().into_iter();
        let mut labels = labels.filter(|label| label.text().contains(text));
        labels.any(|label| label.ancestor(adw::Dialog::static_type()).is_some())
    };
    // The session goes on, but the host cannot tell what it has.
    let fail = || {
        fixture.set("unloaded", "");
        fixture.click("Refresh");
        fixture.wait("the failure", || {
            fixture.state(0) == "Settings do not load" && fixture.is_open("Refresh")
        });
    };
    let known = [("default", yard_id('d')), ("work", yard_id('e'))];
    fixture.yards_with("yards", &known);
    fixture.refresh();
    fixture.select(2);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / work" && !fixture.shows("being checked")
    });
    fixture.plan("Stop…");
    assert!(again().is_none());
    fail();
    assert!(shows("The host does not answer now."));
    let button = again().expect("the way to an answer");
    fixture.unset("unloaded");
    button.emit_clicked();
    fixture.wait("the answer", || fixture.connected() && again().is_none());
    assert!(!shows("The host does not answer now."));

    // An answer does not bring the yard back.
    const GONE: &str = "This yard is gone, or another one has its name now.";
    fixture.yards_with("yards", &known[..1]);
    fixture.click("Refresh");
    fixture.wait("the missing yard", || shows(GONE));
    fail();
    assert!(shows(GONE) && again().is_none());
    fixture.unset("unloaded");
    fixture.discard();

    // Nor does it make the document of Veranda writable.
    fixture.select(1);
    fixture.click("Refresh");
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default"
            && fixture.connected()
            && !fixture.shows("being checked")
    });
    fixture.edit(PORT);
    fixture.find::<adw::EntryRow>().set_text("2299");
    fixture.wait("the draft", || fixture.stored("desktop").contains("2299"));
    fixture.leave();
    fixture.stack().set_visible_child_name("Overview");
    fixture.plan("Stop…");
    let file = fixture.root.join("state/desktop.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{text} ")).unwrap();
    fixture.edit(PORT);
    fixture.find::<adw::EntryRow>().set_text("2300");
    const NOT_SAVED: &str = "Veranda cannot save on this computer";
    fixture.wait("the reason", || shows(NOT_SAVED));
    let entry = fixture.find::<adw::EntryRow>();
    let setting = entry.ancestor(adw::Dialog::static_type()).unwrap();
    setting.downcast::<adw::Dialog>().unwrap().force_close();
    fixture.wait("the plan alone", || {
        !fixture.is_open("Discard draft") && fixture.reviewing()
    });
    fail();
    assert!(shows(NOT_SAVED) && again().is_none());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_dialog_has_the_height_that_its_width_and_its_note_need() {
    let fixture = Fixture::open(&["default"]);
    fixture.set("sync", r#"{"registration": "not-configured", "git": null}"#);
    fixture.set("profiles", PRESETS);
    fixture.refresh();
    let window = fixture.window();
    let fits = || {
        let entry = fixture.find::<adw::EntryRow>();
        let content = entry.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        let sheet = content.ancestor(adw::ToolbarView::static_type()).unwrap();
        let mut bars = std::iter::successors(sheet.first_child(), WidgetExt::next_sibling);
        // libadwaita 1.5 makes no sheet lower than this. The rest is free below the content.
        let lowest = adw::minor_version() == 5 && window.width() < 450 && sheet.height() == 360;
        let over = content.height() - fixture.needs(&content);
        content.width() > 0
            && (over == 0 || lowest && over > 0)
            && bars.all(|bar| bar.height() >= fixture.needs(&bar))
    };
    let resize = |width: i32| {
        window.set_default_size(width, 780);
        fixture.wait("the width", || (window.width() - width).abs() < 20);
        fixture.pump(Duration::from_millis(300));
        fixture.wait("the height", fits);
    };
    let open: [&dyn Fn(); 3] = [
        &|| {
            fixture.stack().set_visible_child_name("Overview");
            ActionRowExt::activate(&fixture.row("Create yard…"));
            fixture.wait("the dialog", || fixture.shows("Yard name"));
        },
        &|| {
            fixture.stack().set_visible_child_name("Repository");
            fixture.click("Connect a repository…");
            fixture.wait("the dialog", || fixture.shows("Git address"));
        },
        &|| {
            fixture.edit(PORT);
            fixture.find::<adw::EntryRow>().set_text("2300");
            fixture.wait("the note", || fixture.shows("Your text is kept here"));
        },
    ];
    for open in open {
        fixture.select(0);
        open();
        for width in [1100, 400, 1100, 400] {
            resize(width);
        }
        fixture.leave();
        open();
        fixture.pump(Duration::from_millis(300));
        fixture.wait("the height in a narrow window", fits);
        fixture.leave();
        window.set_default_size(1100, 780);
        // The navigator is drawn a moment after the window has its width.
        fixture.wait("the wide window", || {
            let mut widgets = fixture.widgets().into_iter();
            window.width() > 1000 && widgets.any(|widget| widget.has_css_class("navigator"))
        });
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_sections_stay_whole_below_every_message_of_a_narrow_window() {
    let fixture = Fixture::open(&["default"]);
    let window = fixture.window();
    let settings = gtk::Settings::default().unwrap();
    let usual = settings.gtk_xft_dpi();
    let place = |part: &gtk::Widget| part.compute_bounds(&window).unwrap();
    let ends = |what: &str| {
        let bar = fixture
            .find::<adw::ViewSwitcherBar>()
            .upcast::<gtk::Widget>();
        let (tabs, end) = (place(&bar), window.height() as f32);
        assert!(bar.height() >= fixture.needs(&bar), "{what}: cut");
        assert!(tabs.y() + tabs.height() <= end, "{what}: {tabs:?} of {end}");
        let wide = window.width() as f32;
        assert!(tabs.width() <= wide, "{what}: {tabs:?} of {wide}");
        let names = fixture.labels().into_iter();
        let names = names.filter(|name| name.is_mapped() && name.is_ancestor(&bar));
        let names: Vec<_> = names.filter(|name| !name.text().is_empty()).collect();
        assert_eq!(names.len(), 5, "{what}");
        for name in names {
            let (text, at) = (name.text(), place(name.upcast_ref()));
            let needed = name.layout().pixel_size().1;
            assert!(name.height() >= needed, "{what}: {text} is cut");
            let (right, below) = (at.x() + at.width(), at.y() + at.height());
            let inside = right <= wide && below <= end;
            assert!(at.x() >= 0.0 && inside, "{what}: {text} at {at:?}");
        }
        // The messages are above them, whole or scrolled.
        let messages = fixture.widgets().into_iter();
        for message in messages.filter(|part| part.is_mapped() && part.has_css_class("operation")) {
            let scroll = message.ancestor(gtk::ScrolledWindow::static_type());
            let at = place(&scroll.unwrap());
            assert!(at.height() > 40.0, "{what}: no room for a message");
            assert!(at.y() + at.height() <= tabs.y() + 1.0, "{what}: covered");
        }
    };
    let whole = |what: &str| {
        for (dpi, size) in [(usual, "usual"), (2 * 96 * 1024, "double")] {
            settings.set_gtk_xft_dpi(dpi);
            for height in [640, 420] {
                window.set_default_size(360, height);
                // While it folds, its page is not there for a moment.
                fixture.wait("the narrow window", || {
                    let mut widgets = fixture.widgets().into_iter();
                    window.width() < 380
                        && (window.height() - height).abs() < 20
                        && widgets.any(|widget| widget.is::<adw::ViewSwitcherBar>())
                });
                for page in fixture.stack().pages().iter::<adw::ViewStackPage>() {
                    let page = page.unwrap();
                    if page.is_visible() {
                        let name = page.name().unwrap();
                        fixture.stack().set_visible_child_name(&name);
                        fixture.pump(Duration::from_millis(400));
                        ends(&format!("{what}, {size} text, {height} high, {name}"));
                    }
                }
            }
        }
        settings.set_gtk_xft_dpi(usual);
        window.set_default_size(1100, 780);
        fixture.pump(Duration::from_millis(500));
    };
    fixture.select(0);
    fixture.wait("the host", || fixture.page() == "This computer");
    whole("no message");
    fixture.select(1);
    fixture.execute();
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.wait("the reconnected owner", || {
        fixture.connected() && fixture.is_open("Stop…")
    });
    fixture.execute();
    fixture.select(0);
    fixture.wait("the host", || fixture.page() == "This computer");
    whole("two messages");
    fixture.set("finish", "");
    fixture.wait("the end", || fixture.shows(DONE));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_hidden_character_of_a_host_is_a_sign_wherever_it_is_drawn() {
    // `Fixture::wait` finds the character itself in every text, choice and field that it sees.
    const SIGN: &str = "‹U+202E›";
    let fixture = Fixture::open(&["default"]);
    fixture.yards_with(
        "yards",
        &[
            ("default", yard_id('d')),
            ("lab", r#"{"state": "Odd"}"#.into()),
        ],
    );
    fixture.set("profiles", PRESETS);
    fixture.set("settings", r#"[{"name": "ENVIRONMENT_PROFILES", "type": "name-list", "value": "sample", "application": "yard init"},
        {"name": "LIMITS_CPU", "summary": "Words", "type": "string", "value": "6"},
        {"name": "E2E_VM_CPU", "summary": "Words", "type": "string", "value": "one", "enum": ["one", "two"]}]"#);
    fixture.set("new-text", "");
    fixture.set("turned", "");
    fixture.refresh();
    let signs = |what: &str| {
        fixture.wait(what, || {
            fixture.said().iter().any(|text| text.contains(SIGN))
        });
        fixture.pump(Duration::from_millis(200));
        fixture.wait(what, || true);
    };
    for advanced in [false, true] {
        fixture.select(1);
        fixture.wait("the yard", || {
            fixture.page() == "This computer / default" && fixture.is_open("Stop…")
        });
        for section in ["Overview", "Environments"] {
            fixture.stack().set_visible_child_name(section);
            fixture.pump(Duration::from_millis(300));
            fixture.wait(section, || true);
        }
        for title in [
            "Number of CPUs the yard may use",
            "Default CPU count of a test VM",
        ] {
            fixture.edit(title);
            signs(title);
            fixture.leave();
        }
        fixture.stack().set_visible_child_name("Settings");
        signs("the settings");
        fixture.stack().set_visible_child_name("Overview");
        fixture.plan("Stop…");
        signs("the plan");
        fixture.discard();
        fixture.select(2);
        fixture.wait("the other yard", || fixture.page() == "This computer / lab");
        signs("a state");
        fixture.select(0);
        fixture.wait("the host", || {
            fixture.page() == "This computer" && fixture.connected()
        });
        signs("the host");
        for section in ["Repository", "Keys and secrets", "Network"] {
            fixture.stack().set_visible_child_name(section);
            signs(section);
        }
        fixture.click("Search");
        fixture.wait("the hosts", || fixture.shows("Go to"));
        fixture.pump(Duration::from_millis(200));
        fixture.wait("the results", || true);
        let mut entries = fixture.widgets().into_iter();
        let entry = entries.find_map(|widget| {
            let entry = widget.downcast::<gtk::SearchEntry>().ok()?;
            (entry.placeholder_text()? == "Hosts, yards, settings…").then_some(entry)
        });
        entry.unwrap().set_text("lab");
        fixture.wait("the yard in the results", || fixture.shows("Yards"));
        fixture.pump(Duration::from_millis(300));
        signs("the results");
        fixture.leave();
        fixture.select(-1);
        fixture.wait("all hosts", || fixture.page() == "Hosts and yards");
        signs("all hosts");
        if !advanced {
            fixture.show_advanced();
        }
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_draft_is_drawn_with_signs_and_sent_as_it_is_and_the_next_setting_is_looked_at_anew() {
    const CPU: &str = "Number of CPUs the yard may use";
    const MEMORY: &str = "Memory the yard may use";
    let fixture = Fixture::open(&["default"]);
    // A value that looks like a name of a setting is told below what it is.
    fixture.show_advanced();
    let settings = |cpu: &str| {
        let text = r#"[{"name": "LIMITS_CPU", "summary": "x", "type": "string", "value": "normal", "enum": CPU},
            {"name": "LIMITS_MEMORY", "summary": "x", "type": "string", "value": "take SSH_PORT"}]"#;
        fixture.set("settings", &text.replace("CPU}", &format!("{cpu}}}")));
        fixture.refresh();
    };
    settings(r#"["normal", "a\u202eb"]"#);
    fixture.edit(CPU);
    fixture.find::<adw::ComboRow>().set_selected(1);
    let ready = || fixture.is_open("Review change");
    fixture.wait("the draft", ready);
    let sent = || {
        fixture.click("Review change");
        fixture.wait("the plan", || fixture.button("Discard").is_some());
        let asked = fs::read_to_string(fixture.root.join("asked")).unwrap();
        let asked: Vec<String> = serde_json::from_str(&asked).unwrap();
        assert_eq!(asked[2], "a\u{202e}b");
        fixture.click("Discard");
        fixture.wait("the discard", || fixture.dialogs() == 0);
    };
    sent();
    // The choice is gone, and later the setting has no choices at all.
    settings(r#"["normal"]"#);
    fixture.edit(CPU);
    fixture.wait("the choice", || {
        let gone = "a‹U+202E›b (not offered any more)";
        fixture.said().iter().any(|text| text == gone)
    });
    fixture.leave();
    settings("[]");
    fixture.edit(CPU);
    fixture.wait("the text", ready);
    let line = fixture.find::<adw::EntryRow>();
    assert_eq!((&*line.text(), line.is_editable()), ("a‹U+202E›b", false));
    sent();
    fixture.edit(CPU);
    fixture.click("Discard draft");
    fixture.wait("the value", || {
        line.text() == "normal" && line.is_editable()
    });

    // The same text is the draft of one setting and the value of the next one in the same field.
    line.set_text("take SSH_PORT");
    fixture.wait("the draft", || {
        fixture.stored("desktop").contains("take SSH_PORT") && fixture.prefilled().is_empty()
    });
    fixture.leave();
    fixture.edit(MEMORY);
    let field = fixture.find::<adw::EntryRow>();
    assert!(field == line, "the dialog keeps its field");
    assert_eq!(fixture.prefilled(), ["take SSH_PORT"]);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_draft_belongs_to_one_object_and_can_be_discarded_without_an_editor() {
    const MEMORY: &str = "Memory the yard may use";
    const CPU: &str = "Number of CPUs the yard may use";
    let fixture = Fixture::open(&["default", "work"]);
    fixture.show_advanced();
    let settings = |memory: &str, cpu: &str| {
        let text = r#"[{"name": "LIMITS_MEMORY", "summary": "x", "type": "string", "value": "MEMORY"},
            {"name": "LIMITS_CPU", "summary": "x", "type": "string", "value": "normal", "enum": CPUS}]"#;
        let text = text.replace("\"MEMORY\"", &format!("\"{memory}\""));
        fixture.set("settings", &text.replace("CPUS", cpu));
        fixture.refresh();
    };
    let choice = |label: &str| fixture.said().iter().any(|text| text == label);
    settings("before", r#"["one", "normal"]"#);
    fixture.edit(MEMORY);
    fixture.find::<adw::EntryRow>().set_text("take SSH_PORT");
    fixture.wait("the draft", || {
        fixture.stored("desktop").contains("take SSH_PORT") && fixture.prefilled().is_empty()
    });
    fixture.leave();
    fixture.edit(CPU);
    fixture.find::<adw::ComboRow>().set_selected(0);
    fixture.wait("the choice", || fixture.is_open("Review change"));

    // The first choice goes and comes back while it is the draft.
    settings("take SSH_PORT", r#"["normal"]"#);
    fixture.wait("the gone choice", || choice("one (not offered any more)"));
    settings("take SSH_PORT", r#"["one", "normal"]"#);
    fixture.wait("the choice again", || {
        choice("one") && !choice("one (not offered any more)")
    });
    fixture.leave();

    // What is a draft of one yard comes from the host in the other one.
    fixture.select(2);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / work" && fixture.connected()
    });
    fixture.wait("the saved place", || {
        fixture.stored("navigation").contains("\"work\"")
    });
    fixture.edit(MEMORY);
    assert_eq!(fixture.prefilled(), ["take SSH_PORT"]);
    fixture.leave();

    // A value with a hidden character has no editor, and the draft can still go.
    fixture.select(1);
    fixture.wait("the first yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });
    settings(r"a\u202eb", r#"["one", "normal"]"#);
    fixture.edit(MEMORY);
    fixture.wait("the button", || fixture.is_open("Discard draft"));
    assert!(fixture.button("Review change").is_none());
    fixture.click("Discard draft");
    fixture.wait("the end of the draft", || {
        fixture.button("Discard draft").is_none()
            && !fixture.stored("desktop").contains("take SSH_PORT")
    });
}

const PROMPT: &str = "[sudo] password for tester: ";
/// An invented password that no other text contains.
fn invented() -> String {
    let random = fs::read_to_string("/proc/sys/kernel/random/uuid").unwrap();
    format!("INVENTED {}", random.trim())
}
fn digest(value: &str) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, value.as_bytes())
        .unwrap()
        .into()
}
const NEEDED: &str =
    r#"{"root": "required", "authorization": "prompt", "steps": ["config.write"]}"#;
const NO_HELPER: &str = r#"{"root": "required", "authorization": "unavailable", "reason": "no-helper", "steps": ["config.write"]}"#;

impl Fixture {
    /// The host asks these questions, each with its right answer.
    fn asks(&self, privilege: &str, questions: &[(&str, &str)]) {
        let questions = questions.iter().map(|(text, right)| (*text, digest(right)));
        let questions: Vec<_> = questions.collect();
        self.set("questions", &serde_json::to_string(&questions).unwrap());
        self.set("privilege", privilege);
    }
    /// Presses a button of the bar, which a dialog on its way out still covers.
    fn press_bar(&self, name: &str) {
        self.wait("the free window", || self.dialogs() == 0);
        self.click(name);
    }
    fn field(&self) -> adw::PasswordEntryRow {
        self.find()
    }
    /// Waits for the dialog, whose field has the keyboard and nothing in it.
    fn asked(&self, label: &str) {
        self.wait("the dialog", || {
            let mut widgets = self.widgets().into_iter();
            let field = widgets.find_map(|one| one.downcast::<adw::PasswordEntryRow>().ok());
            field.is_some_and(|field| {
                let focus = self.focus();
                // On its text, not on the button beside that.
                let text = field.delegate().and_upcast::<gtk::Widget>();
                // Nobody answers in the few frames before the dialog is open.
                let dialog = field.ancestor(adw::Dialog::static_type());
                let dialog = dialog.and_downcast::<adw::Dialog>();
                let open = dialog.is_some_and(|dialog| dialog.can_close());
                open && field.title() == label && focus.is_some() && focus == text
            })
        });
        assert_eq!(self.field().text(), "");
        let hidden: gtk::Text = self.field().delegate().and_downcast().unwrap();
        assert!(
            !hidden.property::<bool>("visibility"),
            "the password is hidden"
        );
    }
    /// Types into the field and presses Enter.
    fn answer(&self, value: &str) {
        let field = self.field();
        let text: gtk::Text = field.delegate().and_downcast().unwrap();
        let changes = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let seen = changes.clone();
        text.connect_insert_text(move |_, new, _| seen.borrow_mut().push_str(new));
        // As typed, with a mistake.
        let (first, rest) = value.split_at(value.len() / 2);
        for part in [first, "x"] {
            text.insert_text(part, &mut text.position());
            text.set_position(-1);
        }
        text.delete_text(text.position() - 1, text.position());
        text.insert_text(rest, &mut text.position());
        // GTK gives the text of the field and each change to every accessibility client.
        let dots = "●".repeat(value.chars().count());
        assert_eq!(
            (field.text(), text.text()),
            (dots.as_str().into(), dots.as_str().into())
        );
        assert!(
            changes.borrow().chars().all(|one| one == '●'),
            "{changes:?}"
        );
        // Its button shows the text to the user, and the text does not change by that.
        text.set_visibility(true);
        assert_eq!(field.text(), value);
        text.set_visibility(false);
        assert_eq!(field.text(), dots);
        assert!(
            value.is_empty() || !self.everything().contains(value),
            "it is on the screen"
        );
        text.emit_activate();
        // The button takes a moment to look pressed.
        let gone = || field.root().is_none() && field.text().is_empty();
        self.wait("the answer", || value.is_empty() || gone());
        // At once, because the next answer would replace it.
        assert!(value.is_empty() || !self.everything().contains(value));
    }
    /// Everything that the window tells the eye and a screen reader.
    fn everything(&self) -> String {
        let widgets = self.widgets().into_iter();
        let more = widgets.flat_map(|one| [Some(one.widget_name()), one.tooltip_text()]);
        let more: Vec<_> = more.flatten().map(String::from).collect();
        format!("{}\n{}", self.text(), more.join("\n"))
    }
    /// The value is in nothing that the window or the owner wrote.
    fn nowhere(&self, value: &str) {
        fn files(directory: &std::path::Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files(&path, found);
                } else if path.is_file() {
                    found.push(path);
                }
            }
        }
        let has = |bytes: &[u8]| {
            bytes
                .windows(value.len())
                .any(|part| part == value.as_bytes())
        };
        let mut found = vec![];
        files(&self.root, &mut found);
        for name in ["frames", "requests", "desktop"] {
            let named = |path: &PathBuf| path.to_string_lossy().contains(name);
            assert!(found.iter().any(named), "{name} is searched");
        }
        for path in &found {
            assert!(!has(&fs::read(path).unwrap()), "{path:?}");
        }
        assert!(!has(self.everything().as_bytes()));
        // The search itself works.
        assert!(has(format!("before {value} after").as_bytes()));
        let frames = fs::read(self.root.join("frames")).unwrap();
        assert!(String::from_utf8(frames)
            .unwrap()
            .contains("operation.execute"));
    }
    /// The one for the plan can still be on its way out behind it.
    fn leave_password(&self) {
        let dialog = self.field().ancestor(adw::Dialog::static_type());
        dialog.and_downcast::<adw::Dialog>().unwrap().close();
    }
    fn finish(&self) {
        self.set("finish", "");
        self.wait("the end", || self.shows(DONE));
        self.unset("finish");
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn this_computer_asks_over_whatever_is_shown_until_an_answer_is_right() {
    let (right, wrong) = (invented(), invented());
    let fixture = Fixture::open(&["default", "web"]);
    // It looks like a command and has a character that nobody sees.
    let code = "One-time `yard code` --now, SSH_PORT:\u{202e}";
    fixture.asks(NEEDED, &[(PROMPT, &right), (code, "214365")]);
    fixture.set("hold-questions", "");
    fixture.plan("Stop…");
    // Before the confirmation: whether, when and for which steps.
    let fact =
        "Needed. Veranda asks for it while the operation runs. What needs it is marked below.";
    assert!(fixture.shows(fact));
    let sentence = "Saves which environments the yard has.";
    let mark = fixture.row(sentence).subtitle().unwrap();
    assert_eq!(mark, "Needs administrator rights.");
    fixture.click("Stop yard");
    fixture.wait("the run", || {
        !fixture.reviewing() && fixture.is_open("Cancel")
    });
    // The user went on to another yard and to a dialog there.
    fixture.select(2);
    fixture.wait("another yard", || fixture.page() == "This computer / web");
    fixture.edit(PORT);
    fixture.unset("hold-questions");
    let label = "Administrator password of this computer";
    fixture.asked(label);
    assert!(fixture.shows("To stop yard default on this computer, Subyard needs administrator rights. With them it does this:"));
    assert!(fixture.shows(sentence));
    assert!(fixture.shows("Waits for the administrator password."));
    assert_eq!(fixture.page(), "This computer / web");
    fixture.answer("");
    fixture.wait("the reason", || fixture.shows("The field is empty."));
    fixture.answer(&wrong);
    fixture.wait("the question again", || {
        fixture.shows("The answers were not accepted. Try again.")
    });
    fixture.asked(label);
    fixture.answer(&right);
    // Another question of the computer has its own words.
    let marked = "This computer asks: “One-time `yard code` --now, SSH_PORT:‹U+202E›”";
    fixture.wait("the code", || fixture.shows(marked));
    fixture.asked("Answer for this computer");
    fixture.answer("214365");
    fixture.wait("the running operation", || {
        fixture.dialogs() == 1 && fixture.shows("the host reports when it finishes")
    });
    assert!(
        fixture.shows("Where the value comes from"),
        "the other dialog stays"
    );
    fixture.leave();
    fixture.finish();
    assert_eq!(fixture.requested("operation.execute"), 1);
    fixture.nowhere(&right);
    fixture.nowhere(&wrong);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_operation_ends_with_its_password_dialog_and_says_why() {
    let right = invented();
    let fixture = Fixture::open(&["default"]);
    fixture.asks(NEEDED, &[(PROMPT, &right)]);
    let label = "Administrator password of this computer";
    let again = || fixture.is_open("Review again") && fixture.is_open("Dismiss");
    for (key, runs) in [(false, 1), (true, 2)] {
        fixture.plan("Stop…");
        fixture.click("Stop yard");
        fixture.asked(label);
        if key {
            // Escape and the button of the header.
            fixture.leave_password();
        } else {
            // The one of the dialog, not of the bar behind it.
            let mut cancel = fixture.buttons("Cancel").into_iter();
            let inside = |button: &gtk::Button| button.ancestor(adw::Dialog::static_type());
            cancel
                .find(|button| inside(button).is_some())
                .unwrap()
                .emit_clicked();
        }
        fixture.wait("the cancellation", || {
            fixture.shows("Cancelling: Stop yard")
        });
        fixture.wait("the end", || {
            fixture.shows("Cancelled: Stop yard") && again()
        });
        assert!(fixture.shows("You cancelled the password dialog."));
        assert_eq!(
            (fixture.dialogs(), fixture.requested("operation.execute")),
            (0, runs)
        );
        fixture.click("Dismiss");
    }
    // Nobody answers in time. The computer ends its question itself.
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.asked(label);
    fixture.set("no-answer", "");
    fixture.wait("the end", || {
        fixture.shows("Nobody answered the password dialog") && again()
    });
    fixture.wait("the closed dialog", || fixture.dialogs() == 0);
    fixture.unset("no-answer");
    fixture.fits_folded("an end with three buttons");
    fixture.fits_large("an end with three buttons", 3);
    // The same three times over: the tool gives up.
    fixture.press_bar("Review again");
    fixture.wait("the plan", || fixture.reviewing());
    fixture.click("Stop yard");
    let wrong = invented();
    for tried in 0..3 {
        fixture.asked(label);
        let told = "The answers were not accepted. Try again.";
        assert_eq!(fixture.shows(told), tried > 0);
        fixture.answer(&wrong);
    }
    fixture.wait("the end", || fixture.shows("Failed: Stop yard") && again());
    assert!(fixture.shows("The password was not accepted, or this account may not"));
    fixture.press_bar("Details");
    fixture.wait("the details", || {
        fixture.shows("This is what was reported.")
    });
    for other in ["What helps", "Veranda cannot do this yet"] {
        assert!(!fixture.shows(other), "no next step of the host");
    }
    fixture.leave();
    fixture.nowhere(&wrong);
    fixture.wait("the saved end", || {
        !fixture.stored("desktop").contains("unknown")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_server_gets_its_password_once_after_the_confirmation() {
    let (right, wrong) = (invented(), invented());
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.select(3);
    fixture.wait("its yard", || {
        fixture.page().starts_with("user@owner.test / ")
    });
    let label = "Administrator password of user@owner.test";
    let sent = || fixture.requested("stream operation.execute");
    let confirm = || {
        fixture.wait("the plan", || fixture.reviewing());
        assert_eq!(fixture.dialogs(), 1);
        fixture.click("Stop yard");
        fixture.asked(label);
    };
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    fixture.click("Stop…");
    fixture.wait("the plan", || fixture.reviewing());
    let asks = "Needed. Veranda asks for it after you confirm and sends it to user@owner.test once";
    assert!(fixture.shows(asks));
    confirm();
    assert!(fixture.shows("To stop yard default on user@owner.test, Subyard needs administrator rights. With them it does this:"));
    assert!(
        fixture.stored("desktop").contains("unknown"),
        "saved before"
    );
    // Closing the dialog sends nothing, and that is no unknown outcome.
    fixture.leave_password();
    fixture.wait("the end", || fixture.shows("Cancelled: Stop yard"));
    assert!(fixture.shows("You cancelled the password dialog. Nothing was changed."));
    fixture.wait("the note", || {
        !fixture.stored("desktop").contains("unknown")
    });
    assert_eq!(sent(), 0);
    // The connection ends while the dialog waits.
    fixture.press_bar("Review again");
    confirm();
    fixture.set("stream-lost", "");
    fixture.wait("the end", || fixture.shows("Not started: Stop yard"));
    assert!(fixture.shows("The connection to Subyard was lost. Nothing was changed."));
    fixture.wait("the closed dialog", || fixture.dialogs() == 0);
    assert_eq!(sent(), 0);
    fixture.unset("stream-lost");
    // A wrong one is sent once, and only the user tries again.
    fixture.press_bar("Review again");
    confirm();
    fixture.answer(&wrong);
    fixture.wait("the refusal", || fixture.shows("Failed: Stop yard"));
    assert!(fixture.shows("The password is wrong, or the server asks for more than a password"));
    fixture.pump(Duration::from_millis(300));
    assert_eq!((fixture.dialogs(), sent()), (0, 1));
    fixture.press_bar("Review again");
    confirm();
    fixture.answer(&right);
    fixture.wait("the run", || {
        fixture.shows("It reports nothing before the end.") && fixture.is_open("Cancel")
    });
    fixture.finish();
    assert_eq!((sent(), fixture.requested("operation.execute")), (2, 0));
    fixture.nowhere(&right);
    fixture.nowhere(&wrong);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_server_that_did_not_say_it_needs_a_password_can_still_get_one() {
    let right = invented();
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.select(3);
    fixture.wait("its yard", || {
        fixture.page().starts_with("user@owner.test / ")
    });
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    fixture.unset("privilege");
    fixture.plan("Stop…");
    assert!(fixture.shows("May be needed. The operation then stops, and you can enter it"));
    fixture.click("Stop yard");
    fixture.wait("the refusal", || fixture.is_open("Enter password"));
    assert!(fixture.shows("This server needs the administrator password."));
    fixture.fits_folded("a request for the password");
    fixture.press_bar("Enter password");
    fixture.wait("the plan", || fixture.reviewing());
    fixture.click("Stop yard");
    fixture.asked("Administrator password of user@owner.test");
    // A step after the password finds no rights: nobody knows what is done.
    fixture.set("late-refusal", "");
    fixture.answer(&right);
    fixture.wait("the end", || fixture.shows("Outcome unknown: Stop yard"));
    assert!(fixture.shows("The password was used, but a step on user@owner.test"));
    let unknown = fixture.labels().into_iter();
    let unknown = unknown.filter(|label| label.text().starts_with("Outcome unknown"));
    assert_eq!(unknown.count(), 1, "one line for one operation");
    assert!(fixture.stored("desktop").contains("unknown"));
    fixture.set("requests", "");
    fixture.click("Refresh state");
    fixture.wait("the state", || fixture.requested("owner.inventory") > 0);
    fixture.click("Dismiss");
    fixture.wait("the note", || {
        !fixture.stored("desktop").contains("unknown")
    });
    assert!(!fixture.shows("Outcome unknown"));

    // The user ends an operation of a stream that runs.
    fixture.unset("late-refusal");
    fixture.set("privilege", NO_HELPER);
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.asked("Administrator password of user@owner.test");
    fixture.answer(&right);
    fixture.wait("the run", || {
        fixture.shows("It reports nothing before the end.")
    });
    fixture.click("Cancel");
    fixture.wait("the end", || {
        fixture.shows("Outcome unknown: Stop yard") && fixture.is_open("Refresh state")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_plan_that_cannot_get_the_password_is_not_confirmed() {
    let fixture = Fixture::open(&["default"]);
    fixture.asks(
        r#"{"root": "required", "authorization": "unavailable", "reason": "no-sudo", "steps": ["config.write"]}"#,
        &[(PROMPT, "")],
    );
    fixture.plan("Stop…");
    assert!(fixture.shows("Needed, but nobody can be asked for it."));
    assert!(fixture.shows("This computer has no sudo, so Subyard cannot do"));
    let confirm = fixture.button("Stop yard").unwrap();
    assert!(!confirm.is_sensitive() && fixture.is_open("Discard"));
    // A press that comes anyway.
    confirm.emit_clicked();
    fixture.pump(Duration::from_millis(300));
    assert_eq!(fixture.requested("operation.execute"), 0);
    fixture.discard();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_window_that_closes_around_a_password_dialog_leaves_no_wrong_note() {
    const QUESTION: &str = "An operation is still running";
    let right = invented();
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.select(3);
    fixture.wait("its yard", || {
        fixture.page().starts_with("user@owner.test / ")
    });
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.asked("Administrator password of user@owner.test");
    // As with every dialog, the first attempt closes only that.
    fixture.window().close();
    fixture.wait("the end", || {
        fixture.shows("Cancelled: Stop yard") && fixture.dialogs() == 0
    });
    assert!(fixture.window().is_visible() && fixture.is_open("Review again"));

    // The question of this computer comes while the user decides about closing.
    fixture.click("Dismiss");
    fixture.select(1);
    fixture.wait("the yard", || fixture.is_open("Stop…"));
    fixture.set("privilege", NEEDED);
    fixture.set("hold-questions", "");
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.wait("the run", || {
        !fixture.reviewing() && fixture.is_open("Cancel")
    });
    fixture.window().close();
    fixture.wait("the question", || fixture.shows(QUESTION));
    fixture.unset("hold-questions");
    fixture.asked("Administrator password of this computer");
    fixture.click("Cancel operation and close");
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
    assert!(fixture.root.join("unwound").exists());
    let state = fixture.stored("desktop");
    assert!(
        state.contains("cancelled") && !state.contains("unknown"),
        "{state}"
    );
    assert_eq!(fixture.requested("stream operation.execute"), 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_hidden_field_shows_as_many_characters_as_are_sent() {
    let right = invented();
    let fixture = Fixture::open(&["default"]);
    fixture.asks(NEEDED, &[(PROMPT, &right)]);
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.asked("Administrator password of this computer");
    let text: gtk::Text = fixture.field().delegate().and_downcast().unwrap();
    let paste = |value: &str| {
        text.clipboard().set_text(value);
        text.emit_paste_clipboard();
        fixture.pump(Duration::from_millis(300));
    };
    // What would be sent, as the button beside the field shows it.
    let holds = |value: &str| {
        let dots = "●".repeat(value.chars().count());
        assert_eq!(text.text(), dots);
        text.set_visibility(true);
        assert_eq!(text.text(), value);
        text.set_visibility(false);
        assert_eq!(text.text(), dots);
    };
    let too_long = || fixture.shows("That is too long for this field.");
    // GTK itself would take a part of so many dots.
    let long = "p".repeat(22_500);
    paste(&long);
    assert!(too_long());
    holds("");
    // Composed characters come as one text; the second one is a letter and its accent.
    text.emit_insert_at_cursor("aé");
    text.emit_insert_at_cursor("e\u{301}z");
    assert!(!too_long());
    holds("aée\u{301}z");
    // An edit that is too long leaves also the selection that it would replace.
    text.select_region(1, 3);
    paste(&long);
    assert!(too_long());
    holds("aée\u{301}z");
    text.select_region(1, 4);
    paste("bü");
    assert!(!too_long());
    holds("abüz");
    // The button keeps the cursor and both ends of the selection.
    for (start, end) in [(1, 3), (3, 1), (2, 2)] {
        text.select_region(start, end);
        for shown in [true, false] {
            text.set_visibility(shown);
            assert_eq!(text.position(), end);
            let bounds = (start != end).then_some((1, 3));
            assert_eq!(text.selection_bounds(), bounds);
        }
    }
    // The same rules while it is shown.
    text.set_visibility(true);
    text.select_region(1, 3);
    paste(&long);
    assert!(too_long());
    assert_eq!(text.text(), "abüz");
    text.select_region(1, 3);
    paste("ß");
    assert_eq!(text.text(), "aßz");
    text.set_visibility(false);
    holds("aßz");
    // Only the edit that is refused is undone, not the one before it.
    text.set_position(-1);
    text.emit_backspace();
    paste(&long);
    assert!(too_long());
    holds("aß");
    // A field that came to differ is emptied, whatever the reason.
    text.buffer().insert_text(1, "x");
    assert!(fixture.shows("The field was emptied because of an error."));
    holds("");
    paste(&long);
    paste("wrong");
    text.select_region(0, -1);
    paste(&right);
    text.emit_activate();
    fixture.wait("the run", || {
        fixture.dialogs() == 0 && fixture.requested("operation.execute") == 1
    });
    fixture.finish();
    fixture.nowhere(&right);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn both_messages_of_the_bar_are_complete_or_scroll() {
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.select(3);
    fixture.wait("its yard", || {
        fixture.page().starts_with("user@owner.test / ")
    });
    fixture.execute();
    fixture.set("crash", "");
    fixture.wait("an unknown outcome", || fixture.shows("Outcome unknown"));
    fixture.unset("crash");
    fixture.wait("the reconnected owner", || {
        let stop = fixture.button("Stop…");
        fixture.connected() && stop.is_some_and(|stop| stop.is_sensitive())
    });
    fixture.execute();
    fixture.finish();
    let window = fixture.window();
    let lines = || {
        let widgets = fixture.widgets().into_iter();
        let texts = widgets.filter_map(|one| one.downcast::<gtk::Label>().ok());
        let of_bar = |label: &gtk::Label| {
            let mut above = std::iter::successors(label.parent(), |one| one.parent());
            above.any(|one| one.has_css_class("operation")) && label.wraps()
        };
        texts.filter(of_bar).collect::<Vec<_>>()
    };
    let mut wrapped = false;
    for (width, height) in [(1100, 780), (910, 780), (700, 780), (360, 780), (360, 300)] {
        window.set_default_size(width, height);
        fixture.wait("the size", || (window.width() - width).abs() < 20);
        fixture.pump(Duration::from_millis(500));
        let lines = lines();
        assert_eq!(lines.len(), 4);
        for line in &lines {
            let (_, needed, ..) = line.measure(gtk::Orientation::Vertical, line.width());
            assert!(line.height() >= needed, "{width}: {}", line.text());
            wrapped |= line.layout().line_count() > 1;
        }
        let scroll = lines[0].ancestor(gtk::ScrolledWindow::static_type());
        let scroll: gtk::ScrolledWindow = scroll.and_downcast().unwrap();
        let place = scroll.vadjustment();
        if height > 500 {
            assert!(place.upper() <= place.page_size(), "{width} has room");
        }
        // How high it is does not depend on whether the page says how wide it is.
        let bar = scroll.parent().unwrap();
        let measured = |size| bar.measure(gtk::Orientation::Vertical, size).1;
        assert_eq!(measured(-1), measured(bar.width()));
        assert_eq!(bar.height().min(measured(-1)), scroll.height());
        // The last line can be reached.
        place.set_value(place.upper());
        fixture.pump(Duration::from_millis(100));
        let last = lines[3].compute_bounds(&scroll).unwrap();
        assert!(last.y() + last.height() <= scroll.height() as f32 + 1.0);
        let inside = scroll.compute_bounds(&window).unwrap();
        assert!(inside.y() + inside.height() <= window.height() as f32 + 1.0);
    }
    assert!(wrapped);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_long_question_of_the_computer_leaves_the_field_and_the_buttons_on_the_screen() {
    let fixture = Fixture::open(&["default"]);
    // Both have the 255 bytes that a question can have at most.
    let signs = format!("Code{}?", "\u{7}".repeat(250));
    let lines = format!("Code{}?", "\n".repeat(250));
    fixture.asks(NEEDED, &[(&signs, "214365"), (&lines, "563412")]);
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    let window = fixture.window();
    for (answer, signs) in [("214365", 250), ("563412", 0)] {
        let question = || {
            let labels = fixture.labels().into_iter();
            let mut asked = labels.filter(|label| {
                let text = label.text();
                text.starts_with("This computer asks: “Code")
                    && text.matches("‹U+0007›").count() == signs
                    && label.is_mapped()
            });
            asked.next()
        };
        fixture.wait("the question", || question().is_some());
        fixture.asked("Answer for this computer");
        window.set_default_size(360, 640);
        fixture.pump(Duration::from_millis(500));
        let question = question().unwrap();
        assert_eq!(question.selection_bounds(), None);
        assert!(!question.text().contains('\n'));
        let inside = |part: &gtk::Widget| {
            let place = part.compute_bounds(&window).unwrap();
            part.is_mapped()
                && place.height() > 0.0
                && place.x() >= 0.0
                && place.y() >= 0.0
                && place.x() + place.width() <= window.width() as f32
                && place.y() + place.height() <= window.height() as f32
        };
        assert!(inside(fixture.field().upcast_ref()), "the field");
        for name in ["Cancel", "Continue"] {
            let widgets = fixture.widgets().into_iter();
            let mut buttons = widgets.filter_map(|one| one.downcast::<gtk::Button>().ok());
            let button = buttons.find(|one| {
                let label = one.label().unwrap_or_default().replace('_', "");
                label == name && one.ancestor(adw::Dialog::static_type()).is_some()
            });
            assert!(inside(button.unwrap().upcast_ref()), "{name}");
        }
        // The rest of the question is reached by scrolling, also with the keyboard.
        let area = question.ancestor(gtk::ScrolledWindow::static_type());
        let area = area.and_downcast::<gtk::ScrolledWindow>().unwrap();
        let all = area.vadjustment();
        assert!(all.upper() >= f64::from(question.height()));
        assert!(question.is_focusable());
        if signs > 0 {
            assert!(question.height() > area.height(), "it is a long one");
        }
        fixture.answer(answer);
    }
    window.set_default_size(1100, 780);
    fixture.wait("the running operation", || {
        fixture.dialogs() == 0 && fixture.shows("the host reports when it finishes")
    });
    fixture.finish();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_password_dialog_fits_the_narrowest_window() {
    let fixture = Fixture::open(&["default"]);
    let steps: Vec<_> = (0..7)
        .map(|number| {
            let text =
                format!("set up part {number} of the network that all yards of this host share");
            serde_json::json!({"id": format!("step.{number}"), "consequence": text})
        })
        .collect();
    let ids: Vec<_> = steps.iter().map(|step| step["id"].clone()).collect();
    fixture.set("steps", &serde_json::to_string(&steps).unwrap());
    let privilege = serde_json::json!({"root":"required","authorization":"unavailable","reason":"no-helper","steps":ids});
    let server = "administrator@build-server-of-the-team.example";
    fixture.connect_to(server);
    fixture.select(3);
    fixture.wait("its yard", || fixture.page().starts_with(server));
    fixture.asks(&privilege.to_string(), &[(PROMPT, &invented())]);
    fixture.plan("Stop…");
    assert!(fixture.shows("What needs it is marked below."));
    fixture.fits_folded("the plan");
    fixture.fits_large("the plan", 2);
    fixture.click("Stop yard");
    let label = format!("Administrator password of {server}");
    fixture.asked(&label);
    fixture.fits_folded("the password dialog");
    fixture.fits_large("the password dialog", 2);
    // The field stays on the screen, however long the list above it is, folded or not.
    let window = fixture.window();
    window.set_default_size(360, 640);
    let field = fixture.field();
    let mut rows = fixture.widgets().into_iter();
    let rest = rows.find_map(|row| {
        let row = row.downcast::<adw::ExpanderRow>().ok()?;
        (row.title() == "4 more steps").then_some(row)
    });
    let rest = rest.expect("the fold");
    let last = || {
        let text = "Subyard says: “set up part 6 of the network that all yards of this host share”";
        fixture
            .labels()
            .iter()
            .any(|label| label.text() == text && label.is_mapped())
    };
    for open in [false, true] {
        rest.set_expanded(open);
        fixture.pump(Duration::from_millis(500));
        assert_eq!(last(), open);
        let place = field.compute_bounds(&window).unwrap();
        assert!(field.is_mapped() && place.height() > 0.0);
        assert!(place.y() + place.height() <= window.height() as f32);
        assert!(place.x() >= 0.0 && place.x() + place.width() <= 360.0);
    }
    window.set_default_size(1100, 780);
    fixture.leave_password();
    fixture.wait("the end", || fixture.shows("Cancelled: "));
    fixture.fits_folded("a cancelled password dialog");
}

impl Fixture {
    fn entry(&self, title: &str) -> adw::EntryRow {
        let mut rows = self.widgets().into_iter();
        let row = rows.find_map(|widget| {
            let row = widget.downcast::<adw::EntryRow>().ok()?;
            (row.title() == title).then_some(row)
        });
        row.expect("the field is there")
    }
    /// Fills in the dialog for a project; the name is optional.
    fn project(&self, address: &str, name: &str) {
        self.entry(GIT).set_text(address);
        self.entry(NAME).set_text(name);
    }
    /// The yard `default` with these projects, each a name and what Subyard says of its files.
    fn projects(&self, projects: &[(&str, &str)]) {
        let projects: Vec<_> = projects
            .iter()
            .enumerate()
            .map(|(id, (name, mode))| {
                let id = format!("p{id}");
                serde_json::json!({"projectId": id, "name": name, "mode": mode, "target": "default"})
            })
            .collect();
        let facts = serde_json::json!({ "projects": projects }).to_string();
        self.yards_with("yards", &[("default", facts)]);
        self.refresh();
    }
    /// Waits for the plan that this button confirms.
    fn reviews(&self, confirm: &str) {
        self.wait("the plan", || self.is_open(confirm));
    }
    fn safe(&self) -> bool {
        let focus = self.focus().and_downcast::<gtk::Button>();
        let inside = |button: &gtk::Button| button.ancestor(adw::Dialog::static_type()).is_some();
        focus.is_some_and(|focus| inside(&focus) && self.buttons("Discard").contains(&focus))
    }
    /// Confirms the open plan and lets the host carry it out.
    fn carry_out(&self, confirm: &str, done: &str) {
        self.set("finish", "");
        self.click(confirm);
        self.wait("the end", || self.shows(done));
        self.unset("finish");
        self.wait("the next read", || self.connected());
        self.dialog_goes();
    }
    /// A dialog that fades out still has its buttons, which do nothing.
    fn dialog_goes(&self) {
        self.wait("the closed dialog", || self.dialogs() == 0);
    }
}
const ADD: &str = "Add project…";
const GIT: &str = "Git address";
const NAME: &str = "Name in the yard (optional)";
const SHOP: &str = "https://example.org/team/shop.git";

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_project_comes_from_a_git_address_that_is_kept_nowhere() {
    let fixture = Fixture::open(&["default", "lab"]);
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the dialog", || {
        fixture.shows("It is copied to yard default")
    });
    let entry = fixture.focus().unwrap();
    assert!(entry.ancestor(adw::EntryRow::static_type()).is_some());
    assert!(!fixture.is_open("Review plan"));
    for (address, name, said) in [
        (
            "somewhere",
            "",
            "This is not an address of a Git repository.",
        ),
        (
            "https://me:secret@example.org/a.git",
            "",
            "Remove the user name and password",
        ),
        (
            SHOP,
            "Default-One",
            "This yard has a project with that name",
        ),
        (SHOP, "-shop", "The name cannot start with a dash."),
    ] {
        fixture.project(address, name);
        assert!(fixture.shows(said), "{address} {name}: {}", fixture.text());
        // What holds a password is gone at once, and only that.
        let kept = fixture.entry(GIT).text();
        assert_eq!(
            kept,
            if address.contains("secret") {
                ""
            } else {
                address
            }
        );
        assert!(!fixture.is_open("Review plan"));
    }
    fixture.fits_folded("a refused project");
    fixture.project(SHOP, "");
    assert!(fixture.is_open("Review plan"));
    fixture.set("recovery", "recreatable");
    fixture.click("Review plan");
    fixture.reviews("Add project");
    assert!(fixture.shows("Add project shop to yard default on this computer?"));
    assert!(fixture.shows("Copies https://example.org/team/shop.git into yard default."));
    // Subyard means that the project can be made again; for the user it is only added.
    assert!(fixture.shows("Yes. To go back, remove the project from the yard."));
    fixture.discard();
    fixture.unset("recovery");

    // The dialog keeps what was not used, for this yard only and never on disk.
    let entered = || {
        let widgets = fixture.widgets().into_iter();
        let rows = widgets.filter_map(|widget| widget.downcast::<adw::EntryRow>().ok());
        rows.map(|row| row.text().to_string()).collect::<Vec<_>>()
    };
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the dialog", || !entered().is_empty());
    assert_eq!(entered(), [SHOP, ""]);
    fixture.leave();
    fixture.select(2);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / lab" && fixture.connected()
    });
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the dialog", || !entered().is_empty());
    assert_eq!(entered(), ["", ""]);
    assert!(fixture.shows("It is copied to yard lab"));
    fixture.project(SHOP, "store");
    let field = fixture.find::<adw::EntryRow>();
    field.emit_by_name::<()>("entry-activated", &[]);
    fixture.reviews("Add project");
    assert!(fixture.shows("Add project store to yard lab"));
    fixture.carry_out("Add project", "Added project store to yard lab");
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the dialog", || !entered().is_empty());
    assert_eq!(entered(), ["", ""], "it is in the yard now");
    fixture.leave();
    assert!(!fixture.stored("").contains("example.org"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn what_is_lost_with_a_project_or_a_yard_is_named_before_it_goes() {
    let fixture = Fixture::open(&["default", "lab"]);
    fixture.click("Remove default-one");
    fixture.reviews("Remove project");
    assert!(fixture.shows("Deletes the files of default-one in yard default."));
    assert!(fixture.shows("No: what is deleted does not come back."));
    assert!(fixture.shows("commits that were not pushed to a Git server are lost"));
    fixture.wait("the safe answer", || fixture.safe());
    fixture.fits_folded("the plan for a project");
    fixture.discard();
    // Only a folder that the yard uses in place stays.
    fixture.yards_with(
        "yards",
        &[
            (
                "default",
                r#"{"projects": [{"projectId": "p", "name": "notes", "mode": "bind", "target": "default"}]}"#.into(),
            ),
            ("lab", "{}".into()),
        ],
    );
    fixture.refresh();
    fixture.click("Remove notes");
    fixture.reviews("Remove project");
    assert!(fixture.shows("The files of the project stay in their folder on this computer."));
    assert!(!fixture.shows("Deletes the files"));
    fixture.wait("the safe answer", || fixture.safe());
    fixture.discard();
    fixture.yards("yards", &["default", "lab"]);
    fixture.refresh();

    fixture.act("remove-yard");
    fixture.reviews("Remove yard");
    assert!(fixture.shows("Deletes yard default with everything in it."));
    assert!(fixture.shows("Its projects: default-one, default-two."));
    assert!(fixture.shows("Disconnect Herdr, VS Code and terminals from this yard first"));
    fixture.wait("the safe answer", || fixture.safe());
    fixture.fits_folded("the plan for a yard");
    // The page of a yard that vanished would say that Veranda changed nothing.
    fixture.click("Remove yard");
    fixture.wait("the removal", || fixture.shows("Removing yard default"));
    fixture.yards("yards", &["lab"]);
    fixture.set("change", "");
    fixture.wait("the page of the lost yard", || {
        fixture.shows("is no longer here")
    });
    fixture.set("finish", "");
    fixture.wait("the removed yard", || {
        fixture.shows("Removed yard default on this computer")
    });
    assert!(!fixture.shows("no longer"));
    assert_eq!(fixture.page(), "This computer");
    fixture.wait("the host", || {
        fixture.connected() && fixture.is_open("Stop lab")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn only_the_project_that_was_chosen_is_removed() {
    let fixture = Fixture::open(&["default"]);
    let listed = |projects: &[(&str, &str, &str)]| {
        let projects = projects.iter().map(|(id, name, mode)| {
            format!(
                r#"{{"projectId": "{id}", "name": "{name}", "mode": "{mode}", "target": "default"}}"#
            )
        });
        let projects: Vec<_> = projects.collect();
        let facts = format!(r#"{{"projects": [{}]}}"#, projects.join(","));
        fixture.yards_with("yards", &[("default", facts)]);
    };
    // Subyard takes a name in small and in large letters for the same one.
    listed(&[("p-1", "shop", "sync"), ("p-2", "Shop", "bind")]);
    fixture.refresh();
    fixture.set("requests", "");
    fixture.click("Remove shop");
    let twice = "two projects with this name";
    fixture.wait("the reason", || fixture.shows(twice));
    fixture.pump(Duration::from_millis(200));
    assert!(fixture.requested("operation.plan") == 0 && !fixture.is_open("Remove project"));

    let replaced = "another one has its name now";
    for (mode, said) in [
        ("sync", "Deletes the files of shop"),
        ("bind", "The files of the project stay in their folder"),
    ] {
        // Another project gets the name while the plan is read.
        listed(&[("p-1", "shop", mode)]);
        fixture.refresh();
        fixture.click("Remove shop");
        fixture.reviews("Remove project");
        assert!(fixture.shows(said));
        listed(&[("p-2", "shop", mode)]);
        fixture.set("change", "");
        fixture.wait("the other project", || {
            fixture.shows(replaced) && !fixture.is_open("Remove project")
        });
        assert!(
            fixture.shows(said),
            "it is about the project that was chosen"
        );
        fixture.fits_folded("a plan for a project that is gone");
        fixture.discard();
    }

    // The host replaces it, and the window has not heard of that. Before the plan and before its
    // execution the host is asked itself.
    let refused = |title: &str| {
        fixture.wait("the refusal", || fixture.shows(title));
        fixture.dialog_goes();
        fixture.click("Details");
        fixture.wait("its reason", || fixture.shows(replaced));
        fixture.fits_folded("a removal that was refused");
        fixture.click("Close");
        fixture.dialog_goes();
        fixture.click("Dismiss");
    };
    listed(&[("p-1", "shop", "sync")]);
    fixture.refresh();
    listed(&[("p-2", "shop", "sync")]);
    fixture.set("requests", "");
    fixture.click("Remove shop");
    refused("Not possible now: Remove project shop");
    assert_eq!(fixture.requested("operation.plan"), 0);
    listed(&[("p-1", "shop", "sync")]);
    fixture.refresh();
    fixture.click("Remove shop");
    fixture.reviews("Remove project");
    listed(&[("p-2", "shop", "sync")]);
    fixture.click("Remove project");
    refused("Not started: Remove project shop");
    assert_eq!(fixture.requested("operation.execute"), 0);

    // Review again is for the same project, not for the one that has its name by then.
    listed(&[("p-1", "shop", "sync")]);
    fixture.refresh();
    fixture.set("plan-seconds", "2");
    fixture.click("Remove shop");
    fixture.wait("the end", || fixture.is_open("Review again"));
    fixture.unset("plan-seconds");
    listed(&[("p-2", "shop", "sync")]);
    fixture.refresh();
    fixture.set("requests", "");
    fixture.click("Review again");
    fixture.wait("the reason", || fixture.shows(replaced));
    assert_eq!(fixture.requested("operation.plan"), 0);
    listed(&[("p-1", "shop", "sync")]);
    fixture.refresh();
    fixture.click("Review again");
    fixture.reviews("Remove project");
    fixture.carry_out("Remove project", "Removed project shop");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_password_removes_only_the_chosen_project_of_a_server() {
    let fixture = Fixture::open(&["default"]);
    let listed = |id: &str| {
        let project = format!(
            r#"{{"projectId": "{id}", "name": "shop", "mode": "sync", "target": "default"}}"#
        );
        let facts = format!(r#"{{"projects": [{project}]}}"#);
        fixture.yards_with("remote-yards", &[("default", facts)]);
    };
    fixture.connect();
    listed("p-1");
    fixture.select(3);
    fixture.refresh();
    let right = invented();
    fixture.asks(NO_HELPER, &[(PROMPT, &right)]);
    let label = "Administrator password of user@owner.test";
    let sent = || fixture.requested("stream operation.execute");
    fixture.click("Remove shop");
    fixture.reviews("Remove project");
    assert!(fixture.safe() && fixture.shows("Deletes the files of shop"));
    fixture.fits_folded("a removal that needs the password");
    // The server replaces the project, and the window has not heard of that.
    listed("p-2");
    fixture.click("Remove project");
    fixture.asked(label);
    fixture.answer(&right);
    fixture.wait("the refusal", || {
        fixture.shows("Failed: Remove project shop") && fixture.is_open("Review again")
    });
    assert!(fixture.shows("another one has its name now. Nothing was changed."));
    assert_eq!((sent(), fixture.requested("operation.execute")), (0, 0));
    fixture.fits_folded("a refused removal of a server");
    // The server refuses the password, and somebody else removes the project meanwhile.
    listed("p-1");
    fixture.refresh();
    fixture.press_bar("Review again");
    fixture.reviews("Remove project");
    fixture.click("Remove project");
    fixture.asked(label);
    fixture.answer(&invented());
    fixture.wait("the refusal", || {
        fixture.shows("The password is wrong, or the server asks for more than a password")
    });
    fixture.yards_with("remote-yards", &[("default", r#"{"projects": []}"#.into())]);
    fixture.refresh();
    fixture.wait("the other change", || fixture.shows("Projects: none yet"));
    assert!(fixture.shows("Failed: Remove project shop") && !fixture.shows("Removed project"));
    assert!(!fixture.shows("The host shows the result."));
    assert!(!fixture.shows("Still to do"));
    let refused = sent();
    // Another plan is for the same project, and what is left after it is told and kept.
    listed("p-1");
    fixture.refresh();
    fixture.set(
        "left",
        r#"[{"code": "host-reboot-required", "text": "reboot now"}]"#,
    );
    fixture.press_bar("Review again");
    fixture.reviews("Remove project");
    fixture.click("Remove project");
    fixture.asked(label);
    fixture.answer(&right);
    fixture.wait("the run", || {
        fixture.shows("It reports nothing before the end.")
    });
    fixture.set("finish", "");
    fixture.wait("the result", || {
        fixture.shows("Removed project shop") && fixture.shows("The host shows the result.")
    });
    let restart = "Restart user@owner.test to finish.";
    assert!(fixture.shows(restart));
    fixture.press_bar("Dismiss");
    assert!(fixture.shows("Still to do") && fixture.shows(restart));
    let executed = (sent() - refused, fixture.requested("operation.execute"));
    assert_eq!(executed, (1, 0));
    fixture.wait("the saved rest", || {
        let saved = fixture.stored("");
        saved.contains("restart-host") && !saved.contains("unknown")
    });
    fixture.nowhere(&right);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_host_that_reads_long_holds_up_no_other_host() {
    let fixture = Fixture::open(&["default"]);
    fixture.connect();
    fixture.set("hold-profiles-here", "");
    fixture.set("requests", "");
    fixture.select(0);
    fixture.wait("the long read", || fixture.requested("profile.list") > 0);
    let there = || {
        fixture.select(3);
        fixture.wait("the yard", || {
            fixture.page() == "user@owner.test / default" && fixture.connected()
        });
    };
    there();
    fixture.wait("its actions", || fixture.is_open("Stop…"));
    fixture.execute();
    fixture.click("Cancel");
    fixture.wait("the cancelled operation", || {
        fixture.root.join("unwound").exists() && fixture.shows("Cancelled")
    });
    fixture.click("Dismiss");
    fixture.execute();
    fixture.set("finish", "");
    fixture.wait("the result", || {
        fixture.shows("Stopped yard default on user@owner.test")
    });
    fixture.unset("finish");
    fixture.click("Dismiss");

    // What the page there still waits for is not lost to the page that was left.
    fixture.set("requests", "");
    fixture.select(1);
    fixture.wait("the page here", || {
        fixture.page() == "This computer / default"
    });
    fixture.set("hold-checks", "");
    there();
    let checks = |count| fixture.requested("yard.readiness") == count;
    fixture.wait("the checks there", || checks(1));
    fixture.set("requests", "");
    fixture.button("Refresh").unwrap().emit_clicked();
    fixture.wait("another page there", || {
        fixture.requested("settings.list") > 0 && fixture.connected()
    });
    fixture.pump(Duration::from_millis(300));
    fixture.unset("hold-profiles-here");
    fixture.pump(Duration::from_millis(500));
    fixture.unset("hold-checks");
    fixture.wait("the checks of the page", || {
        fixture.shows("Problems: 1 found") && !fixture.shows("being checked")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_menus_offer_what_the_host_can_plan() {
    let fixture = Fixture::open(&["default"]);
    // Without the marks of the keys.
    let menu = || fixture.menu().replace('_', "");
    assert!(menu().contains("Clean up…"));
    fixture.act("clean");
    fixture.reviews("Clean up");
    assert!(fixture.shows("No: what is deleted does not come back."));
    fixture.discard();
    // Whether there is something to clean is known only to the host.
    fixture.set(
        "refuse-plan",
        r#"{"code": "operation_steps_unsupported", "message": "no caches"}"#,
    );
    fixture.act("clean");
    fixture.wait("the answer", || {
        fixture.shows("Nothing to do: Clean up yard default")
    });
    assert!(!fixture.shows("Not possible now") && fixture.button("Details").is_none());
    fixture.click("Dismiss");
    // With a reason it is a refusal like any other.
    let reason = "Caches are used by a build";
    let refusal = format!(
        r#"{{"source": "plan", "code": "in-use", "resource": null, "text": "{reason}", "next": null, "action": null, "names": [], "repair": null}}"#
    );
    fixture.set(
        "refuse-plan",
        &format!(
            r#"{{"code": "operation_steps_unsupported", "message": "no", "data": {{"schemaVersion": 1, "refusals": [{refusal}]}}}}"#
        ),
    );
    fixture.act("clean");
    fixture.wait("the refusal", || {
        fixture.is_open("Review again") && fixture.button("Details").is_some()
    });
    assert!(!fixture.shows("Nothing to do"));
    fixture.click("Dismiss");
    fixture.unset("refuse-plan");
    let off = r#"[{"name": "sample", "effective": false}]"#;
    fixture.set("profiles", off);
    fixture.refresh();
    fixture.wait("the new menu", || !menu().contains("Clean up…"));

    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    assert!(menu().contains("Update Subyard…") && menu().contains("Finish update…"));
    assert!(!menu().contains("Remove yard…"));
    for (action, confirm, said) in [
        ("update", "Update Subyard", "Installs the newest Subyard"),
        ("finish", "Finish update", "Finish the update of Subyard on"),
    ] {
        fixture.act(action);
        fixture.reviews(confirm);
        assert!(fixture.shows(said));
        fixture.discard();
    }
    // The previous release asks for the password by the helper of Veranda.
    fixture.install("0.44.0 7");
    fixture.wait("the previous release", || {
        fixture.connected() && fixture.shows("Subyard 0.44.0: works with this Veranda")
    });
    fixture.set(
        "privilege",
        r#"{"root": "required", "authorization": "prompt"}"#,
    );
    fixture.act("update");
    fixture.wait("the plan that needs a password", || {
        fixture.shows("Needed. Veranda asks for it while the operation runs.")
    });
    assert!(fixture.is_open("Update Subyard"));
    fixture.fits_folded("a plan that needs a password");
    fixture.discard();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_result_is_what_the_host_shows_after_it() {
    let fixture = Fixture::open(&["default", "lab"]);
    // The host reports the end, and its state is not read yet.
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.wait("the operation", || fixture.shows("Stopping yard default"));
    fixture.set("hold-reads", "");
    fixture.set("finish", "");
    let checking = "Checking the result: Stop yard default";
    fixture.wait("the end", || fixture.shows(checking));
    fixture.pump(Duration::from_millis(300));
    assert!(fixture.shows(checking) && !fixture.shows(DONE));
    fixture.fits_folded("a result that is not read yet");
    fixture.unset("hold-reads");
    fixture.wait("the result", || {
        fixture.shows(DONE) && fixture.shows("The host shows the result.")
    });
    fixture.unset("finish");
    fixture.click("Dismiss");

    // The host reports the end of something that it did not do.
    fixture.yards("yards", &["default", "lab"]);
    fixture.refresh();
    fixture.set("kept", "");
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.set("finish", "");
    fixture.wait("the doubt", || {
        fixture.shows("Not confirmed: Stop yard default")
    });
    fixture.unset("finish");
    assert!(!fixture.shows(DONE));
    fixture.fits_folded("a result that is not there");
    let stopped = r#"{"state": "STOPPED"}"#.to_owned();
    fixture.yards_with("yards", &[("default", stopped), ("lab", "{}".into())]);
    fixture.click("Refresh state");
    fixture.wait("the result", || fixture.shows(DONE));
    fixture.click("Dismiss");

    // The host does not answer, which ends as such and can be asked again.
    fixture.unset("kept");
    fixture.starts_again();
    fixture.wait("the running yard", || fixture.is_open("Stop…"));
    fixture.execute();
    fixture.set("unloaded", "");
    fixture.set("finish", "");
    fixture.wait("the doubt", || {
        fixture.shows("Not confirmed: Stop yard default") && fixture.shows("could not be read")
    });
    fixture.unset("finish");
    fixture.unset("unloaded");
    fixture.click("Refresh state");
    fixture.wait("the result", || fixture.shows(DONE));
    fixture.click("Dismiss");

    // The page of another host is open: it is asked all the same.
    fixture.connect();
    fixture.starts_again();
    fixture.select(1);
    fixture.wait("the running yard", || fixture.is_open("Stop…"));
    fixture.execute();
    fixture.select(2);
    fixture.wait("the other host", || {
        fixture.page() == "user@owner.test" && fixture.connected()
    });
    fixture.set("finish", "");
    fixture.wait("the result", || {
        fixture.shows(DONE) && fixture.page() == "user@owner.test"
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_update_says_the_version_that_is_there_afterwards() {
    let fixture = Fixture::open(&["default"]);
    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    fixture.install("0.44.0 7");
    fixture.wait("the previous release", || {
        fixture.connected() && fixture.shows("Subyard 0.44.0: works with this Veranda")
    });
    // Subyard only puts itself in order first.
    fixture.set("activates", "0.44.0");
    fixture.act("update");
    fixture.reviews("Update Subyard");
    fixture.set("finish", "");
    fixture.click("Update Subyard");
    fixture.wait("the repair", || {
        fixture.shows("Repaired Subyard 0.44.0 on this computer")
    });
    fixture.unset("finish");
    assert!(fixture.shows("The update can be started now.") && !fixture.shows("Updated Subyard"));
    fixture.fits_folded("a Subyard that was only repaired");
    fixture.set("activates", "0.45.0");
    fixture.set("next-subyard", "0.45.0 7");
    fixture.wait("the next read", || fixture.connected());
    fixture.click("Update Subyard");
    fixture.wait("the plan", || fixture.button("Discard").is_some());
    fixture.wait("the button", || {
        let confirm = fixture.buttons("Update Subyard");
        confirm.iter().any(|button| button.is_sensitive())
    });
    fixture.set("finish", "");
    fixture.click("Update Subyard");
    fixture.wait("the update", || {
        fixture.shows("Updated Subyard on this computer")
            && fixture.shows("Its version is 0.45.0 now.")
    });
    fixture.unset("finish");
    fixture.click("Dismiss");

    // The host has another version afterwards than the one of the plan.
    fixture.set("activates", "0.46.0");
    fixture.set("next-subyard", "0.47.0 7");
    fixture.wait("the next read", || fixture.connected());
    fixture.dialog_goes();
    fixture.act("update");
    fixture.reviews("Update Subyard");
    let general = "Reported as done: Update Subyard on this computer";
    fixture.carry_out("Update Subyard", general);
    assert!(fixture.shows("Veranda has no way to check it."));
    fixture.fits_folded("a result that cannot be checked");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn an_interrupted_update_is_finished_from_the_page_of_its_host() {
    let fixture = Fixture::open(&["default"]);
    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.connected()
    });
    let unfinished = "its update is not finished";
    assert!(!fixture.shows(unfinished) && fixture.button("Finish update…").is_none());
    fixture.set("activates", "0.45.0");
    fixture.act("update");
    fixture.reviews("Update Subyard");
    fixture.click("Update Subyard");
    // The bar can show progress before the engine receives the execution.
    fixture.wait("the operation", || {
        fixture.shows("Updating Subyard on this computer")
            && fixture.requested("operation.execute") == 1
    });
    fixture.set("release-state", "recovering");
    fixture.set("exit", "");
    let unknown = "Outcome unknown: Update Subyard on this computer";
    fixture.wait("the unknown outcome", || fixture.shows(unknown));
    fixture.wait("the unfinished update", || {
        fixture.connected() && fixture.is_open("Finish update…")
    });
    assert!(fixture.shows(unfinished) && !fixture.shows("migrate"));
    fixture.fits_folded("an unfinished update");
    // It is known after a restart too, for the same update.
    fixture.reopen();
    fixture.wait("the unfinished update", || {
        fixture.connected() && fixture.is_open("Finish update…")
    });
    assert!(fixture.shows(unknown));
    fixture.set("requests", "");
    fixture.click("Refresh state");
    fixture.wait("another read", || {
        fixture.requested("owner.inventory") > 0 && fixture.connected()
    });
    fixture.wait("the way out", || fixture.is_open("Finish update…"));
    // Ready with another version than the planned one is not the end of that update.
    fixture.click("Finish update…");
    fixture.reviews("Finish update");
    fixture.carry_out(
        "Finish update",
        "Reported as done: Finish the update of Subyard",
    );
    assert!(fixture.shows(unknown) && !fixture.shows("This also settles"));
    fixture.click("Dismiss");
    fixture.set("release-state", "recovering");
    fixture.set("next-subyard", "0.45.0 7");
    fixture.refresh();
    fixture.wait("the way out", || fixture.is_open("Finish update…"));
    fixture.click("Finish update…");
    fixture.reviews("Finish update");
    fixture.carry_out("Finish update", "Finished the update of Subyard on");
    fixture.wait("the settled outcome", || !fixture.shows(unknown));
    assert!(fixture.shows("This also settles the update that was interrupted"));
    fixture.fits_folded("a finished update");
    fixture.wait("the page", || {
        !fixture.shows(unfinished) && fixture.button("Finish update…").is_none()
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_failure_and_a_problem_have_one_button_from_the_host() {
    let fixture = Fixture::open(&["default"]);
    let golden = |name: &str| {
        let frames = std::env::var("VERANDA_WINDOW_FRAMES").unwrap();
        let text = fs::read_to_string(format!("{frames}/{name}.json")).unwrap();
        let frame: serde_json::Value = serde_json::from_str(&text).unwrap();
        frame["error"].to_string()
    };
    // The problem of the golden answer: its app can be run.
    fixture.wait("the problem", || fixture.is_open("Run Demo…"));
    // A short name is never cut.
    let run = fixture.button("Run Demo…").unwrap();
    let label = run.child().and_downcast::<gtk::Label>().unwrap();
    assert_eq!(label.ellipsize(), gtk::pango::EllipsizeMode::None);
    fixture.fits_folded("a problem with a button");
    fixture.click("Run Demo…");
    fixture.reviews("Run Demo");
    fixture.discard();

    fixture.set("refuse-plan", &golden("error-gate-refusal"));
    fixture.click("Stop…");
    fixture.wait("the failure", || {
        fixture.shows("Not possible now: Stop yard")
    });
    fixture.unset("refuse-plan");
    fixture.click("Details");
    fixture.wait("the causes", || fixture.is_open("Start yard…"));
    assert_eq!(fixture.focus(), fixture.button("Close").map(Cast::upcast));
    assert_eq!(fixture.buttons("Finish update…").len(), 1);
    assert!(!fixture.shows("yard -Y"), "{}", fixture.text());
    fixture.fits_folded("the causes of a failure");
    // The way out can belong to the whole host.
    fixture.click("Finish update…");
    fixture.reviews("Finish update");
    assert!(fixture.shows("Finish the update of Subyard on this computer?"));
    fixture.discard();
    assert_eq!(
        fixture.page(),
        "This computer",
        "the plan is about the host"
    );
    fixture.select(1);
    fixture.wait("the yard", || {
        fixture.page() == "This computer / default" && fixture.connected()
    });

    // Something is connected to the yard.
    fixture.set("refuse-execute", &golden("error-yard-ssh-active"));
    fixture.plan("Stop…");
    fixture.click("Stop yard");
    fixture.wait("the failure", || fixture.shows("Failed: Stop yard default"));
    fixture.unset("refuse-execute");
    fixture.click("Details");
    fixture.wait("the cause", || fixture.is_open("End key access…"));
    assert!(fixture.shows("Something is still connected to yard default on this computer"));
    assert!(fixture.shows("Disconnect the yard in Herdr"));
    fixture.click("End key access…");
    fixture.reviews("End key access");
    fixture.discard();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn what_is_left_to_do_stays_until_it_is_done() {
    let fixture = Fixture::open(&["default"]);
    fixture.set(
        "left",
        r#"[{"code": "host-reboot-required", "text": "reboot now"}, {"code": "reconnect-required", "text": "x"}, {"code": "later", "text": "run yard later"}]"#,
    );
    // The new session waits, so only the one of the operation could answer.
    fixture.set("hold-open", "");
    fixture.plan("Stop…");
    fixture.set("finish", "");
    fixture.click("Stop yard");
    // What the host shows after it can only be read in the new session.
    fixture.wait("the end", || {
        fixture.shows("Checking the result: Stop yard")
    });
    fixture.unset("finish");
    fixture.wait("the rest", || fixture.shows("Still to do"));
    fixture.wait("the saved rest", || {
        fixture.stored("").contains("reconnect")
    });
    fixture.pump(Duration::from_millis(500));
    assert!(fixture.stored("").contains("reconnect"));
    let connects = "Veranda connects again to use it.";
    assert!(fixture.shows(connects));
    fixture.unset("hold-open");
    fixture.wait("the new connection", || {
        !fixture.stored("").contains("reconnect") && fixture.connected()
    });
    fixture.wait("the result", || fixture.shows(DONE));
    // The bar agrees with the page.
    assert!(!fixture.shows(connects), "{}", fixture.text());
    fixture.click("Dismiss");
    let restart = "Restart this computer to finish.";
    let unknown = "that this Veranda does not know";
    assert!(fixture.shows(restart) && fixture.shows(unknown));
    assert!(!fixture.shows("reboot now") && !fixture.shows("run yard later"));
    fixture.fits_folded("what is left to do");
    // The host has it as well, and another start of Veranda.
    fixture.select(0);
    fixture.wait("the host", || {
        fixture.page() == "This computer" && fixture.shows(restart)
    });
    fixture.reopen();
    fixture.wait("the rest", || fixture.shows(restart));
    // Only what Veranda cannot find out asks the user.
    let done = fixture.buttons("Done");
    let done: Vec<_> = done.iter().filter(|done| done.is_visible()).collect();
    assert_eq!(done.len(), 1);
    done[0].grab_focus();
    done[0].emit_clicked();
    fixture.wait("the end", || !fixture.shows(unknown));
    assert!(fixture.focus().is_some(), "the keyboard stays on the page");
    fixture.wait("the saved end", || !fixture.stored("").contains("unknown"));
    assert!(fixture.shows(restart));
    // As after a restart of the computer.
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    fixture.window().close();
    fixture.wait("the closed window", || fixture.app.windows().is_empty());
    let mut files = fs::read_dir(fixture.root.join("state")).unwrap();
    let saved = files.find_map(|file| {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).ok()?;
        text.contains(boot.trim()).then_some((path, text))
    });
    let (path, text) = saved.expect("the restart is saved with its mark");
    fs::write(path, text.replace(boot.trim(), "another-start")).unwrap();
    build_ui(
        &fixture.app,
        fixture.root.join("state"),
        Probe::from_environment(),
    );
    fixture.wait("the local owner", || fixture.connected());
    assert!(!fixture.shows("Still to do"));
    fixture.wait("the saved end", || {
        !fixture.stored("").contains("restart-host")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_taken_name_gets_a_free_one_that_can_be_changed() {
    let fixture = Fixture::open(&["default"]);
    fixture.projects(&[("Shop", "clone"), ("shop-2", "sync")]);
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the dialog", || {
        fixture.shows("It is copied to yard default")
    });
    let name = || fixture.entry(NAME).text().to_string();
    fixture.entry(GIT).set_text(SHOP);
    assert_eq!(name(), "shop-3");
    assert!(fixture.shows("a project with the name of this address already"));
    fixture.fits_folded("a proposed name");
    // Another address takes the proposal back.
    let other = "https://example.org/team/other.git";
    fixture.entry(GIT).set_text(other);
    assert_eq!(name(), "");
    fixture.entry(NAME).set_text("mine");
    fixture.entry(GIT).set_text(SHOP);
    assert_eq!(name(), "mine", "what the user wrote stays");
    // Without a name nothing is asked for that could get another one.
    fixture.entry(NAME).set_text("");
    assert!(!fixture.is_open("Review plan"));
    fixture.entry(GIT).set_text(other);
    fixture.entry(GIT).set_text(SHOP);
    fixture.click("Review plan");
    fixture.reviews("Add project");
    assert!(fixture.shows("Add project shop-3 to yard default on this computer?"));
    fixture.carry_out("Add project", "Added project shop-3 to yard default");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_password_in_an_address_is_taken_out_of_the_window() {
    let fixture = Fixture::open(&["default"]);
    let address = || fixture.entry(GIT).text().to_string();
    let open = || {
        ActionRowExt::activate(&fixture.row(ADD));
        fixture.wait("the dialog", || {
            fixture.shows("It is copied to yard default")
        });
    };
    open();
    // Letter by letter, as from a keyboard.
    let field = fixture.entry(GIT);
    let mut length = 0;
    for letter in "https://me:secret@".chars() {
        field.insert_text(&letter.to_string(), &mut length);
    }
    let said = "Remove the user name and password";
    assert_eq!(address(), "");
    assert!(fixture.shows(said) && !fixture.shows("secret"));
    // The rest of it follows.
    field.set_text("example.org/a.git");
    assert!(fixture.shows(said));
    field.set_text("");
    let text = field.delegate().and_downcast::<gtk::Text>().unwrap();
    assert!(!text.enables_undo());
    WidgetExt::activate_action(&text, "text.undo", None).ok();
    assert_eq!(address(), "", "undo brings nothing back");
    fixture.fits_folded("a refused password");
    fixture.leave();
    open();
    assert_eq!(address(), "");
    assert!(fixture.shows(said));
    // The beginning of one is not kept in a closed dialog either.
    fixture.entry(GIT).set_text("https://example.org/a.git");
    assert!(!fixture.shows(said));
    fixture.entry(GIT).set_text("https://me:sec");
    fixture.leave();
    open();
    assert_eq!(address(), "");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn long_names_of_a_host_are_cut_only_for_the_eye() {
    let fixture = Fixture::open(&["default"]);
    // Letters that no number of a machine has.
    let long = "n".repeat(128);
    let tool = format!("N{}", &long[1..]);
    fixture.set(
        "readiness",
        &format!(
            r#"[{{"kind": "resource", "profile": "sample", "name": "{long}", "state": "drift", "findings": [{{"id": "core-stopped", "reason": "x", "repair": {{"command": "{long}", "arguments": ["run"], "yard": "default"}}}}]}}]"#
        ),
    );
    fixture.projects(&[(&long, "clone"), ("two words", "bind")]);
    let cut = |name: &str| {
        let button = fixture.button(name).expect("the whole name");
        assert_eq!(button.tooltip_text().as_deref(), Some(name));
        let (needed, natural, ..) = button.measure(gtk::Orientation::Horizontal, -1);
        assert!(needed <= 120 && natural <= 320, "{needed} {natural}");
    };
    let run = format!("Run {tool}…");
    fixture.wait("the problem", || fixture.is_open(&run));
    cut(&run);
    fixture.fits_folded("long names on a page");
    fixture.click(&run);
    fixture.reviews(&format!("Run {tool}"));
    cut(&format!("Run {tool}"));
    fixture.fits_folded("long names in a plan");
    fixture.discard();
    fixture.click(&format!("Remove {long}"));
    fixture.reviews("Remove project");
    fixture.fits_folded("a long name in a plan");
    fixture.discard();
    fixture.click("Remove two words");
    fixture.reviews("Remove project");
    fixture.discard();
    fixture.set(
        "refuse-plan",
        &format!(
            r#"{{"code": "precondition-blocked", "message": "no", "data": {{"schemaVersion": 1, "refusals": [{{"source": "host", "code": "resource-conflict", "text": "no", "repair": {{"command": "integration", "arguments": ["enable", "{long}"], "yard": "default"}}}}]}}}}"#
        ),
    );
    fixture.click("Stop…");
    fixture.wait("the failure", || fixture.shows("Not possible now"));
    fixture.unset("refuse-plan");
    fixture.click("Details");
    let turn = format!("Turn on {tool}…");
    fixture.wait("the cause", || fixture.is_open(&turn));
    cut(&turn);
    fixture.fits_folded("a long name in the causes");
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_page_is_read_while_a_plan_is_made() {
    let fixture = Fixture::open(&["default", "lab"]);
    fixture.set("hold-plan", "");
    fixture.click("Stop…");
    fixture.wait("the planning", || {
        fixture.shows("The host is preparing the plan")
            && fixture.shows("Disconnect Herdr, VS Code and terminals")
    });
    fixture.set("requests", "");
    fixture.refresh();
    assert!(fixture.requested("owner.inventory") > 0);
    fixture.select(2);
    fixture.wait("the other yard", || {
        fixture.page() == "This computer / lab"
            && fixture.connected()
            && fixture.requested("settings.list") > 0
    });
    assert!(fixture.shows("The host is preparing the plan"));
    fixture.unset("hold-plan");
    fixture.wait("the plan", || fixture.button("Review").is_some());
    fixture.click("Discard");
}

impl Fixture {
    fn services(&self, state: &str) {
        let service = |id: &str, kind: &str| {
            serde_json::json!({"profile":id,"name":id,"title":id,"command":id,
 "selected":id=="herdr" && state!="off","state":state,"bringUp":"up","shutdown":"down","plannable":["up","down"],"client":{"kind":kind}})
        };
        let mut herdr = service("herdr", "ssh-machine");
        if state == "policy" {
            herdr["unsupported"] =
                serde_json::json!([{"code":"policy-disabled","text":"<i>Unavailable here</i>"}]);
        }
        if state == "new-vm" {
            herdr["selected"] = serde_json::json!(false);
        }
        if matches!(state, "vm" | "new-vm") {
            herdr["unsupported"] =
                serde_json::json!([{"code":"yard-kind","text":"<i>Container only</i>"}]);
        }
        self.set("apps",&serde_json::json!({"running":state!="stopped","resources":[herdr,service("orca","pairing-link")]}).to_string());
        self.set("readiness",r#"[{"kind":"resource","profile":"herdr","name":"herdr","state":"ready","findings":[]}]"#);
    }
    fn app_switch(&self, title: &str) -> gtk::Switch {
        self.widgets()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Switch>().ok())
            .find(|s| {
                s.ancestor(adw::ActionRow::static_type())
                    .and_downcast::<adw::ActionRow>()
                    .is_some_and(|row| row.title() == title)
            })
            .unwrap()
    }
    fn app_picture(&self, scene: &str) {
        let Some(dir) = std::env::var_os("VERANDA_APP_SHOTS") else {
            return;
        };
        let window = self.window();
        for (theme, scheme) in [
            ("light", adw::ColorScheme::ForceLight),
            ("dark", adw::ColorScheme::ForceDark),
        ] {
            adw::StyleManager::default().set_color_scheme(scheme);
            for width in [360, 1080] {
                window.set_default_size(width, 820);
                self.pump(Duration::from_millis(480));
                if scene == "attention" {
                    self.app_switch("Herdr")
                        .ancestor(gtk::ScrolledWindow::static_type())
                        .and_downcast::<gtk::ScrolledWindow>()
                        .unwrap()
                        .vadjustment()
                        .set_value(0.);
                    self.pump(Duration::from_millis(100));
                }
                let file = std::path::Path::new(&dir).join(format!("{scene}-{theme}-{width}.png"));
                assert!(std::process::Command::new("import")
                    .args(["-window", "root"])
                    .arg(file)
                    .status()
                    .unwrap()
                    .success());
            }
        }
    }
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_follow_the_service_and_review_the_loss() {
    fn check_position(toggle: &gtk::Switch, on: bool) {
        use glib::translate::{from_glib_full, ToGlibPtr};
        assert_eq!(toggle.is_active(), on);
        let expected = if on {
            gtk::ffi::GTK_ACCESSIBLE_TRISTATE_TRUE
        } else {
            gtk::ffi::GTK_ACCESSIBLE_TRISTATE_FALSE
        };
        // SAFETY: the live switch implements Accessible, Checked takes a tristate
        // and GTK returns an owned diagnostic string on mismatch, null on success.
        let error: Option<glib::GString> = unsafe {
            from_glib_full(gtk::ffi::gtk_test_accessible_check_state(
                toggle.upcast_ref::<gtk::Accessible>().to_glib_none().0,
                gtk::ffi::GTK_ACCESSIBLE_STATE_CHECKED,
                expected,
            ))
        };
        assert_eq!(error, None, "accessible checked state, expected {on}");
    }

    let f = Fixture::open(&["default"]);
    std::env::set_var(
        "PATH",
        std::env::join_paths([f.root.as_path(), std::path::Path::new("/usr/bin")]).unwrap(),
    );
    f.services("up");
    f.set("privilege", r#"{"root":"none","steps":[]}"#);
    f.set(
        "steps",
        r#"[{"consequence":"Stop the service in this yard."}]"#,
    );
    f.set("requests", "");
    f.select(1);
    f.stack().set_visible_child_name("Apps");
    f.wait("services", || {
        f.shows("Ready in this yard.") && f.shows("Lathe")
    });
    f.wait("local detection", || f.shows("Get Herdr"));
    f.fits_folded("Apps");
    f.fits_large("Apps", 0);
    f.app_picture("ready");
    let checks = f
        .widgets()
        .into_iter()
        .filter_map(|w| w.downcast::<adw::ExpanderRow>().ok())
        .find(|r| r.title().contains("could not"))
        .unwrap();
    checks.set_expanded(true);
    f.wait("unavailable check", || f.shows("Could not check"));
    let problem = f.row("Herdr on this computer");
    assert!(f.widgets().iter().any(|w| w.is_ancestor(&problem)
        && w.downcast_ref::<gtk::Image>()
            .is_some_and(|i| i.icon_name().as_deref()
                == Some(subyard_veranda::status::Icon::Attention.name()))));
    f.app_picture("checks");
    checks.set_expanded(false);
    assert_eq!(f.requested("resource.list"), 1);
    let switch = f.app_switch("Herdr");
    check_position(&switch, true);
    assert_eq!(switch.widget_name(), "Turn off Herdr");
    switch.activate();
    f.wait("the loss", || f.shows("all terminal sessions in Herdr"));
    check_position(&switch, true);
    f.discard();
    f.wait("review closed", || {
        f.dialogs() == 0 && switch.is_sensitive()
    });
    check_position(&switch, true);
    switch.activate();
    f.wait("review again", || f.shows("all terminal sessions in Herdr"));
    assert_ne!(f.focus(), f.button("Turn off").map(|b| b.upcast()));
    assert_eq!(f.requested("operation.execute"), 0);
    f.app_picture("review");
    f.click("Turn off");
    f.wait("turning off", || f.shows("Turning Herdr off in this yard"));
    f.app_picture("working");
    f.services("down");
    f.set("finish", "");
    f.wait("turned off", || f.shows("Not running in this yard."));
    check_position(&f.app_switch("Herdr"), false);
    f.wait("confirmed", || f.shows("Turned off Herdr in yard"));
    f.app_picture("not-running");
    assert!(!f.shows("The saved view cannot be used"));
    f.app_switch("Lathe").activate();
    f.wait("tool plan", || f.shows("Turn off Lathe in yard"));
    f.click("Discard");
    f.wait("discarded", || f.dialogs() == 0);
    check_position(&f.app_switch("Lathe"), true);
    f.services("stopped");
    f.yards_with("yards", &[("default", r#"{"state":"STOPPED"}"#.into())]);
    f.refresh();
    f.wait("stopped", || f.shows("Start the yard to see its apps."));
    f.app_picture("stopped");
    f.services("down");
    f.starts_again();
    f.wait("still off", || f.shows("Not running in this yard."));
    f.services("up");
    f.set("readiness",r#"[{"kind":"resource","profile":"herdr","name":"herdr","state":"drift","findings":[{"id":"linger","reason":"raw","repair":{"command":"herdr","arguments":["up"],"yard":"default"}}]}]"#);
    f.click("Check again");
    f.wait("repair", || f.button("Repair Herdr").is_some());
    let checks = f
        .widgets()
        .into_iter()
        .filter_map(|w| w.downcast::<adw::ExpanderRow>().ok())
        .find(|r| r.title().contains("problems"))
        .unwrap();
    checks.set_expanded(true);
    f.wait("second fix", || f.button("Get Herdr").is_some());
    assert_eq!(f.buttons("Repair Herdr").len(), 1);
    assert!(f.shows("Herdr on this computer"));
    f.app_picture("attention");
    checks.set_expanded(false);
    f.services("vm");
    f.yards_with("yards", &[("default", r#"{"kind":"vm"}"#.into())]);
    f.refresh();
    f.wait("unsupported", || f.shows("container yards only"));
    assert_eq!(
        f.button("Turn off Herdr").unwrap().valign(),
        gtk::Align::Center
    );
    f.app_picture("vm");
    f.services("policy");
    f.refresh();
    f.wait("host reason", || {
        f.shows("Subyard says: “<i>Unavailable here</i>”")
    });
    f.app_picture("policy");
    f.services("unknown");
    f.refresh();
    f.wait("unknown", || f.shows("cannot tell the state of this app"));
    assert!(!f
        .widgets()
        .iter()
        .any(|w| w.is::<gtk::Switch>() && w.widget_name().ends_with(" Herdr")));
    f.app_picture("unknown");
}

const CREATE_APPS: &str =
    "After the yard is created, its page Apps lists them. Turn on each app there.";
const CHOSEN_APPS: &str = "Chosen for this yard, not turned on yet: Herdr, Orca.";
const CHOSEN_HERDR: &str = "Chosen for this yard, not turned on yet: Herdr.";

fn created_yard(state: &str) -> Fixture {
    let f = Fixture::open(&["default"]);
    for file in ["herdr-app", "orca-ide"] {
        f.set(file, "#!/bin/sh\nexit 1\n");
        fs::set_permissions(f.root.join(file), fs::Permissions::from_mode(0o700)).unwrap();
    }
    f.set(
        "profiles",
        r#"[{"name":"herdr"},{"name":"orca"},{"name":"small","hasYardPreset":true}]"#,
    );
    f.services("off");
    f.select(0);
    f.refresh();
    f.set("requests", "");
    ActionRowExt::activate(&f.row("Create yard…"));
    f.wait("detected", || f.shows(CREATE_APPS));
    assert!(f.app_switch("Herdr").is_active() && f.app_switch("Orca").is_active());
    f.find::<adw::EntryRow>().set_text("other");
    if state == "renew" {
        f.app_picture("create");
    }
    f.app_switch("Orca").set_active(false);
    f.set("profiles", r#"[{"name":"herdr"}]"#);
    f.set("change", "");
    f.wait("Orca no longer offered", || !f.shows("Orca"));
    f.set(
        "profiles",
        r#"[{"name":"herdr"},{"name":"orca"},{"name":"small","hasYardPreset":true}]"#,
    );
    f.set("change", "");
    f.wait("Orca offered again", || f.shows("Orca"));
    assert!(!f.app_switch("Orca").is_active());
    f.app_switch("Orca").set_active(true);

    let stopped = state == "stopped";
    if stopped {
        f.app_switch("Orca").set_active(false);
    }
    let renew = state == "renew";
    if renew {
        f.set("plan-seconds", "2");
    }
    f.click("Review plan");
    f.wait("creation", || {
        f.shows("Create yard other on this computer?")
    });
    assert_eq!(f.requested("operation.plan"), 1);
    if renew {
        f.unset("plan-seconds");
        f.wait("expiry", || f.button("Review again").is_some());
        f.click("Review again");
        f.wait("renewed", || f.is_open("Create yard"));
    }
    f.click("Create yard");
    f.wait("sent", || f.requested("operation.execute") == 1);
    let mut yard = yard_id('2');
    match state {
        "stopped" => {
            f.services("stopped");
            yard.insert_str(1, r#""state":"STOPPED","#);
        }
        "vm" => {
            f.services("new-vm");
            yard.insert_str(1, r#""kind":"vm","#);
        }
        "missing" => f.set("apps", "{}"),
        "frozen" => yard.insert_str(1, r#""state":"FROZEN","#),
        "unread" | "replace" | "dismiss" => f.set("unloaded", ""),
        _ => {}
    }
    yard.insert_str(1, r#""projects":[],"#);
    f.yards_with("yards", &[("default", "{}".into()), ("other", yard)]);
    f.set("finish", "");
    if matches!(state, "unread" | "replace" | "dismiss") {
        f.wait("unread creation", || {
            f.shows("Not confirmed") && f.shows("could not be read")
        });
        assert!(!f.shows(CHOSEN_APPS));
        f.unset("unloaded");
        if state == "dismiss" {
            f.press_bar("Dismiss");
            f.refresh();
            f.select(2);
            f.stack().set_visible_child_name("Apps");
        } else if state == "replace" {
            f.refresh();
            ActionRowExt::activate(&f.row("Create yard…"));
            f.wait("choices", || f.shows(CREATE_APPS));
            f.find::<adw::EntryRow>().set_text("lab");
            f.click("Review plan");
            f.wait("second yard", || {
                f.shows("Create yard lab on this computer")
            });
            f.discard();
            f.wait("closed", || f.dialogs() == 0);
            f.select(2);
            f.stack().set_visible_child_name("Apps");
        } else {
            f.click("Refresh state");
        }
    }
    let notice = if stopped { CHOSEN_HERDR } else { CHOSEN_APPS };
    f.wait("chosen apps", || {
        f.dialogs() == 0 && f.shows(notice) && f.requested("resource.list") > 0
    });
    assert_eq!(
        f.requested("operation.plan"),
        if renew || state == "replace" { 2 } else { 1 }
    );
    assert_eq!(f.requested("operation.execute"), 1);
    f
}
fn ask_for_herdr(f: &Fixture) {
    f.wait("switch", || {
        f.shows("Not set up in this yard.")
            && f.app_switch("Herdr").is_mapped()
            && f.app_switch("Herdr").is_sensitive()
    });
    f.app_switch("Herdr").activate();
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_are_reviewed_separately_after_creation() {
    let f = created_yard("renew");
    f.wait("running", || f.shows("Not set up in this yard."));
    f.app_picture("notice");
    ask_for_herdr(&f);
    f.wait("review", || f.is_open("Set up and start Herdr"));
    assert_eq!(f.requested("operation.plan"), 3);
    assert_eq!(f.requested("operation.execute"), 1);
    f.services("up");
    f.click("Set up and start Herdr");
    f.wait("only Orca left", || {
        f.shows("Chosen for this yard, not turned on yet: Orca.")
            && f.shows("Turned on Herdr in yard")
    });
    assert_eq!(f.requested("operation.plan"), 3);
    f.click("Dismiss notice");
    f.refresh();
    assert!(!f.shows("Chosen for this yard"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_choices_after_refreshing_creation() {
    let f = created_yard("unread");
    assert!(f.shows("Created yard other"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_choices_after_a_refused_plan() {
    let f = created_yard("running");
    f.set("refuse-plan", r#"{"code":"plan_stale","message":"stale"}"#);
    ask_for_herdr(&f);
    f.wait("refusal", || f.is_open("Review again"));
    assert!(f.shows(CHOSEN_APPS) && !f.app_switch("Orca").is_active());
    f.unset("refuse-plan");
    f.click("Review again");
    f.wait("another review", || f.is_open("Set up and start Herdr"));
    f.discard();
    f.refresh();
    f.wait("unchanged", || {
        f.dialogs() == 0 && f.shows(CHOSEN_APPS) && f.app_switch("Orca").is_sensitive()
    });
    assert!(!f.app_switch("Orca").is_active());
    assert_eq!(f.requested("operation.execute"), 1);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_choices_after_dismissing_creation() {
    let f = created_yard("running");
    assert!(f.shows("Created yard other"));
    f.wait("ready", || f.shows("Not set up in this yard."));
    f.press_bar("Dismiss");
    f.refresh();
    assert!(f.shows(CHOSEN_APPS));
    assert_eq!(f.requested("operation.plan"), 1);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_never_open_after_leaving_creation() {
    let f = Fixture::open(&["default"]);
    f.set("herdr-app", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(f.root.join("herdr-app"), fs::Permissions::from_mode(0o700)).unwrap();
    f.set("profiles", r#"[{"name":"herdr"}]"#);
    f.services("off");
    f.select(0);
    f.refresh();
    f.set("requests", "");
    ActionRowExt::activate(&f.row("Create yard…"));
    f.wait("detected", || f.shows(CREATE_APPS));
    f.find::<adw::EntryRow>().set_text("other");
    f.click("Review plan");
    f.wait("creation", || {
        f.shows("Create yard other on this computer?")
    });
    f.click("Create yard");
    f.wait("sent", || f.requested("operation.execute") == 1);
    f.select(1);
    f.yards_with(
        "yards",
        &[
            ("default", "{}".into()),
            ("other", yard_id('2').replacen('{', r#"{"projects":[],"#, 1)),
        ],
    );
    f.set("finish", "");
    f.wait("created", || f.shows("The host shows the result."));
    f.refresh();
    assert_eq!(f.requested("operation.plan"), 1);
    assert_eq!(f.dialogs(), 0);
    f.stack().set_visible_child_name("Apps");
    f.wait("original yard", || f.shows("Not set up in this yard."));
    assert!(!f.shows(CHOSEN_HERDR));
    f.select(2);
    f.stack().set_visible_child_name("Apps");
    f.wait("choices on return", || {
        f.shows(CHOSEN_HERDR) && f.dialogs() == 0
    });
    assert_eq!(f.requested("operation.plan"), 1);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_stay_in_environments_without_a_resource_list() {
    let f = Fixture::open(&["default"]);
    f.set("profiles", r#"[{"name":"herdr"},{"name":"orca"}]"#);
    f.install("0.43.0 7 resource-list-v1");
    f.environments();
    f.stack().set_visible_child_name("Environments");
    f.wait("both profiles", || {
        ["herdr", "orca"].iter().all(|profile| {
            f.widgets().iter().any(|w| {
                w.downcast_ref::<adw::ActionRow>().is_some_and(|r| {
                    r.title() == *profile
                        && r.activatable_widget()
                            .is_some_and(|child| child.is::<gtk::CheckButton>())
                })
            })
        })
    });
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_focus_checks_and_read_again_on_return() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.set("requests", "");
    f.stack().set_visible_child_name("Apps");
    f.wait("services", || {
        f.shows("Ready in this yard.") && f.shows("Get Herdr")
    });
    let checks = f
        .widgets()
        .into_iter()
        .filter_map(|w| w.downcast::<adw::ExpanderRow>().ok())
        .find(|r| r.title().contains("could not"))
        .unwrap();
    checks.set_expanded(true);
    f.wait("check", || f.shows("Could not check"));
    let switch = f.app_switch("Herdr");
    assert!(switch.grab_focus());
    let scroll = switch
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap()
        .vadjustment();
    f.pump(Duration::from_millis(300));
    scroll.set_value(20.);
    let position = scroll.value();
    for event in [true, false] {
        let n = f.requested("resource.list");
        if event {
            f.set("change", "");
        } else {
            f.button("Check again").unwrap().emit_clicked();
        }
        f.wait("fresh apps", || {
            f.requested("resource.list") > n && !f.shows("earlier results") && switch.is_sensitive()
        });
        assert_eq!(switch, f.app_switch("Herdr"));
        assert!(checks.is_expanded());
        assert_eq!(f.focus(), Some(switch.clone().upcast()));
        assert!((scroll.value() - position).abs() < 1.);
    }
    f.stack().set_visible_child_name("Overview");
    f.services("off");
    f.set("hold-apps", "");
    f.stack().set_visible_child_name("Apps");
    f.wait("earlier results", || {
        f.shows("These are earlier results. Checking again")
    });
    f.unset("hold-apps");
    f.wait("new result", || {
        !f.shows("earlier results") && !switch.is_active()
    });
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_follow_creation_after_enter_password() {
    let f = Fixture::open(&["default"]);
    f.set("herdr-app", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(f.root.join("herdr-app"), fs::Permissions::from_mode(0o700)).unwrap();
    f.set("profiles", r#"[{"name":"herdr"}]"#);
    f.services("off");
    f.connect();
    let right = invented();
    f.asks(NO_HELPER, &[(PROMPT, &right)]);
    f.unset("privilege");
    ActionRowExt::activate(&f.row("Create yard…"));
    f.wait("choices", || f.shows(CREATE_APPS));
    f.find::<adw::EntryRow>().set_text("other");
    f.click("Review plan");
    f.click("Create yard");
    f.wait("refusal", || f.is_open("Enter password"));
    f.refresh();
    f.press_bar("Enter password");
    f.wait("another review", || f.button("Create yard").is_some());
    f.click("Create yard");
    f.asked("Administrator password of user@owner.test");
    f.yards_with(
        "remote-yards",
        &[("default", "{}".into()), ("other", yard_id('2'))],
    );
    f.set("finish", "");
    f.answer(&right);
    f.wait("chosen app", || f.shows(CHOSEN_HERDR) && f.dialogs() == 0);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_verify_a_switch_once_after_leaving() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.stack().set_visible_child_name("Apps");
    f.wait("running", || f.shows("Ready in this yard."));
    f.wait("enabled Herdr switch", || {
        f.app_switch("Herdr").is_sensitive() && f.app_switch("Herdr").is_mapped()
    });
    f.app_switch("Herdr").activate();
    f.click("Turn off");
    f.wait("in progress", || {
        f.shows("Turning Herdr off in this yard") && f.dialogs() == 0
    });
    f.pump(Duration::from_millis(300));
    let before = app_positions(&f);
    f.set("hold-apps", "");
    f.set("requests", "");
    f.services("down");
    f.set("finish", "");
    f.wait("read started", || f.requested("resource.list") == 1);
    f.pump(Duration::from_millis(250));
    assert!(f.shows("Checking again") && f.shows("Orca needs a server") && f.shows("Get VS Code"));
    assert_eq!(before, app_positions(&f));
    assert!(!f.app_switch("Lathe").is_sensitive());
    f.app_picture("checking");
    f.stack().set_visible_child_name("Overview");
    f.unset("hold-apps");
    f.wait("confirmed elsewhere", || {
        f.shows("Turned off Herdr in yard")
    });
    assert_eq!(f.requested("resource.list"), 1);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_do_not_confirm_a_repair_just_because_the_service_is_up() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.set("readiness",r#"[{"kind":"resource","profile":"herdr","name":"herdr","state":"drift","findings":[{"id":"linger","reason":"raw","repair":{"command":"herdr","arguments":["up"],"yard":"default"}}]}]"#);
    f.stack().set_visible_child_name("Apps");
    f.refresh();
    f.click("Repair Herdr");
    f.click("Set up and start Herdr");
    f.set("finish", "");
    f.wait("unresolved repair", || {
        f.shows("Reported as done") && f.shows("Herdr stops when the last session ends")
    });
    assert!(!f.shows("Turned on Herdr in yard"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_refresh_a_denied_start_after_the_last_attempt() {
    let f = Fixture::open(&["default"]);
    f.services("down");
    f.stack().set_visible_child_name("Apps");
    f.wait("off", || {
        f.shows("Checks on this computer") && f.shows("Herdr")
    });
    f.wait("enabled Herdr switch", || {
        f.app_switch("Herdr").is_sensitive() && f.app_switch("Herdr").is_mapped()
    });
    f.app_switch("Herdr").activate();
    f.click("Set up and start Herdr");
    f.wait("starting", || f.shows("Setting up Herdr in this yard"));
    f.stack().set_visible_child_name("Overview");
    f.set("requests", "");
    f.set("finish", "");
    f.wait("checking", || {
        f.requested("resource.list") >= 2 && f.shows("Checking the result")
    });
    f.wait("denied", || f.shows("Not confirmed"));
    assert_eq!(f.requested("resource.list"), 6);
    f.services("up");
    f.set("hold-apps", "");
    f.click("Refresh state");
    f.wait("fresh check", || {
        f.requested("resource.list") == 7 && f.shows("Checking the result")
    });
    f.unset("hold-apps");
    f.wait("confirmed", || f.shows("Turned on Herdr in yard"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_stop_showing_a_read_after_the_host_fails() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.stack().set_visible_child_name("Apps");
    f.wait("up", || f.shows("Ready in this yard."));
    f.stack().set_visible_child_name("Overview");
    f.set("requests", "");
    f.set("hold-apps", "");
    f.stack().set_visible_child_name("Apps");
    f.wait("checking", || {
        f.shows("Checking again") && f.requested("resource.list") == 1
    });
    f.set("unloaded", "");
    f.button("Refresh").unwrap().emit_clicked();
    f.wait("failed", || f.shows("This is what was last seen."));
    f.unset("hold-apps");
    f.wait("finished", || {
        f.shows("These are earlier results.") && !f.shows("Checking again")
    });
}

fn earlier_after_completion(stop: bool) {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.stack().set_visible_child_name("Apps");
    f.wait("ready", || f.shows("Ready in this yard."));
    let progress = if stop {
        f.stack().set_visible_child_name("Overview");
        f.execute();
        f.stack().set_visible_child_name("Apps");
        "Changing…"
    } else {
        f.wait("enabled", || {
            let switch = f.app_switch("Herdr");
            switch.is_active() && switch.is_sensitive()
        });
        // Send the change directly, without waiting for the switch animation.
        f.app_switch("Herdr").set_active(false);
        f.click("Turn off");
        "Turning Herdr off in this yard…"
    };
    f.wait("operation", || {
        f.shows(progress) && !f.shows("earlier results") && f.dialogs() == 0
    });
    f.pump(Duration::from_millis(300));
    let switches = || {
        f.widgets()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Switch>().ok())
            .map(|switch| {
                let scroll = switch.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
                (
                    switch.widget_name(),
                    switch.is_active(),
                    switch.compute_bounds(&scroll).unwrap().y().round() as i32,
                )
            })
            .collect::<Vec<_>>()
    };
    let before = switches();
    assert!(!before.is_empty());
    f.set("unloaded", "");
    f.set("finish", "");
    f.wait("failed inventory", || {
        f.shows("This is what was last seen.") && f.shows("Not confirmed")
    });
    f.pump(Duration::from_millis(350));
    assert!(f.shows("These are earlier results."));
    assert!(
        !f.shows("Checking again") && !f.shows(progress),
        "{}",
        f.text()
    );
    assert!(f.shows("State not checked."));
    assert_eq!(before, switches());
    assert!(f
        .widgets()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Switch>().ok())
        .all(|switch| !switch.is_sensitive()));
    f.unset("unloaded");
    f.refresh();
    f.wait("new reading", || {
        f.shows("Ready in this yard.")
            && !f.shows("earlier results")
            && !f.shows("State not checked.")
    });
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_finish_turning_off_even_if_inventory_fails() {
    earlier_after_completion(false);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_finish_changing_even_if_inventory_fails() {
    earlier_after_completion(true);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_label_earlier_results_in_the_saved_report() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.stack().set_visible_child_name("Apps");
    f.wait("ready", || f.shows("Ready in this yard."));
    f.set("hold-apps", "");
    f.button("Check again").unwrap().emit_clicked();
    let status = "These are earlier results. Checking again…";
    f.wait("checking", || f.shows(status));
    let path = f.root.join("apps.txt");
    std::env::set_var("VERANDA_TEST_APP_REPORT", &path);
    f.click("Save report");
    f.wait("saved report", || {
        fs::read_to_string(&path).is_ok_and(|s| s.contains("Herdr"))
    });
    f.unset("hold-apps");
    let report = fs::read_to_string(path).unwrap();
    assert_eq!(report.lines().next(), Some(status));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_start_before_one_app() {
    let f = created_yard("stopped");
    f.wait("manual start", || {
        f.shows("Start the yard to see its apps.") && f.is_open("Start yard")
    });
    assert_eq!(f.requested("operation.plan"), 1);
    assert!(f.shows(CHOSEN_HERDR));
    f.app_picture("create-stopped");
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_name_skipped_apps() {
    let f = created_yard("vm");
    f.wait("unsupported", || {
        f.shows("Herdr works with container yards only.")
    });
    assert_eq!(f.requested("operation.plan"), 1);
    assert!(f.shows(CHOSEN_APPS));
    f.app_picture("notice-vm");
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_explain_unreadable_apps() {
    let f = created_yard("missing");
    f.wait("unreadable list", || {
        f.shows("does not understand the answer")
    });
    assert!(f.shows(CHOSEN_APPS));
    assert_eq!(f.requested("operation.plan"), 1);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_renew_between_on_and_off() {
    let f = Fixture::open(&["default"]);
    f.services("off");
    f.stack().set_visible_child_name("Apps");
    f.wait("off", || f.shows("Not set up in this yard."));
    f.wait("enabled Herdr switch", || {
        f.app_switch("Herdr").is_sensitive() && f.app_switch("Herdr").is_mapped()
    });
    f.app_switch("Herdr").activate();
    f.click("Set up and start Herdr");
    f.wait("starting", || f.shows("Setting up Herdr in this yard"));
    f.services("up");
    f.set("finish", "");
    f.wait("ready", || {
        f.shows("Turned on Herdr in yard")
            && f.shows("Ready in this yard.")
            && f.app_switch("Herdr").is_sensitive()
    });
    f.wait("enabled Herdr switch", || {
        f.app_switch("Herdr").is_sensitive() && f.app_switch("Herdr").is_mapped()
    });
    f.app_switch("Herdr").activate();
    f.services("down");
    f.click("Turn off");
    f.wait("off again", || f.shows("Turned off Herdr in yard"));
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_resume_checks_after_dismiss() {
    std::env::set_var("VERANDA_SLOW_RETRY", "1");
    let f = Fixture::open(&["default"]);
    f.services("down");
    f.stack().set_visible_child_name("Apps");
    f.wait("off", || f.shows("Not running in this yard."));
    f.wait("enabled Herdr switch", || {
        f.app_switch("Herdr").is_sensitive() && f.app_switch("Herdr").is_mapped()
    });
    f.app_switch("Herdr").activate();
    f.click("Set up and start Herdr");
    f.wait("starting", || f.shows("Setting up Herdr in this yard"));
    f.set("requests", "");
    f.set("outdated", "");
    f.set("finish", "");
    f.wait("retry", || {
        f.requested("resource.list") > 0
            && f.shows("Checking the result")
            && f.shows("Not running in this yard.")
    });
    f.pump(Duration::from_millis(450));
    let before = f.requested("yard.readiness");
    f.click("Dismiss");
    f.wait("page check", || f.requested("yard.readiness") > before);
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_place_actions_and_details_in_the_wide_rows() {
    let f = created_yard("running");
    let window = f.window();
    window.set_default_size(1080, 780);
    f.wait("details", || {
        f.shows("Orca needs a server") && f.shows("Get VS Code")
    });
    f.pump(Duration::from_millis(300));
    let notice = f
        .labels()
        .into_iter()
        .find(|l| l.text() == CHOSEN_APPS)
        .unwrap()
        .compute_bounds(&window)
        .unwrap();
    let dismiss = f
        .button("Dismiss notice")
        .unwrap()
        .compute_bounds(&window)
        .unwrap();
    assert!(
        notice.x() + notice.width() <= dismiss.x() && dismiss.y() < notice.y() + notice.height()
    );
    assert!(f
        .row("Orca")
        .subtitle()
        .unwrap()
        .contains("\nOrca needs a server"));
    assert!(f
        .button("Get VS Code")
        .unwrap()
        .is_ancestor(&f.row("VS Code")));
}

// X11 without a compositor includes the frame in the requested size.
fn window_frame(window: &gtk::Window) -> i32 {
    window.default_size().0
        - window
            .first_child()
            .unwrap()
            .compute_bounds(window)
            .unwrap()
            .width() as i32
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_button_focus_across_the_breakpoint() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.set("readiness",r#"[{"kind":"resource","profile":"herdr","name":"herdr","state":"drift","findings":[{"id":"linger","reason":"raw","repair":{"command":"herdr","arguments":["up"],"yard":"default"}}]}]"#);
    let window = f.window();
    window.set_default_size(1080, 780);
    f.stack().set_visible_child_name("Apps");
    f.refresh();
    f.wait("repair", || f.is_open("Repair Herdr"));
    let checks = f
        .widgets()
        .into_iter()
        .filter_map(|w| w.downcast::<adw::ExpanderRow>().ok())
        .find(|r| r.title().contains("problems"))
        .unwrap();
    checks.set_expanded(true);
    f.wait("check action", || f.is_open("Get Herdr"));
    let switch = f.app_switch("Herdr");
    let split = f.find::<adw::NavigationSplitView>();
    let frame = window_frame(&window);
    let settings = gtk::Settings::default().unwrap();
    let usual = settings.gtk_xft_dpi();
    for (name, title) in [
        ("Repair Herdr", "Herdr"),
        ("Get Herdr", "Herdr on this computer"),
    ] {
        let button = f.button(name).unwrap();
        let row = f.row(title);
        assert!(button.grab_focus());
        for (width, large) in [
            (640, false),
            (641, false),
            (641, true),
            (360, false),
            (1080, false),
        ] {
            settings.set_gtk_xft_dpi(if large { 2 * 96 * 1024 } else { usual });
            let narrow = width <= 640 || large;
            window.set_default_size(width + frame, 780);
            f.wait("breakpoint", || split.is_collapsed() == narrow);
            f.pump(Duration::from_millis(300));
            assert_eq!(
                f.focus(),
                Some(button.clone().upcast()),
                "{name} at {width}"
            );
            assert_eq!(button.widget_name(), name);
            assert_eq!(button.is_ancestor(&row), !narrow);
            assert_eq!(switch.widget_name(), "Turn off Herdr");
            if width == 641 {
                row.set_title(&"Long application name ".repeat(6));
                row.set_subtitle(&"A long explanation that wraps. ".repeat(5));
                f.pump(Duration::from_millis(250));
                if !large {
                    f.fits("long app row");
                }
                for part in [button.upcast_ref::<gtk::Widget>(), switch.upcast_ref()] {
                    let rect = part.compute_bounds(&split).unwrap();
                    assert!(rect.x() >= 0. && rect.x() + rect.width() <= split.width() as f32);
                    assert!(
                        rect.width() >= part.measure(gtk::Orientation::Horizontal, -1).0 as f32
                    );
                }
                if !narrow && title == "Herdr" {
                    let place = button.compute_bounds(&row).unwrap();
                    assert!(place.x() + place.width() <= switch.compute_bounds(&row).unwrap().x());
                }
            }
        }
    }
}

#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_stay_in_place_while_starting() {
    let f = Fixture::open(&["default"]);
    f.window().set_default_size(1080, 780);
    f.services("stopped");
    f.yards_with("yards", &[("default", r#"{"state":"STOPPED"}"#.into())]);
    f.refresh();
    f.stack().set_visible_child_name("Apps");
    f.wait("start", || {
        f.buttons("Start yard").len() == 3 && f.is_open("Start yard")
    });
    let window = f.window();
    let frame = window_frame(&window);
    let positions = || {
        [641, 1080].map(|width| {
            window.set_default_size(width + frame, 780);
            f.pump(Duration::from_millis(300));
            assert!(!f.find::<adw::NavigationSplitView>().is_collapsed());
            ["Herdr", "Orca", "VS Code", "Lathe"].map(|name| {
                let row = f.row(name);
                let scroll = row.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
                row.compute_bounds(&scroll).unwrap().y().round() as i32
            })
        })
    };
    let before = positions();
    f.click("Start yard");
    let confirm = || {
        f.buttons("Start yard")
            .into_iter()
            .find(|b| b.ancestor(adw::Dialog::static_type()).is_some() && b.is_sensitive())
    };
    f.wait("start review", || confirm().is_some());
    confirm().unwrap().emit_clicked();
    f.wait("starting", || {
        f.dialogs() == 0 && f.shows("The yard is starting…")
    });
    assert_eq!(before, positions());
    assert!(f.buttons("Start yard").is_empty());
}
fn app_positions(f: &Fixture) -> [i32; 3] {
    ["Herdr", "Orca", "Lathe"].map(|name| {
        let switch = f.app_switch(name);
        let scroll = switch.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        switch.compute_bounds(&scroll).unwrap().y().round() as i32
    })
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_hold_their_places_during_refresh() {
    let f = Fixture::open(&["default"]);
    f.services("up");
    f.stack().set_visible_child_name("Apps");
    f.wait("up", || {
        f.shows("Ready in this yard.") && f.shows("Get Herdr")
    });
    f.pump(Duration::from_millis(400));
    let before = app_positions(&f);
    f.set("hold-apps", "");
    f.button("Check again").unwrap().emit_clicked();
    f.wait("checking", || f.shows("Checking again"));
    f.pump(Duration::from_millis(300));
    assert_eq!(before, app_positions(&f));
    assert!(f.shows("Get Herdr") && !f.app_switch("Herdr").is_sensitive());
    assert!(!f.button("Get Herdr").unwrap().is_sensitive());
    assert!(f
        .labels()
        .iter()
        .any(|label| label.text().contains("Orca needs a server") && label.is_sensitive()));
    f.unset("hold-apps");
    f.wait("ready", || !f.shows("earlier results"));
    f.pump(Duration::from_millis(250));
    assert_eq!(before, app_positions(&f));
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_choices_when_another_plan_replaces_creation() {
    let f = created_yard("replace");
    assert!(f.shows(CHOSEN_APPS));
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_wait_for_a_fresh_list_after_dismissal() {
    let f = created_yard("dismiss");
    assert!(f.shows(CHOSEN_APPS));
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_keep_choices_in_an_unknown_yard_state() {
    let f = created_yard("frozen");
    assert!(f.shows("Reported as done"));
}
#[test]
#[ignore = "requires a private X11 display"]
fn apps_of_a_yard_are_not_offered_at_creation_without_the_function() {
    let f = Fixture::open(&["default"]);
    f.set("herdr-app", "#!/bin/sh\nexit 1\n");
    fs::set_permissions(f.root.join("herdr-app"), fs::Permissions::from_mode(0o700)).unwrap();
    f.set(
        "profiles",
        r#"[{"name":"herdr"},{"name":"small","hasYardPreset":true}]"#,
    );
    f.install("0.43.0 7 resource-list-v1");
    f.select(0);
    f.refresh();
    ActionRowExt::activate(&f.row("Create yard…"));
    f.wait("dialog", || f.shows("Review plan"));
    f.find::<adw::EntryRow>().set_text("other");
    f.wait("usable", || f.is_open("Review plan"));
    f.pump(Duration::from_millis(400));
    assert!(!f.shows(CREATE_APPS) && !f.shows("Apps for the new yard") && !f.shows("Herdr"));
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn veranda_update_waits_for_a_choice_and_remembers_it() {
    let fixture = Fixture::open(&["default"]);
    let window = fixture.window();
    let press = |action| WidgetExt::activate_action(&window, action, None).unwrap();
    press("window.automatic");
    fixture.wait("automatic checks off", || {
        fixture.stored("desktop").contains("\"disabled\":true")
    });
    press("window.unpackaged");
    fixture.wait("manual update", || {
        fixture.button("Open the release page").is_some()
    });
    assert!(fixture.button("Download and install").is_none());
    fixture.click("Later");
    fixture.wait("page closed", || fixture.button("Later").is_none());
    press("window.example");
    fixture.fits_folded("update question");
    fixture.click("Later");
    fixture.wait("question closed", || fixture.button("Later").is_none());
    assert!(!fixture.stored("desktop").contains("1.2.3"));
    press("window.example");
    fixture.click("Skip this version");
    fixture.wait("the skipped version", || {
        fixture.stored("desktop").contains("1.2.3")
    });
}

pub(crate) fn update_examples(
    group: &gio::SimpleActionGroup,
    show: impl Fn(&str, &str, u64, bool) + 'static + Clone,
) {
    for (name, install) in [("example", true), ("unpackaged", false)] {
        let action = gio::SimpleAction::new(name, None);
        let show = show.clone();
        action.connect_activate(move |_, _| {
            show(
                "1.2.3",
                "Save settings for several yards at once.",
                12_400_000,
                install,
            )
        });
        group.add_action(&action);
    }
}

/// An environment with a connection as a released Subyard describes it, and what its yard has.
const GITHUB: &str = r#"{"selected": false, "requested": false, "effective": false, "convergence": "unknown",
    "mode": "off", "setup": {"title": "GitHub App", "instructions": ["Create a GitHub App and install it for your repositories."],
    "fields": [{"name": "app_id", "label": "App ID", "kind": "numeric-string"},
               {"name": "installation_id", "label": "Installation ID", "kind": "positive-integer"}]}}"#;
const SECRET: &str = "Secret value";

impl Fixture {
    /// A host that takes values to store.
    fn that_stores(yards: &[&str]) -> Self {
        let fixture = Self::open(yards);
        fixture.set("stores", "");
        fixture.set("github", GITHUB);
        fixture.install("0.44.0 7");
        fixture
    }
    fn secrets(&self) {
        self.select(0);
        self.stack().set_visible_child_name("Keys and secrets");
        self.wait("the secrets", || {
            self.shows("example-token") && self.is_open("Add secret…")
        });
    }
    fn github(&self) {
        self.select(1);
        self.stack().set_visible_child_name("Environments");
        self.wait("the connection", || self.shows("GitHub connection"));
    }
    /// The digest of the value that the host got.
    fn received(&self) -> Option<String> {
        fs::read_to_string(self.root.join("received")).ok()
    }
    /// A file of the user with a value, outside of everything that Veranda writes.
    fn file_with(&self, value: &str) -> PathBuf {
        let path = std::env::temp_dir().join("token.txt");
        fs::write(&path, value).unwrap();
        path
    }
    fn choose(&self, file: &std::path::Path) {
        crate::window::password::CHOSEN.set(Some(file.into()));
        self.click("Choose file…");
    }
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_secret_is_named_reviewed_and_then_entered_once() {
    let (right, other) = (invented(), invented());
    let fixture = Fixture::that_stores(&["default"]);
    fixture.secrets();
    fixture.click("Add secret…");
    fixture.wait("the form", || {
        fixture.shows("It is stored on this computer.")
    });
    assert!(!fixture.is_open("Review plan"));
    fixture.find::<adw::EntryRow>().set_text("API_TOKEN");
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.reviews("Enter value…");
    for text in [
        "Add secret API_TOKEN on this computer?",
        "This computer can read the value.",
        "example-build can read the value.",
        "You enter it after you confirm this plan.",
    ] {
        assert!(fixture.shows(text), "{text}: {}", fixture.text());
    }
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    assert!(fixture.shows("API_TOKEN, to be stored on this computer."));
    assert!(
        fixture.stored("desktop").contains("unknown"),
        "saved before"
    );
    fixture.leave_password();
    fixture.wait("the end", || {
        fixture.shows("You cancelled the dialog for the value. Nothing was changed.")
    });
    assert_eq!(fixture.received(), None);

    fixture.press_bar("Review again");
    fixture.reviews("Enter value…");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.answer(&right);
    fixture.wait("the run", || fixture.shows("The host stores the value"));
    fixture.set("finish", "");
    fixture.wait("the result", || {
        fixture.shows("Added secret API_TOKEN on this computer")
            && fixture.shows("The host shows the result.")
    });
    fixture.wait("its row", || fixture.shows("API_TOKEN"));
    assert_eq!(fixture.received(), Some(digest(&right)));
    assert_eq!(fixture.requested("stream operation.execute"), 1);
    fixture.nowhere(&right);

    // Another value takes the place of the first. Its name comes from the list.
    fixture.press_bar("Dismiss");
    fixture.wait("the list", || fixture.is_open("Replace API_TOKEN"));
    fixture.click("Replace API_TOKEN");
    fixture.reviews("Enter value…");
    assert!(fixture.shows("Replace secret API_TOKEN on this computer?"));
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.answer(&other);
    fixture.wait("the result", || {
        fixture.shows("Replaced secret API_TOKEN on this computer")
            && fixture.shows("The host shows the result.")
    });
    assert_eq!(fixture.received(), Some(digest(&other)));
    fixture.nowhere(&other);
    fixture.nowhere(&right);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_replaced_secret_is_put_in_use_with_a_plan_of_its_own() {
    let fixture = Fixture::that_stores(&["default"]);
    fixture.secrets();
    assert!(fixture.button("Put example-token in use").is_none());
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../contract/yard-rpc/v1/fixtures/credential-status.json"
    );
    let text = fs::read_to_string(path).unwrap();
    let mut listed = serde_json::from_str::<serde_json::Value>(&text).unwrap()["result"].take();
    listed["credentials"][0]["consumer"] = "github-app-key".into();
    listed["credentials"][0]["zone"] = "global".into();
    fixture.set("credentials", &listed.to_string());
    fixture.set("finish", "");
    fixture.refresh();
    fixture.wait("what uses it", || {
        fixture.shows("stored · used by GitHub access")
            && fixture.is_open("Put example-token in use")
    });
    let file = fixture.file_with(&invented());
    fixture.click("Replace example-token");
    fixture.reviews("Enter value…");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.choose(&file);
    fixture.wait("the file", || fixture.shows("token.txt"));
    fixture.click("Save");
    fixture.wait("the result", || {
        fixture.shows("Replaced secret example-token on this computer")
            && fixture.shows("keeps the earlier value until you put the new one in use.")
            && fixture.is_open("Delete file…")
    });
    fixture.fits_folded("the result with every button");
    assert_eq!(fixture.requested("stream operation.execute"), 1);
    assert_eq!(
        fixture.requested("operation.execute"),
        0,
        "nothing by itself"
    );

    // The bar leads on, and so does the list after it was left.
    let in_list = "Put example-token in use";
    let in_bar = || {
        let found = fixture.buttons("Put in use…").into_iter();
        found.filter(|one| one.widget_name() != in_list && one.is_mapped())
    };
    for list in [false, true] {
        fixture.wait("the free window", || fixture.dialogs() == 0);
        match list {
            true => fixture.click(in_list),
            false => in_bar().next().unwrap().emit_clicked(),
        }
        fixture.reviews("Put in use");
        assert!(fixture.shows("Put stored secrets in use on this computer?"));
        let asked = fs::read_to_string(fixture.root.join("asked")).unwrap();
        assert_eq!(asked, r#"["materialize", "global"]"#);
        fixture.discard();
        assert!(!fixture.shows("Stored secrets are in use"));
    }
    fixture.press_bar(in_list);
    fixture.reviews("Put in use");
    fixture.click("Put in use");
    fixture.wait("the end", || {
        fixture.shows("Reported as done: Put stored secrets in use on this computer")
    });
    assert_eq!(fixture.requested("operation.execute"), 1);
    assert_eq!(in_bar().count(), 0);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_value_from_a_file_is_sent_as_it_is_and_the_file_can_go() {
    let value = format!("{}\nsecond line\n", invented());
    let fixture = Fixture::that_stores(&["default"]);
    let file = fixture.file_with(&value);
    let name = file.file_name().unwrap().to_str().unwrap().to_owned();
    fixture.secrets();
    fixture.set("finish", "");
    fixture.click("Replace example-token");
    fixture.reviews("Enter value…");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    // Something was typed already, which goes when a file is chosen.
    let field = fixture.field();
    field.set_text("typed");
    fixture.choose(&file);
    fixture.wait("the file", || fixture.shows(&name));
    assert!(field.text().is_empty() && !field.is_mapped());
    assert!(!fixture.shows("second line"));
    fixture.click("Enter instead");
    fixture.wait("the field", || field.is_mapped());
    fixture.choose(&file);
    fixture.wait("the file", || fixture.shows(&name));
    fixture.click("Save");
    fixture.wait("the result", || {
        fixture.shows(&format!("The file {name} on this computer still has it."))
    });
    assert_eq!(fixture.received(), Some(digest(&value)));
    // JSON writes a line break as two characters, so each line is looked for.
    for line in value.lines() {
        fixture.nowhere(line);
    }
    fixture.press_bar("Delete file…");
    fixture.wait("the question", || fixture.shows(&format!("Delete {name}?")));
    assert!(file.exists());
    fixture.click("Delete file");
    fixture.wait("the end of the file", || !file.exists());
    fixture.wait("the bar without it", || {
        fixture.button("Delete file…").is_none()
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_file_that_took_the_name_of_the_sent_one_is_not_deleted() {
    let fixture = Fixture::that_stores(&["default"]);
    let file = fixture.file_with(&invented());
    fixture.secrets();
    fixture.set("finish", "");
    fixture.click("Replace example-token");
    fixture.reviews("Enter value…");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.choose(&file);
    fixture.wait("the file", || fixture.shows("token.txt"));
    fixture.click("Save");
    fixture.wait("the result", || fixture.shows("still has it."));
    fixture.press_bar("Delete file…");
    fixture.wait("the question", || fixture.shows("Delete token.txt?"));
    fs::rename(&file, file.with_file_name("moved.txt")).unwrap();
    fixture.file_with("another key");
    fixture.click("Delete file");
    fixture.wait("what became of it", || {
        fixture.shows("so it was not deleted")
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "another key");
    assert!(fixture.button("Delete file…").is_none());
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_form_that_the_host_changes_keeps_no_value_under_another_name() {
    let fixture = Fixture::that_stores(&["default"]);
    fixture.github();
    fixture.wait("the form", || fixture.is_open("Connect GitHub…"));
    fixture.click("Connect GitHub…");
    fixture.wait("the fields", || fixture.shows("Installation ID"));
    let fields = || -> Vec<_> {
        let widgets = fixture.widgets().into_iter();
        let rows = widgets.filter_map(|one| one.downcast::<adw::EntryRow>().ok());
        rows.map(|row| (row.title().to_string(), row)).collect()
    };
    for ((_, row), value) in fields().iter().zip(["7", "42"]) {
        row.set_text(value);
    }
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    // The same fields in the other order.
    let mut github: serde_json::Value = serde_json::from_str(GITHUB).unwrap();
    github["setup"]["fields"].as_array_mut().unwrap().reverse();
    fixture.set("github", &github.to_string());
    fixture.refresh();
    fixture.wait("the new form", || fields()[0].0 == "Installation ID");
    let fields = fields();
    assert_eq!(fields[1].0, "App ID");
    assert!(fields.iter().all(|(_, row)| row.text().is_empty()));
    assert!(!fixture.is_open("Review plan"));
    fixture.wait("the reason", || {
        fixture.shows("The host has changed this form.")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_project_offers_the_github_connection_only_while_the_host_shows_none() {
    let fixture = Fixture::that_stores(&["default"]);
    let asks = || {
        let link = fixture.button("GitHub connection…");
        link.is_some_and(|link| link.is_mapped())
    };
    fixture.set("connected", "");
    fixture.select(1);
    fixture.stack().set_visible_child_name("Overview");
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the question to the host", || {
        fixture.requested("operation.plan") > 0
    });
    fixture.pump(Duration::from_millis(600));
    assert!(fixture.shows("It is copied to yard") && !asks());
    fixture.leave();
    fixture.unset("connected");
    fixture.refresh();
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the link", asks);
    fixture.leave();

    // It is connected meanwhile, and the host has not answered again yet.
    fixture.set("connected", "");
    fixture.refresh();
    fixture.set("hold-plan", "");
    let asked = fixture.requested("operation.plan");
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the question to the host", || {
        fixture.requested("operation.plan") > asked
    });
    fixture.pump(Duration::from_millis(300));
    assert!(!asks(), "an earlier answer does not count");
    fixture.unset("hold-plan");
    fixture.pump(Duration::from_millis(600));
    assert!(fixture.shows("It is copied to yard") && !asks());
    fixture.leave();

    fixture.unset("connected");
    fixture.refresh();
    ActionRowExt::activate(&fixture.row(ADD));
    fixture.wait("the link", asks);
    fixture.click("GitHub connection…");
    fixture.wait("the page", || {
        fixture.dialogs() == 0 && fixture.is_open("Connect GitHub…")
    });
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn a_value_whose_answer_is_lost_stays_unconfirmed() {
    let value = invented();
    let fixture = Fixture::that_stores(&["default"]);
    fixture.secrets();
    fixture.set("lose-answer", "");
    fixture.click("Replace example-token");
    fixture.reviews("Enter value…");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.answer(&value);
    fixture.wait("the look at the host", || {
        fixture.shows("The list shows this secret unchanged so far")
    });
    assert!(!fixture.shows("Nothing was changed"));
    assert_eq!(fixture.received(), Some(digest(&value)));
    let heads = r#""heads": ["host-0123456789abcdef-000000000009-cccccccc"]"#;
    let listed = include_str!("../../contract/yard-rpc/v1/fixtures/credential-status.json");
    let listed: serde_json::Value = serde_json::from_str(listed).unwrap();
    let mut listed = listed["result"].clone();
    let changed: serde_json::Value = serde_json::from_str(&format!("{{{heads}}}")).unwrap();
    listed["credentials"][0]["heads"] = changed["heads"].clone();
    fixture.set("credentials", &listed.to_string());
    fixture.press_bar("Refresh state");
    fixture.wait("the next look", || {
        fixture.shows("This secret has changed in the list")
    });
    // The page behind it can be read later than the look: this waits for it.
    fixture.refresh();
    fixture.wait("the keys of this host", || fixture.shows("Signing key"));
    fixture.nowhere(&value);
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn github_is_connected_and_then_used_for_git_with_one_switch() {
    let value = invented();
    let fixture = Fixture::that_stores(&["default"]);
    fixture.set("finish", "");
    fixture.github();
    let switch = || {
        let mut widgets = fixture.widgets().into_iter();
        let named = |one: &gtk::Widget| {
            one.widget_name()
                .ends_with("Use GitHub for Git in this yard")
        };
        let found = widgets.find(|one| one.is::<gtk::Switch>() && named(one));
        found.unwrap().downcast::<gtk::Switch>().unwrap()
    };
    fixture.wait("the form", || fixture.is_open("Connect GitHub…"));
    assert!(!switch().is_sensitive() && !switch().is_active());
    fixture.click("Connect GitHub…");
    fixture.wait("the fields", || fixture.shows("Installation ID"));
    assert!(fixture.shows("Create a GitHub App and install it for your repositories."));
    let fields: Vec<_> = {
        let widgets = fixture.widgets().into_iter();
        widgets
            .filter_map(|one| one.downcast::<adw::EntryRow>().ok())
            .collect()
    };
    fields[0].set_text("seven");
    fixture.wait("the reason", || fixture.shows("App ID: Enter only digits."));
    assert!(!fixture.is_open("Review plan"));
    fields[0].set_text("7");
    fields[1].set_text("42");
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.reviews("Enter value…");
    assert!(fixture.shows("Connect GitHub on this computer?"));
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    fixture.answer(&value);
    fixture.wait("the result", || {
        fixture.shows("Connected GitHub on this computer")
            && fixture.shows("The host shows the result.")
    });
    fixture.nowhere(&value);
    fixture.press_bar("Dismiss");

    // The first press sets up the yard, the second saves the choice, and then the yard is updated.
    fixture.wait("the switch", || switch().is_sensitive());
    switch().set_active(true);
    fixture.reviews("Set up");
    assert!(fixture.shows("Set up yard default on this computer for GitHub?"));
    assert!(!switch().is_active(), "it shows what is saved");
    fixture.click("Set up");
    fixture.wait("the next step", || fixture.is_open("Use it for Git…"));
    fixture.press_bar("Dismiss");
    fixture.click("Use it for Git…");
    fixture.reviews("Turn on");
    fixture.click("Turn on");
    fixture.wait("the choice", || {
        fixture.is_open("Update this yard…") && switch().is_active()
    });
    fixture.press_bar("Dismiss");
    fixture.click("Update this yard…");
    fixture.reviews("Apply settings");
    fixture.discard();
}

#[test]
#[ignore = "requires a private X11 display; run the explicit GTK widget check"]
fn the_dialogs_for_a_secret_fit_the_narrowest_window() {
    let fixture = Fixture::that_stores(&["default"]);
    let unclear = r#"["Somebody in the network of the whole organization can read the value"]"#;
    fixture.set("readers", unclear);
    fixture.secrets();
    fixture.fits_folded("the secrets");
    fixture.click("Add secret…");
    fixture.wait("the form", || {
        fixture.shows("It is stored on this computer.")
    });
    fixture.find::<adw::EntryRow>().set_text("API_TOKEN");
    fixture.fits_folded("a new secret");
    fixture.wait("the way on", || fixture.is_open("Review plan"));
    fixture.click("Review plan");
    fixture.reviews("Enter value…");
    fixture.fits_folded("the plan");
    let confirms = fixture.button("Enter value…").unwrap();
    assert!(!confirms.has_focus(), "nobody knows who can read it");
    fixture.click("Enter value…");
    fixture.asked(SECRET);
    assert!(fixture.shows("Somebody in the network of the whole organization"));
    assert!(fixture.shows("Subyard does not say in a form Veranda knows who can read this."));
    fixture.fits_folded("the value");
    let hint = "This value has a line break, which is stored too.";
    fixture.field().set_text("invented");
    assert!(!fixture.shows(hint));
    fixture.field().set_text("invented\n");
    assert!(fixture.shows(hint));
    fixture.field().set_text("invented");
    assert!(!fixture.shows(hint));
    let file = fixture.file_with("invented value with one line\n");
    fixture.choose(&file);
    fixture.wait("the note", || {
        fixture.shows("This file ends with a line break")
    });
    fixture.fits_folded("the file");
    fs::remove_file(file).unwrap();
    fixture.leave();
    fixture.wait("the end", || fixture.shows("Cancelled: "));
    fixture.press_bar("Dismiss");
    fixture.github();
    fixture.wait("the form", || fixture.is_open("Connect GitHub…"));
    fixture.fits_folded("the connection");
    fixture.click("Connect GitHub…");
    fixture.wait("the fields", || fixture.shows("Installation ID"));
    fixture.fits_folded("the form");
    fixture.leave();
}
