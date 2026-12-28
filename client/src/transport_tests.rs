//! Synthetic owner subprocesses exercise the actual framed transport, without
//! personal SSH files, owner state, network access, or runtime dependencies.
use super::*;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

const PRODUCT_VERSION: &str = "0.1.0-dev";
const FIXTURE_DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../contract/yard-rpc/v1/fixtures"
);
const OWNER: &str = r#"
import datetime, json, os, signal, struct, subprocess, sys, time
mode, pid_file, fixtures = sys.argv[1:]
with open(pid_file + '.tmp', 'w', encoding='ascii') as output:
    output.write(str(os.getpid()))
os.replace(pid_file + '.tmp', pid_file)

def read():
    prefix = sys.stdin.buffer.read(4)
    if not prefix:
        return None
    if len(prefix) != 4:
        raise RuntimeError('partial header')
    length = struct.unpack('>I', prefix)[0]
    if length > 1048576:
        raise RuntimeError('oversized request')
    body = sys.stdin.buffer.read(length)
    if len(body) != length:
        raise RuntimeError('partial body')
    return json.loads(body)

def send(value):
    if mode == 'future-vocabulary':
        value['futureEnvelopeField'] = {'ignored':True}
    body = json.dumps(value, separators=(',', ':'), sort_keys=True).encode('utf8')
    sys.stdout.buffer.write(struct.pack('>I', len(body)) + body)
    sys.stdout.buffer.flush()

def fixture(name):
    with open(os.path.join(fixtures, name + '.frame'), 'rb') as source:
        data = source.read()
    return json.loads(data[4:])

def reply(request, result=None, error=None):
    response = {'version':1, 'type':'response', 'id':request['id'],
                'operationId':request.get('operationId') or request['id']}
    if error is not None:
        response['error'] = {'code':error, 'message':'synthetic private owner text'}
    else:
        response['result'] = result
    send(response)

def event(sequence, name='snapshot.ready', operation='op-stream', data=None):
    value = fixture('snapshot-ready')
    if data is not None: value['data'] = data
    value.update(sequence=sequence, revision=sequence, event=name, operationId=operation)
    send(value)

negotiate = read()
assert negotiate['method'] == 'rpc.negotiate'
if mode == 'negotiation-blocked':
    while True:
        time.sleep(60)
result = fixture('negotiate')['result']
# The published golden is illustrative and keeps an older revision.
result['contractRevision'] = CONTRACT_REVISION
result['capabilities'] += ['yard-readiness-detail-v1', 'network-status-v1','resource-list-v1','yard-access-v1', 'host-list-v1', 'host-sync-history-v1',
                           'settings-review-v1', 'release-readiness-v1']
if mode == 'revision-missing':
    result.pop('contractRevision', None)
elif mode == 'revision-too-old':
    result['contractRevision'] = 6
elif mode == 'wire-mismatch':
    result['version'] = 2
    result['protocolMin'] = 2
    result['protocolMax'] = 2
elif mode == 'wire-outside-range':
    result['protocolMin'] = 2
    result['protocolMax'] = 2
elif mode == 'wire-inverted-range':
    result['protocolMin'] = 1
    result['protocolMax'] = 0
elif mode == 'future-vocabulary':
    result['capabilities'].append('future-capability')
    result['futureNegotiationField'] = {'ignored':True}
elif mode.startswith('capabilities-'):
    count = int(mode.removeprefix('capabilities-'))
    result['capabilities'] += ['future-capability'] * (count - len(result['capabilities']))
elif mode == 'manager-offers-all':
    # The published golden also keeps older capabilities.
    with open(os.path.join(fixtures, '..', 'vocabulary.json'), encoding='utf8') as source:
        result['capabilities'] = list(json.load(source)['capabilities'])
elif mode == 'capability-missing':
    result['capabilities'].remove('owner-inventory-v1')
    result['capabilities'].remove('settings-review-v1')
elif mode == 'settings-unloaded':
    # The settings of the host itself: it offers no inventory and tells why.
    result['capabilities'].remove('owner-inventory-v1')
elif mode == 'manager-shared-without-history-or-applied':
    result['capabilities'] = [name for name in result['capabilities']
                              if name not in ('host-sync-history-v1', 'settings-applied-v1')]
elif mode.startswith('manager-revision-'):
    # manager-revision-REVISION-CAPABILITY: an owner of that revision without the capability.
    revision, missing = mode.removeprefix('manager-revision-').removesuffix('-slow-unwind').split('-', 1)
    result['contractRevision'] = int(revision)
    result['capabilities'].append('config-set-pull-v1')
    if missing != 'complete': result['capabilities'].remove(missing)
elif mode.startswith('manager-root-'):
    # manager-root-JSON: what the plan says about root and how the operation is refused.
    root = json.loads(mode.removeprefix('manager-root-'))
    result['capabilities'] += root['capabilities']
elif mode.startswith('manager-answers-'):
    # manager-answers-REVISION-FAULT-METHOD: one answer that does not follow the contract.
    revision, answer_fault, answer_method = mode.removeprefix('manager-answers-').split('-', 2)
    result['contractRevision'] = int(revision)
# Go negotiation deliberately omits operationId; ordinary method responses
# include the explicit operation binding or default to their request ID.
negotiated = fixture('negotiate')
negotiated['id'] = negotiate['id']
negotiated['result'] = result
send(negotiated)
pending = None
scripted = {}
held_sequence = 0
held_requests = {}
plans = {}
execute_count = 0
discard_count = 0
burst_sequence = 0
late_answers = 0
armed = None
unwinding = None
def record(name):
    with open(os.path.join(os.path.dirname(pid_file), 'unwound'), 'a') as output:
        output.write(name + ' ')
if mode.endswith('ignores-cancel'):
    signal.signal(signal.SIGTERM, lambda *_: (record('terminated'), os._exit(0)))
while True:
    request = read()
    if request is None:
        if mode.endswith('slow-unwind'):
            # Like the engine: finish the accepted call after end of input, then exit.
            record('eof')
            if 'gated' in mode:
                release = os.path.join(os.path.dirname(pid_file), 'release')
                end = time.monotonic() + 60
                while not os.path.exists(release) and time.monotonic() < end:
                    time.sleep(0.01)
            else:
                time.sleep(1)
            if unwinding is not None:
                record('finished')
                reply(unwinding, error='cancelled')
            break
        if mode.endswith('ignores-cancel'):
            record('eof')
            time.sleep(60)
        if mode == 'unresponsive':
            while True:
                time.sleep(60)
        break
    operation = request.get('operationId') or request['id']
    if request['type'] == 'cancel' and operation in held_requests and mode.endswith(('slow-unwind', 'ignores-cancel')):
        record('cancel')
        unwinding = held_requests.pop(operation)
        continue
    if request['type'] == 'cancel' and mode == 'manager-cancel-twice' and unwinding != operation:
        # Still runs; the next cancel ends it.
        unwinding = operation
        continue
    if request['type'] == 'cancel':
        if operation in held_requests:
            reply(held_requests.pop(operation), error='cancelled')
            reply(request, {'cancelled':True})
            continue
        if pending is not None and operation == (pending.get('operationId') or pending['id']):
            if mode == 'cancel':
                reply(pending, error='cancelled')
            else:
                event(2, 'operation.cancelled', operation)
            reply(request, {'cancelled':True})
            if mode == 'timeout':
                reply(pending, {'late':True})
            pending = None
        else:
            reply(request, {'cancelled':True})
        continue
    method = request['method']
    if mode == 'exited-parent-inherited-pipes':
        subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'],
                         stdin=sys.stdin, stdout=sys.stdout, stderr=sys.stderr)
        reply(request, {'descendantStarted':True})
        sys.exit(0)
    if method == 'synthetic.exit':
        sys.stderr.write('SECRET_TOKEN=hunter2 /home/operator/private\n')
        os._exit(3)
    if method == 'synthetic.bad-result':
        reply(request, {'count': 'SECRET-RESULT-VALUE'})
        continue
    if method == 'synthetic.hold':
        held_requests[operation] = request
        continue
    if method == 'synthetic.error-data':
        value = fixture(request['params']['fixture'])
        value.update(id=request['id'], operationId=operation)
        if 'data' in request['params']:
            value['error']['data'] = request['params']['data']
        send(value)
        continue
    if mode == 'manager-scripted' and method in ('owner.inventory', 'operation.plan'):
        # Each line belongs to one answer. Its projects stay for the answers after the last line.
        script = os.path.join(os.path.dirname(pid_file), 'script')
        lines = []
        if os.path.exists(script):
            with open(script) as source: lines = source.read().splitlines()
        if lines:
            scripted = json.loads(lines[0])
            with open(script, 'w') as output: output.write('\n'.join(lines[1:]))
        else: scripted.pop('event', None)
        if scripted.get('event'):
            burst_sequence += 1
            event(burst_sequence, 'incus.lifecycle', '')
        if scripted.pop('held', None):
            open(os.path.join(os.path.dirname(pid_file), 'holding'), 'w').close()
            while not os.path.exists(os.path.join(os.path.dirname(pid_file), 'release')): time.sleep(0.01)
        if method == 'owner.inventory':
            result = fixture('owner-inventory')['result']
            if 'projects' in scripted: result['yards'][0]['projects'] = scripted['projects']
            reply(request, result)
            continue
    if mode == 'manager-events':
        if method == 'synthetic.gapped-mixed':
            for skipped, name, op in [(0, 'incus.lifecycle', ''), (1, 'operation.progress', 'operation-other'), (0, 'request.accepted', 'request-ignored')]:
                burst_sequence += 1 + skipped
                event(burst_sequence, name, op)
            reply(request, {'mixed':True})
            continue
        if method == 'synthetic.events':
            for name, data in request['params']['events']:
                burst_sequence += 1
                event(burst_sequence, name, 'events-1', data)
            reply(request, {'sent':True})
            continue
        if method == 'synthetic.burst':
            for _ in range(3):
                burst_sequence += 1
                event(burst_sequence, 'incus.lifecycle', '')
            reply(request, {'burst':True})
            continue
        if method in ('synthetic.arm-late', 'synthetic.arm-gap'):
            armed = method
            reply(request, {'armed':True})
            continue
        if method == 'owner.inventory' and armed:
            burst_sequence += 1
            event(burst_sequence, 'incus.lifecycle', '')
            if armed == 'synthetic.arm-gap':
                burst_sequence += 2
                event(burst_sequence, 'incus.lifecycle', '')
            armed = None
    if mode in ('slow-unwind', 'ignores-cancel') and method == 'operation.execute':
        held_requests[operation] = request
        event(1, 'operation.started', operation)
        continue
    if mode.startswith('manager-unloaded') and method == 'owner.inventory':
        reply(request, error='owner_inventory_failed')
        continue
    if mode == 'manager-unloaded-silent' and method == 'settings.validate':
        reply(request, error='internal')
        continue
    if mode == 'manager-fails-' + method:
        reply(request, error='internal')
        continue
    if mode.startswith('manager-late-') and mode.endswith('-' + method):
        # manager-late-COUNT-METHOD: the first answers never come.
        late_answers += 1
        if late_answers <= int(mode.split('-')[2]): continue
    if mode == 'manager-exits-' + method:
        os._exit(1)
    if mode == 'manager-refuses-' + method:
        reply(request, error='owner_context_changed')
        continue
    # A test can put its own answer to a method beside the owner.
    own = os.path.join(os.path.dirname(pid_file), 'answer-' + method)
    own = json.load(open(own, encoding='utf8')) if os.path.exists(own) else None
    if own is not None and 'error' in own:
        reply(request, error=own['error'])
        continue
    if own is not None and method != 'operation.plan':
        reply(request, own)
        continue
    if mode.startswith('manager'):
        if method == 'operation.plan' and mode == 'manager-holds-plan':
            held_requests[operation] = request
            continue
        if method == 'operation.plan' and mode == 'manager-deaf-plan':
            # Reads nothing until it is released, then answers late.
            while not os.path.exists(os.path.join(os.path.dirname(pid_file), 'release')):
                time.sleep(0.01)
        if method == 'operation.plan' and mode == 'manager-name-in-use':
            send({'version':1, 'type':'response', 'id':request['id'], 'operationId':operation,
                  'error':{'code':'plan_failed',
                           'message':'project name "c" conflicts\nchoose another'}})
            continue
        if method == 'operation.plan':
            exact = fixture('operation-exact')['result']
            exact['plan']['operationId'] = operation
            exact['plan']['command'] = request['params']['command']
            exact['plan'].update(own or {})
            expiry = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=300)
            exact['expiresAt'] = expiry.isoformat(timespec='seconds').replace('+00:00', 'Z')
            if mode == 'manager-expired':
                exact['expiresAt'] = '2000-01-01T00:00:00Z'
            elif mode == 'manager-bad-expiry':
                exact['expiresAt'] = 'not-a-date'
            elif mode == 'manager-long-expiry':
                exact['expiresAt'] = (expiry + datetime.timedelta(days=1)).isoformat(timespec='seconds')
            if mode.startswith('manager-root-') and root.get('privilege'):
                exact['plan']['privilege'] = root['privilege']
            if mode == 'manager-follow-ups':
                exact['plan']['assessment'] = {'action':'config', 'effect':'mutation', 'changed':True,
                                               'recovery':'irreversible'}
            if 'folder' in scripted:
                exact['plan']['steps'][0].update(id='project.remove.state', target='subyard/yard:' + scripted['folder'])
            plans[operation] = exact
            if mode == 'manager-gap-plan':
                event(1)
                event(3)
            reply(request, exact)
            continue
        if method == 'operation.discard':
            discard_count += 1
            plans.pop(operation, None)
            reply(request, {'operationId':operation, 'discarded':True})
            continue
        if method == 'operation.execute':
            execute_count += 1
            if mode == 'manager-transport-loss':
                marker = os.path.join(os.path.dirname(pid_file), 'execute-admitted')
                fd = os.open(marker, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(fd, 'w') as output:
                    output.write(str(execute_count))
                os._exit(0)
            if mode.startswith('manager-cancel') or mode.endswith('-slow-unwind'):
                held_requests[operation] = request
                continue
            if mode.startswith('manager-root-') and root.get('refusal'):
                send({'version':1, 'type':'response', 'id':request['id'], 'operationId':operation, 'error':{'code':'operation_failed', 'message':'private owner text', 'data':{'schemaVersion':1,
                    'refusals':[{'source':'host', 'code':root['refusal'], 'text':'a step needs root'}]}}})
                continue
            exact = plans.pop(operation)
            exact['plan']['confirmed'] = True
            result = {'status':'ok'}
            if mode == 'manager-stale-execution':
                reply(request, error='plan_stale')
                continue
            if mode == 'manager-refused-execution':
                error = fixture('error-yard-ssh-active')['error']
                send({'version':1, 'type':'response', 'id':request['id'],
                      'operationId':operation, 'error':error})
                continue
            if mode == 'manager-follow-ups-failed':
                result['status'] = 'failed'
            if mode.startswith('manager-follow-ups'):
                result['output'] = {'followUps':[{'code':'new-login-required', 'text':'t'},
                                                 {'code':'later', 'text':'run yard later'}]}
            reply(request, {'plan':exact['plan'], 'result':result})
            continue
        if method == 'synthetic.stats':
            reply(request, {'executes':execute_count, 'discards':discard_count,
                            'retained':len(plans) + len(held_requests)})
            continue
        if method == 'owner.inventory' and mode == 'manager-gap-snapshot':
            event(1)
            event(3)
    if mode == 'hold' and method == 'incus.events':
        held_sequence += 1
        held_requests[operation] = request
        event(held_sequence, 'subscription.accepted', operation)
        continue
    if method == 'synthetic.first' and mode == 'responses-reordered':
        pending = request
        event(1, 'request.accepted', operation)
        continue
    if method == 'synthetic.second' and mode == 'responses-reordered':
        reply(request, {'which':'second'})
        reply(pending, {'which':'first'})
        pending = None
        continue
    if method == 'synthetic.slow':
        pending = request
        event(1, 'operation.started', operation)
        continue
    if mode == 'future-vocabulary':
        burst_sequence += 1
        event(burst_sequence, 'future.event', operation)
        if method == 'synthetic.future':
            reply(request, error='future_error')
            continue
    if mode == 'malformed':
        send({'version':1, 'type':'response', 'id':request['id'], 'operationId':operation,
              'result':{}, 'error':{'code':'synthetic_failure'}})
        continue
    if mode == 'binding-mismatch':
        send({'version':1, 'type':'response', 'id':request['id'], 'operationId':'different-operation', 'result':{}})
        continue
    if mode == 'oversized':
        sys.stdout.buffer.write(struct.pack('>I', 1048577))
        sys.stdout.buffer.flush()
        time.sleep(60)
        continue
    if mode == 'independent-revision':
        for sequence, revision in [(1, 50), (2, 0), (3, 50), (5, 1), (4, 100), (4, 101)]:
            value = fixture('snapshot-ready')
            value.update(sequence=sequence, revision=revision, operationId=operation)
            send(value)
    if mode == 'invalid-frame-type':
        send({'version':1, 'type':'future-type', 'id':request['id']})
        continue
    if mode == 'invalid-frame-version':
        send({'version':2, 'type':'response', 'id':request['id'], 'result':{}})
        continue
    if mode == 'zero-sequence':
        event(0)
        continue
    if mode in ['ordered', 'gap', 'reordered', 'duplicate']:
        for sequence in {'ordered':[1,2], 'gap':[1,3], 'reordered':[1,2,1], 'duplicate':[1,1,2]}[mode]:
            event(sequence)
    if mode == 'burst':
        for _ in range(1000):
            burst_sequence += 1
            event(burst_sequence, 'incus.lifecycle')
    yard_id = os.path.join(os.path.dirname(pid_file), 'yard-id')
    if method == 'owner.inventory' and mode == 'manager-yard-id' and os.path.exists(yard_id):
        result = fixture('owner-inventory')['result']
        with open(yard_id, encoding='ascii') as source:
            identity, *second = source.read().split()
        if second:
            result['yards'].append(dict(result['yards'][0], id=identity, name=second[0]))
        else:
            result['yards'][0]['id'] = identity
        reply(request, result)
        continue
    names = {'owner.inventory':'owner-inventory', 'context.get':'context',
             'profile.list':'profile-list', 'settings.list':'settings-list',
             'host.sync.status':'host-sync-status', 'operation.plan':'operation-exact',
             'yard.status':'yard-status', 'yard.readiness':'yard-readiness', 'network.status':'network-status',
             'resource.list':'resource-list','access.list':'access-list',
             'host.list':'host-list', 'host.sync.history':'host-sync-history',
             'settings.validate':'settings-validate', 'credential.status':'credential-status'}
    # The published contract has no fixture of this answer.
    tools = {'yard':'default', 'observed':'unknown', 'observed_scope':'yard',
             'selection':{'requested':['lathe'], 'effective':['lathe', 'plumb'],
                          'allows_coding_tools':True, 'suppressed':False}}
    def answer(method):
        return tools if method == 'integration.status' else fixture(names[method])['result']
    if method == 'release.readiness':
        # It has no golden answer.
        asked = mode.startswith('manager-answers-') and method == answer_method
        reply(request, ({} if answer_fault == 'shape' else {'status':''}) if asked else {'status':'ready'})
        continue
    if mode.startswith('manager-answers-') and method == answer_method:
        result = answer(method)
        if answer_fault == 'schema': result['schemaVersion'] = 2
        elif answer_fault == 'shape':
            result.pop({'profile.list':'selection', 'settings.list':'settings',
                        'host.sync.status':'credentials', 'yard.status':'facts',
                        'yard.readiness':'records','resource.list':'resources','integration.status':'selection','access.list':'computers',
                        'network.status':'links', 'host.list':'hosts',
                        'host.sync.history':'commits'}[method])
        elif method == 'profile.list': result['profiles'][0]['name'] = '../escape'
        elif method == 'settings.list': result['settings'][0]['valueAvailable'] = False
        elif method == 'host.sync.status': result['offline'] = False
        elif method == 'yard.readiness': result['records'][1]['findings'][0]['id'] = ''
        elif method == 'network.status': result['ports'][0]['port'] = 0
        elif method == 'resource.list': result['resources'][0]['command'] = ''
        elif method == 'integration.status': result['selection']['effective'] = ['--yes']
        elif method == 'access.list': result['computers'][0]['fingerprint'] = 'SHA256:short'
        elif method == 'host.list': result['hosts'][0]['endpoint'] = ''
        elif method == 'host.sync.history': result['commits'][0]['id'] = ''
        else: result['state'] = ''
        reply(request, result)
        continue
    if mode in ('manager-foreign-' + method, 'manager-unreadable-foreign-' + method):
        result = answer(method)
        if method in ('integration.status','access.list'): result['yard']='another'
        elif method == 'yard.status': result['context']['yardName'] = 'another'
        else: result.update(yardName='another', hostId='another')
        if 'unreadable' in mode:
            result.pop({'profile.list':'selection', 'settings.list':'settings',
                        'host.sync.status':'credentials', 'yard.status':'facts', 'host.list':'hosts','resource.list':'resources','integration.status':'selection','access.list':'computers'}[method])
        reply(request, result)
        continue
    if method == 'host.sync.history':
        # Each list says how it was asked for.
        result = answer(method)
        asked = request['params']
        result['commits'][0]['subject'] = '%s %s' % (asked['range'], asked.get('refresh', False))
        if asked.get('refresh'):
            result.pop('fetchFailure')
            result['fetch'] = 'fresh'
        reply(request, result)
        continue
    if method == 'profile.list' and mode.startswith('manager-profile-'):
        result = fixture('profile-list')['result']
        result['profiles'][0].update(eligible=False, eligibility=mode.removeprefix('manager-profile-'))
        reply(request, result)
        continue
    if method == 'integration.status' and request['params'] != {'id':''}:
        reply(request, error='invalid_params')
        continue
    known = method in names or method == 'integration.status'
    reply(request, answer(method) if known else {'pong':True})

"#;

pub(crate) struct OwnerFixture {
    root: PathBuf,
}
impl OwnerFixture {
    pub(crate) fn new() -> Self {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).unwrap();
        let id: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let root = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("veranda-transport-test-{id}"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        }
        #[cfg(not(unix))]
        fs::create_dir(&root).unwrap();
        Self { root }
    }
    pub(crate) fn command(&self, mode: &str) -> Command {
        let mut command = Command::new(
            std::env::var_os("VERANDA_TEST_PYTHON").unwrap_or_else(|| "python3".into()),
        );
        let owner = OWNER.replace(
            "CONTRACT_REVISION",
            &crate::vocabulary::CONTRACT_REVISION.to_string(),
        );
        command.args(["-u", "-c", &owner, mode]);
        command.arg(self.root.join("child.pid")).arg(FIXTURE_DIR);
        command
    }
    pub(crate) fn store_root(&self) -> PathBuf {
        self.root.join("connections")
    }
    /// What an owner that unwinds an operation recorded, in order.
    pub(crate) fn unwound(&self) -> String {
        fs::read_to_string(self.root.join("unwound"))
            .unwrap_or_default()
            .trim()
            .into()
    }
    /// Lets an owner in a gated mode finish unwinding.
    pub(crate) fn release(&self) {
        fs::write(self.root.join("release"), "").unwrap();
    }
    /// What an owner in the mode `manager-scripted` answers next.
    pub(crate) fn script(&self, lines: &[Value]) {
        let lines: Vec<_> = lines.iter().map(Value::to_string).collect();
        fs::write(self.root.join("script"), lines.join("\n")).unwrap();
    }
    pub(crate) fn holds(&self) -> bool {
        self.root.join("holding").exists()
    }
    fn open(&self, mode: &str) -> (RpcClient, mpsc::Receiver<Event>) {
        let (sender, receiver) = mpsc::channel();
        let notify: Notify = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        let client = RpcClient::open(self.command(mode), PRODUCT_VERSION, notify).unwrap();
        (client, receiver)
    }
    #[cfg(unix)]
    pub(crate) fn assert_child_reaped(&self) {
        let pid: i32 = fs::read_to_string(self.root.join("child.pid"))
            .unwrap()
            .parse()
            .unwrap();
        // The PID belongs only to our fixture process. ESRCH proves that an
        // unsuccessful open did not leave a live child or a zombie behind.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }
}
impl Drop for OwnerFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn receive(receiver: &mpsc::Receiver<Event>) -> Event {
    receiver.recv_timeout(Duration::from_secs(2)).unwrap()
}
fn await_no_pending(client: &RpcClient) {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        if client.engine.shared.pending.lock().unwrap().is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "response waiters were not released"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn shutdown_reaps_a_process_that_has_not_completed_negotiation() {
    let fixture = OwnerFixture::new();
    let processes = Arc::new(Processes::default());
    let registry = processes.clone();
    let command = fixture.command("negotiation-blocked");
    let started = Instant::now();
    let opening = thread::spawn(move || {
        RpcClient::open_tracked(command, PRODUCT_VERSION, Arc::new(|_| {}), Some(&registry))
    });
    let pid_file = fixture.root.join("child.pid");
    while !pid_file.exists() {
        assert!(started.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(5));
    }
    processes.shutdown();
    assert!(opening.join().unwrap().is_err());
    assert!(started.elapsed() < Duration::from_secs(2));
    #[cfg(unix)]
    fixture.assert_child_reaped();
}
#[test]
fn event_bursts_keep_order_and_do_not_starve_the_method_response() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("burst");
    assert_eq!(
        client
            .call("system.ping", "", json!({}), Duration::from_secs(2))
            .unwrap()["pong"],
        true
    );
    for expected in 1..=1000 {
        let event = receive(&notifications);
        assert_eq!(event.sequence, expected);
        assert_eq!(event.revision, expected);
        assert!(!event.stale);
    }
    client.close();
    #[cfg(unix)]
    fixture.assert_child_reaped();
}
#[test]
fn shared_golden_frames_decode_and_reencode_with_the_production_codec() {
    for name in [
        "negotiate",
        "owner-inventory",
        "yard-status",
        "context",
        "profile-list",
        "settings-list",
        "host-sync-status",
        "operation-exact",
        "snapshot-ready",
        "session-shell",
        "session-vscode",
    ] {
        let bytes = fs::read(format!("{FIXTURE_DIR}/{name}.frame")).unwrap();
        let expected: Value =
            serde_json::from_slice(&fs::read(format!("{FIXTURE_DIR}/{name}.json")).unwrap())
                .unwrap();
        let mut input = Cursor::new(&bytes);
        let decoded: Value = read_frame(&mut input).unwrap();
        assert_eq!(decoded, expected, "golden {name}");
        assert_eq!(input.position(), bytes.len() as u64);
        let typed: Frame = serde_json::from_value(decoded.clone()).unwrap();
        assert_eq!(typed.version, 1);
        let mut encoded = Vec::new();
        write_frame(&mut encoded, &decoded).unwrap();
        assert_eq!(encoded, bytes, "golden {name}");
    }
}

// One native process contract joins the implementations: the released engines that
// dev/engines.json locks. The Python synthetic owner above retains the fault matrix; it is not
// the compatibility oracle.
#[cfg(target_os = "linux")]
#[test]
fn released_engines_negotiate_with_native_rust_client() {
    let engines = std::env::var("VERANDA_TEST_ENGINES").expect(
        "VERANDA_TEST_ENGINES lists VERSION=PATH engines; run python3 dev/check-veranda.py",
    );
    let engines: Vec<(&str, &str)> = engines
        .split(',')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            pair.split_once('=')
                .expect("VERANDA_TEST_ENGINES entry is VERSION=PATH")
        })
        .collect();
    assert!(!engines.is_empty());
    for (version, engine) in engines {
        let fixture = OwnerFixture::new();
        fs::create_dir(fixture.root.join("home")).unwrap();
        let mut command = Command::new(engine);
        command
            .args(["rpc", "--stdio"])
            .env("HOME", fixture.root.join("home"))
            .env("SUBYARD_OPERATOR_HOME", fixture.root.join("home"))
            .env("SUBYARD_CONFIG_HOME", fixture.root.join("config"))
            .env("SUBYARD_HOME", fixture.root.join("data"))
            .env("SUBYARD_NO_AUDIT", "1")
            .env_remove("SUBYARD_REPOSITORY_ROOT")
            .env_remove("YARD_ENGINE_PATH");
        let client = RpcClient::open(command, PRODUCT_VERSION, Arc::new(|_| {})).unwrap();
        assert_eq!(client.subyard.version(), version);
        for &function in Function::ALL {
            assert_eq!(
                client.subyard.offers(function),
                Ok(()),
                "{version}: {function:?}"
            );
        }
        let context = client
            .call("context.get", "", json!({}), Duration::from_secs(5))
            .unwrap();
        assert_eq!(context["yardName"], "default", "{version}");
        assert_eq!(context["accessKind"], "local", "{version}");
        assert_eq!(
            context["paths"]["configHome"],
            fixture.root.join("config").to_str().unwrap(),
            "{version}"
        );
        // Every setting has a title, and the summaries still say what the titles stand for.
        let settings = client
            .call("settings.list", "", json!({}), Duration::from_secs(5))
            .unwrap();
        let settings = settings["settings"].as_array().unwrap();
        assert!(settings.len() > 100, "{version}");
        for setting in settings {
            let name = setting["name"].as_str().unwrap();
            let known = crate::words::title(name).1;
            assert!(known.is_some(), "{version}: {name}");
            if let Some(summary) = setting["summary"].as_str() {
                assert_eq!(known, Some(summary), "{version}: {name}");
            }
        }
        // It answers without a yard, and its form is the one that the mirror has no fixture of.
        let tools: crate::integrations::Integrations = client
            .decode(
                "integration.status",
                client
                    .call(
                        "integration.status",
                        "",
                        json!({"id": ""}),
                        Duration::from_secs(5),
                    )
                    .unwrap(),
            )
            .unwrap();
        let tools = tools.accept("default").unwrap();
        assert!(!tools.effective().is_empty(), "{version}");
        client.close();
        assert!(client.engine.child.lock().unwrap().is_none());
    }
}

#[test]
fn subprocess_negotiation_and_queries_use_shared_golden_results_and_operation_binding() {
    let fixture = OwnerFixture::new();
    let (client, _) = fixture.open("golden");
    assert_eq!(client.subyard.version(), PRODUCT_VERSION);
    assert_eq!(client.subyard.offers(Function::Changes), Ok(()));
    for (method, name) in [
        ("owner.inventory", "owner-inventory"),
        ("context.get", "context"),
        ("profile.list", "profile-list"),
        ("settings.list", "settings-list"),
        ("host.sync.status", "host-sync-status"),
        ("operation.plan", "operation-exact"),
    ] {
        let expected: Value =
            serde_json::from_slice(&fs::read(format!("{FIXTURE_DIR}/{name}.json")).unwrap())
                .unwrap();
        let result = client
            .call(method, "", json!({}), Duration::from_secs(2))
            .unwrap();
        assert_eq!(result, expected["result"]);
    }
    client.close();
    assert!(client.engine.child.lock().unwrap().is_none());
}

#[test]
fn responses_arriving_out_of_order_are_correlated_by_request_and_operation_id() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("responses-reordered");
    thread::scope(|scope| {
        let first = scope.spawn(|| {
            client.call(
                "synthetic.first",
                "op-first",
                json!({}),
                Duration::from_secs(2),
            )
        });
        assert_eq!(receive(&notifications).event, "request.accepted");
        let second = client
            .call(
                "synthetic.second",
                "op-second",
                json!({}),
                Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(second, json!({"which":"second"}));
        assert_eq!(first.join().unwrap().unwrap(), json!({"which":"first"}));
    });
    await_no_pending(&client);
    client.close();
}

#[test]
fn incompatible_negotiation_fails_closed_and_reaps_its_subprocess() {
    for (mode, code) in [
        ("revision-missing", "incompatible_engine"),
        ("revision-too-old", "incompatible_engine"),
        ("wire-mismatch", "incompatible_engine"),
        ("wire-outside-range", "invalid_response"),
        ("wire-inverted-range", "invalid_response"),
        ("capability-missing", "capability_missing"),
        ("settings-unloaded", "owner_inventory_failed"),
    ] {
        let fixture = OwnerFixture::new();
        let error = RpcClient::open(fixture.command(mode), PRODUCT_VERSION, Arc::new(|_| {}))
            .err()
            .unwrap();
        assert_eq!(error.code, code, "{mode}");
        #[cfg(unix)]
        fixture.assert_child_reaped();
    }
}

#[test]
fn malformed_envelopes_and_wrong_operation_binding_close_the_transport() {
    for (mode, code) in [
        ("malformed", "disconnected"),
        ("binding-mismatch", "invalid_response"),
        ("oversized", "disconnected"),
        ("invalid-frame-type", "disconnected"),
        ("invalid-frame-version", "disconnected"),
        ("zero-sequence", "disconnected"),
    ] {
        let fixture = OwnerFixture::new();
        let (client, notifications) = fixture.open(mode);
        let error = client
            .call(
                "system.ping",
                "operation-test",
                json!({}),
                Duration::from_secs(2),
            )
            .unwrap_err();
        assert_eq!(error.code, code, "{mode}");
        let notification = receive(&notifications);
        assert_eq!(notification.event, "transport.disconnected");
        assert!(notification.stale);
        assert!(client.is_closed());
        client.close();
        assert!(client.engine.child.lock().unwrap().is_none());
        #[cfg(unix)]
        fixture.assert_child_reaped();
    }
}

#[test]
fn ordered_events_are_fresh_but_gaps_and_reordering_require_resync() {
    for (mode, expected) in [
        ("ordered", vec![(1, false), (2, false)]),
        ("gap", vec![(1, false), (3, true)]),
        ("reordered", vec![(1, false), (2, false), (1, true)]),
        ("duplicate", vec![(1, false), (1, true), (2, false)]),
    ] {
        let fixture = OwnerFixture::new();
        let (client, notifications) = fixture.open(mode);
        client
            .call(
                "system.ping",
                "op-stream",
                json!({}),
                Duration::from_secs(2),
            )
            .unwrap();
        for (sequence, stale) in expected {
            let event = receive(&notifications);
            assert_eq!(
                (event.sequence, event.revision, event.stale),
                (sequence, sequence, stale),
                "{mode}"
            );
        }
        assert_eq!(client.take_stale(), mode != "ordered");
        assert!(!client.take_stale());
        client.close();
    }
}

#[test]
fn revisions_are_independent_and_only_sequence_controls_staleness() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("independent-revision");
    client
        .call(
            "system.ping",
            "op-stream",
            json!({}),
            Duration::from_secs(2),
        )
        .unwrap();
    for expected in [
        (1, 50, false),
        (2, 0, false),
        (3, 50, false),
        (5, 1, true),
        (4, 100, true),
        (4, 101, true),
    ] {
        let event = receive(&notifications);
        assert_eq!((event.sequence, event.revision, event.stale), expected);
    }
    assert!(client.take_stale());
    assert!(!client.is_closed());
    client.close();
}

#[test]
fn negotiation_uses_the_contract_array_bound() {
    let fixture = OwnerFixture::new();
    let (client, _) = fixture.open("capabilities-1024");
    assert_eq!(client.subyard.capabilities().len(), MAX_ARRAY_ITEMS);
    client.close();
    let error = RpcClient::open(
        fixture.command("capabilities-1025"),
        PRODUCT_VERSION,
        Arc::new(|_| {}),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "invalid_response");
}

#[test]
fn explicit_cancellation_targets_the_active_operation_and_returns_typed_final_result() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("cancel");
    thread::scope(|scope| {
        let operation = scope.spawn(|| {
            client.call(
                "synthetic.slow",
                "op-cancel",
                json!({}),
                Duration::from_secs(2),
            )
        });
        let event = receive(&notifications);
        assert_eq!(
            (event.event.as_str(), event.operation_id.as_str()),
            ("operation.started", "op-cancel")
        );
        client.cancel("op-cancel").unwrap();
        let error = operation.join().unwrap().unwrap_err();
        assert_eq!(error.code, "cancelled");
        assert!(!error.message.contains("private owner text"));
    });
    await_no_pending(&client);
    assert!(!client.is_closed());
    client.close();
}

#[test]
fn timeout_cancels_the_operation_and_late_reply_cannot_complete_another_request() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("timeout");
    let error = client
        .call(
            "synthetic.slow",
            "op-timeout",
            json!({}),
            Duration::from_millis(30),
        )
        .unwrap_err();
    assert_eq!(error.code, "rpc_timeout");
    assert_eq!(receive(&notifications).event, "operation.started");
    let cancelled = receive(&notifications);
    assert_eq!(
        (cancelled.event.as_str(), cancelled.operation_id.as_str()),
        ("operation.cancelled", "op-timeout")
    );
    await_no_pending(&client);
    let result = client
        .call("system.ping", "op-next", json!({}), Duration::from_secs(2))
        .unwrap();
    assert_eq!(result, json!({"pong":true}));
    client.close();
}

#[cfg(target_os = "linux")]
#[test]
fn suspend_clock_expiry_is_checked_after_a_bounded_receive_slice() {
    let (_sender, receiver) = mpsc::channel::<Value>();
    let mut readings = [0, 0, 12].into_iter();
    let started = Instant::now();
    assert_eq!(
        receive_with_deadline(&receiver, Duration::from_secs(5), || {
            Some(Duration::from_secs(readings.next().unwrap()))
        }),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[cfg(target_os = "linux")]
#[test]
fn a_queued_response_cannot_succeed_after_the_suspend_clock_deadline() {
    let (sender, receiver) = mpsc::channel();
    sender.send(json!({"late":true})).unwrap();
    let mut readings = [0, 4, 12].into_iter();
    assert_eq!(
        receive_with_deadline(&receiver, Duration::from_secs(5), || {
            Some(Duration::from_secs(readings.next().unwrap()))
        }),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn unavailable_or_invalid_suspend_clock_deadlines_fail_closed() {
    for readings in [
        vec![None],
        vec![Some(Duration::ZERO), None],
        vec![Some(Duration::ZERO), Some(Duration::ZERO), None],
        vec![Some(Duration::MAX)],
        vec![Some(Duration::from_secs(8)), Some(Duration::from_secs(7))],
        vec![
            Some(Duration::from_secs(8)),
            Some(Duration::from_secs(9)),
            Some(Duration::from_secs(8)),
        ],
    ] {
        let (sender, receiver) = mpsc::channel();
        sender.send(json!({"pong":true})).unwrap();
        let mut readings = readings.into_iter();
        assert_eq!(
            receive_with_deadline(&receiver, Duration::from_secs(5), || {
                readings.next().unwrap()
            }),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }
}

#[test]
fn bounded_pending_capacity_still_allows_cancellation() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("hold");
    for index in 0..MAX_PENDING {
        client.subscribe(&format!("held-{index}")).unwrap();
        // An event proves the fixture consumed this request, isolating pending
        // capacity from the separate bounded writer queue without timing sleeps.
        let accepted = receive(&notifications);
        assert_eq!(accepted.event, "subscription.accepted");
        assert_eq!(accepted.operation_id, format!("held-{index}"));
    }
    assert_eq!(
        client.subscribe("one-too-many").unwrap_err().code,
        "request_capacity"
    );
    client
        .cancel("held-0")
        .expect("cancellation must remain available at request capacity");
    let deadline = Instant::now() + Duration::from_secs(1);
    while client.engine.shared.pending.lock().unwrap().len() != MAX_PENDING - 1 {
        assert!(
            Instant::now() < deadline,
            "cancelled subscription did not release its response slot"
        );
        thread::sleep(Duration::from_millis(5));
    }
    client.subscribe("replacement").unwrap();
    assert_eq!(receive(&notifications).operation_id, "replacement");
    assert_eq!(
        client.engine.shared.pending.lock().unwrap().len(),
        MAX_PENDING
    );
    client.close();
}

#[test]
#[cfg(unix)]
fn close_remains_bounded_after_parent_exit_with_descendant_inherited_pipes() {
    let fixture = OwnerFixture::new();
    let (client, _) = fixture.open("exited-parent-inherited-pipes");
    client
        .call("synthetic.inherited", "", json!({}), Duration::from_secs(2))
        .unwrap();
    let pid = client.engine.child.lock().unwrap().as_ref().unwrap().id() as i32;
    let deadline = Instant::now() + Duration::from_secs(2);
    while !client
        .engine
        .child
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .exited()
    {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    let client = Arc::new(client);
    let closing = client.clone();
    let (sender, complete) = mpsc::channel();
    let worker = thread::spawn(move || {
        closing.close();
        let _ = sender.send(());
    });
    let bounded = complete.recv_timeout(Duration::from_secs(2)).is_ok();
    // This PID/group came only from our fixture. Clean it even on regression,
    // otherwise a failing assertion would leave the inherited pipe alive.
    if !bounded {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
    worker.join().unwrap();
    assert!(
        bounded,
        "closing waited indefinitely for an exited parent's descendant"
    );
}
#[test]
fn close_kills_unresponsive_child_reaps_it_and_is_idempotent() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("unresponsive");
    let started = Instant::now();
    client.close();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(client.engine.child.lock().unwrap().is_none());
    assert!(client.reader.lock().unwrap().is_none());
    assert!(client.writer.lock().unwrap().is_none());
    assert!(client.is_closed());
    assert_eq!(receive(&notifications).event, "transport.disconnected");
    client.close();
    #[cfg(unix)]
    fixture.assert_child_reaped();
}

#[test]
fn unknown_vocabulary_and_fields_keep_the_wire_session_usable() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("future-vocabulary");
    assert!(client
        .subyard
        .capabilities()
        .iter()
        .any(|c| c == "future-capability"));
    client.require(Function::Inventory).unwrap();
    let fault = client
        .call(
            "synthetic.future",
            "op-future",
            json!({}),
            Duration::from_secs(2),
        )
        .unwrap_err();
    assert_eq!(fault.code, "owner_request_failed");
    assert!(!fault.message.contains("synthetic private owner text"));
    let event = receive(&notifications);
    assert_eq!(event.event, "future.event");
    assert!(!event.stale);
    let result = client
        .call("system.ping", "op-ping", json!({}), Duration::from_secs(2))
        .unwrap();
    assert_eq!(result["pong"], true);
    client.close();
}

#[test]
fn owner_error_data_reaches_the_fault_and_invalid_data_keeps_the_fixed_text() {
    let fixture = OwnerFixture::new();
    let (client, _notifications) = fixture.open("future-vocabulary");
    let call = |params: Value| {
        client
            .call(
                "synthetic.error-data",
                "op-error-data",
                params,
                Duration::from_secs(2),
            )
            .unwrap_err()
    };
    let gate = call(json!({"fixture": "error-gate-refusal"}));
    assert_eq!(gate.code, "owner_repair_required");
    let refusals = gate.refusals.as_ref().unwrap();
    assert_eq!(refusals.items.len(), 2);
    assert!(refusals.items[0].repair.is_some());
    assert!(!gate.plain().contains("yard -Y default start"));
    assert!(!gate.plain().contains("release activation is blocked"));
    let invalid = call(
        json!({"fixture": "error-config-refusal", "data": {"schemaVersion": 1,
        "refusals": [{"source": "config", "code": "x", "text": "a\u{1b}[31m"}]}}),
    );
    assert_eq!(invalid.code, "plan_failed");
    assert_eq!(invalid.refusals, None);
    assert!(!invalid.summary().contains("plan init"));
    let result = client
        .call("system.ping", "op-ping", json!({}), Duration::from_secs(2))
        .unwrap();
    assert_eq!(result["pong"], true);
    client.close();
}

/// Subyard answers a cleanup without anything to do like a request that it cannot plan.
#[test]
fn a_missing_plan_is_not_called_nothing_to_do() {
    let fault = public_fault("operation_steps_unsupported");
    assert_eq!(fault.code, "operation_steps_unsupported");
    assert!(fault.message.contains("or this Subyard release cannot"));
}

fn logged(
    fixture: &OwnerFixture,
    log: &Arc<crate::diagnostics::DiagnosticLog>,
    mode: &str,
) -> Result<RpcClient, NativeError> {
    RpcClient::open_tracked_attempt(
        fixture.command(mode),
        PRODUCT_VERSION,
        Arc::new(|_| {}),
        None,
        None,
        Some(log.clone()),
    )
}

#[test]
fn rpc_failures_are_logged_as_closed_facts_without_values() {
    use crate::diagnostics::{Class, Structure};
    let fixture = OwnerFixture::new();
    let log = crate::diagnostics::DiagnosticLog::new(fixture.store_root());
    let client = logged(&fixture, &log, "future-vocabulary").unwrap();
    #[derive(Debug, Deserialize)]
    #[allow(dead_code)]
    struct Count {
        count: u64,
    }
    #[derive(Debug, Deserialize)]
    #[allow(dead_code)]
    struct Total {
        total: u64,
    }
    let value = client
        .call(
            "synthetic.bad-result",
            "op-bad",
            json!({}),
            Duration::from_secs(2),
        )
        .unwrap();
    let invalid: Result<Count, _> = client.decode("owner.inventory", value.clone());
    assert_eq!(invalid.unwrap_err().code, "invalid_response");
    let missing: Result<Total, _> = client.decode("owner.inventory", value);
    assert_eq!(missing.unwrap_err().code, "invalid_response");
    let _ = client
        .call(
            "synthetic.error-data",
            "op-error-data",
            json!({"fixture": "error-config-refusal", "data": {"schemaVersion": 9, "refusals": []}}),
            Duration::from_secs(2),
        )
        .unwrap_err();
    let failed = client
        .call(
            "synthetic.exit",
            "op-exit",
            json!({}),
            Duration::from_secs(2),
        )
        .unwrap_err();
    assert_eq!(failed.code, "disconnected");
    client.close();
    let facts: Vec<_> = log
        .records()
        .into_iter()
        .map(|record| {
            assert!(record.at > 0);
            (
                record.class,
                record.method,
                record.code,
                record.request.is_empty(),
                record.structure,
                record.path,
            )
        })
        .collect();
    let fact = |class, method: &str, code: &str, request: bool, structure, path: &str| {
        (
            class,
            method.to_string(),
            code.to_string(),
            request,
            structure,
            path.to_string(),
        )
    };
    // Test-only methods are outside the vocabulary.
    assert_eq!(
        facts,
        vec![
            fact(
                Class::InvalidResponse,
                "owner.inventory",
                "invalid_response",
                true,
                Some(Structure::InvalidType),
                "Count"
            ),
            fact(
                Class::InvalidResponse,
                "owner.inventory",
                "invalid_response",
                true,
                Some(Structure::MissingField),
                "Total.total"
            ),
            fact(
                Class::ErrorDataRejected,
                "unknown",
                "plan_failed",
                false,
                None,
                ""
            ),
            fact(Class::OwnerError, "unknown", "plan_failed", false, None, ""),
            fact(
                Class::Disconnected,
                "unknown",
                "disconnected",
                false,
                None,
                ""
            ),
        ]
    );
    let file = fixture.store_root().join(crate::diagnostics::FILE);
    let raw = fs::read_to_string(&file).unwrap();
    for (index, marker) in [
        "SECRET",
        "hunter2",
        "/home/operator",
        "plan init",
        "HOST_LINKS",
    ]
    .iter()
    .enumerate()
    {
        assert!(
            !raw.contains(marker),
            "fixture marker {index} reached the log"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn closing_the_session_and_negotiation_failures_are_logged_only_when_they_are_failures() {
    use crate::diagnostics::Class;
    let fixture = OwnerFixture::new();
    let log = crate::diagnostics::DiagnosticLog::new(fixture.store_root());
    let client = logged(&fixture, &log, "future-vocabulary").unwrap();
    let call = client
        .begin("synthetic.hold", "op-hold", json!({}))
        .unwrap();
    client.close();
    // Closing cancels the held request; its failure is not logged.
    assert!(client.wait(call, Duration::from_secs(2)).is_err());
    assert_eq!(
        log.records(),
        vec![],
        "an intentional close is not a failure"
    );
    for mode in ["revision-missing", "capability-missing"] {
        assert!(logged(&fixture, &log, mode).is_err());
    }
    let missing = Command::new(fixture.store_root().join("missing-program"));
    assert!(RpcClient::open_tracked_attempt(
        missing,
        PRODUCT_VERSION,
        Arc::new(|_| {}),
        None,
        None,
        Some(log.clone())
    )
    .is_err());
    let facts: Vec<_> = log
        .records()
        .into_iter()
        .map(|record| (record.class, record.code))
        .collect();
    assert_eq!(
        facts,
        vec![
            (Class::IncompatibleEngine, "incompatible_engine".to_string()),
            (Class::IncompatibleEngine, "capability_missing".to_string()),
            (
                Class::TransportUnavailable,
                "transport_unavailable".to_string()
            ),
        ]
    );
}

#[test]
fn closing_lets_a_slow_owner_unwind_its_operation_and_report_the_outcome() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("slow-unwind");
    let call = client
        .begin("operation.execute", "operation-1", json!({}))
        .unwrap();
    assert_eq!(receive(&notifications).event, "operation.started");
    client.close();
    assert_eq!(fixture.unwound(), "cancel eof finished");
    assert_eq!(
        client.wait(call, Duration::from_secs(2)).unwrap_err().code,
        "cancelled"
    );
    #[cfg(unix)]
    fixture.assert_child_reaped();
}

#[test]
#[cfg(unix)]
fn an_owner_that_outlives_the_bound_is_terminated_and_its_outcome_stays_unknown() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("ignores-cancel");
    let call = client
        .begin("operation.execute", "operation-1", json!({}))
        .unwrap();
    assert_eq!(receive(&notifications).event, "operation.started");
    client.engine.close_within(Grace {
        operation: Duration::from_millis(300),
        ..GRACE
    });
    assert_eq!(fixture.unwound(), "cancel eof terminated");
    assert_eq!(
        client.wait(call, Duration::from_secs(2)).unwrap_err().code,
        "disconnected"
    );
    fixture.assert_child_reaped();
}

#[test]
fn closing_cancels_an_operation_whose_earlier_cancellation_was_lost() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("slow-unwind");
    let _call = client
        .begin("operation.execute", "operation-1", json!({}))
        .unwrap();
    assert_eq!(receive(&notifications).event, "operation.started");
    // What a timed-out waiter leaves behind when the queue refuses its cancellation.
    client.engine.shared.pending.lock().unwrap().clear();
    client.close();
    assert_eq!(fixture.unwound(), "cancel eof finished");
}

#[test]
fn an_operation_whose_waiter_gave_up_still_gets_time_to_unwind() {
    let fixture = OwnerFixture::new();
    let (client, notifications) = fixture.open("slow-unwind");
    let call = client
        .begin("operation.execute", "operation-1", json!({}))
        .unwrap();
    assert_eq!(receive(&notifications).event, "operation.started");
    assert_eq!(
        client
            .wait(call, Duration::from_millis(20))
            .unwrap_err()
            .code,
        "rpc_timeout"
    );
    client.close();
    assert_eq!(fixture.unwound(), "cancel eof finished");
}

/// Writes an executable from a child process. A write handle opened here could leak
/// into a process that a parallel test forks, and starting the script would then fail
/// with "text file busy".
#[cfg(unix)]
pub(crate) fn write_script(path: &std::path::Path, text: &str) {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "umask 077 && cat >\"$0\" && chmod 700 \"$0\""])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

/// A stand-in named like the real tool, so the session reads its failure the same way.
#[cfg(unix)]
fn failing_tool(fixture: &OwnerFixture, name: &str, stderr: &str, code: i32) -> NativeError {
    let tool = fixture.root.join(name);
    write_script(
        &tool,
        &format!("#!/bin/sh\ncat >&2 <<'END'\n{stderr}\nEND\nexit {code}\n"),
    );
    RpcClient::open_tracked_attempt(
        Command::new(tool),
        PRODUCT_VERSION,
        Arc::new(|_| {}),
        None,
        None,
        Some(crate::diagnostics::DiagnosticLog::new(fixture.store_root())),
    )
    .err()
    .unwrap()
}

#[test]
#[cfg(unix)]
fn failures_to_open_a_session_name_their_cause_without_captured_text() {
    let fixture = OwnerFixture::new();
    let cases = [
        (
            "@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\nThe fingerprint is SHA256:private-marker.\nHost key verification failed.\r",
            255,
            "ssh_host_key_changed",
            "Review server key",
        ),
        (
            "Unable to negotiate with 192.0.2.1 port 22: no matching host key type found. Their offer: private-marker",
            255,
            "ssh_host_key_changed",
            "Review server key",
        ),
        (
            "private-marker@example.test: Permission denied (publickey).",
            255,
            "ssh_authentication_failed",
            "a key of yours",
        ),
        (
            "Received disconnect from 192.0.2.1 port 22:2: Too many authentication failures",
            255,
            "ssh_authentication_failed",
            "a key of yours",
        ),
        (
            "ssh: connect to host private-marker port 22: Connection refused",
            255,
            "ssh_unreachable",
            "address",
        ),
        (
            "ssh: Could not resolve hostname private-marker: Name or service not known",
            255,
            "ssh_unreachable",
            "address",
        ),
        // A banner cannot decide the cause that OpenSSH reports last.
        (
            "Host key verification failed. private-marker banner\nuser@host: Permission denied (publickey).",
            255,
            "ssh_authentication_failed",
            "a key of yours",
        ),
        (
            "private-marker of a login script\nveranda: yard not found",
            127,
            "yard_not_installed",
            "is not on this server",
        ),
        (
            "yard: 1: exec: private-marker: not found",
            127,
            "transport_unavailable",
            "does not start",
        ),
        ("private-marker", 255, "disconnected", "ended"),
        (
            "Host key verification failed. private-marker",
            1,
            "disconnected",
            "ended",
        ),
    ];
    for (stderr, code, expected, action) in cases {
        let error = failing_tool(&fixture, "ssh", stderr, code);
        assert_eq!(error.code, expected, "{stderr}");
        assert!(error.message.contains(action), "{}", error.message);
        assert!(!error.summary().contains("private-marker"));
    }
    // The phrases belong to OpenSSH only.
    assert_eq!(
        failing_tool(&fixture, "yard", "Host key verification failed.", 255).code,
        "disconnected"
    );
    let log = fs::read_to_string(fixture.store_root().join(crate::diagnostics::FILE)).unwrap();
    assert!(log.contains("ssh_host_key_changed") && !log.contains("private-marker"));
    for (tool, expected) in [("yard", "yard_not_found"), ("ssh", "ssh_tool_unavailable")] {
        let missing = Command::new(fixture.root.join("absent").join(tool));
        let error = RpcClient::open(missing, PRODUCT_VERSION, Arc::new(|_| {}))
            .err()
            .unwrap();
        assert_eq!(error.code, expected);
    }
}
