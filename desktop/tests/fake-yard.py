#!/usr/bin/env python3
"""A synthetic `yard rpc --stdio` whose operations ask for a password the way `sudo` does.

It never starts the real tool. What it receives goes to files below VERANDA_FAKE_ROOT, so that a
test can search them. script.json there holds the questions with the digest of each right answer.
"""
import datetime
import hashlib
import json
import os
from pathlib import Path
import signal
import struct
import subprocess
import sys
import threading
import time

ROOT = Path(os.environ['VERANDA_FAKE_ROOT'])
FIXTURES = Path(os.environ['VERANDA_FAKE_FIXTURES'])
SCRIPT = json.loads((ROOT / 'script.json').read_text())
YARD = sys.argv[sys.argv.index('-Y') + 1] if '-Y' in sys.argv else 'default'
source, sink = sys.stdin.buffer, sys.stdout.buffer
writing, noting = threading.Lock(), threading.Lock()


def note(name, value):
    with noting, open(ROOT / name, 'ab') as output:
        output.write(json.dumps(value).encode() + b'\n')


def send(**value):
    body = json.dumps({'version': 1, **value}).encode()
    with writing:
        sink.write(struct.pack('>I', len(body)) + body)
        sink.flush()


def fixture(name):
    return json.loads((FIXTURES / (name + '.json')).read_text())['result']


class Operation:
    """One execution: it asks as often as `sudo` and ends at a limit or a cancel frame."""

    def __init__(self, request):
        self.request = request
        self.ended = None
        self.helper = None
        self.lock = threading.Lock()

    def end(self, reason):
        with self.lock:
            self.ended = self.ended or reason
            if self.helper and self.helper.poll() is None:
                os.killpg(self.helper.pid, signal.SIGKILL)

    def ask(self, prompt):
        with self.lock:
            if self.ended:
                return None
            self.helper = subprocess.Popen(
                # The process is noted before it becomes the helper, which can ask at once.
                ['/bin/sh', '-c', 'echo "{\\"pid\\": $$}" >> "$0"; exec "$@"', ROOT / 'helpers',
                 os.environ['SUDO_ASKPASS'], prompt], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                stderr=open(ROOT / 'helper-stderr', 'ab'), env={**os.environ, 'LC_ALL': 'C'},
                close_fds=True, start_new_session=True)
        output = self.helper.communicate()[0]
        # The length and the line end only: the answer itself must be in no file.
        note('answers', {'code': self.helper.returncode, 'size': len(output), 'line': output.endswith(b'\n')})
        return output

    def authorize(self):
        """What the tool reports: None if it granted the right, else the refusal."""
        if 'SUDO_ASKPASS' not in os.environ:
            return 'root-authorization-unavailable'
        for _ in range(3):
            for question in SCRIPT['questions']:
                output = self.ask(question['prompt'])
                if self.ended == 'limit':
                    return 'root-authorization-timed-out'
                if not output:
                    return 'root-authorization-failed'
                if hashlib.sha256(output[:-1]).hexdigest() != question['sha256']:
                    break
            else:
                return None
        return 'root-authorization-failed'

    def run(self):
        limit = threading.Timer(SCRIPT.get('limit', 60), self.end, ['limit'])
        limit.daemon = True
        limit.start()
        refusal = self.authorize()
        limit.cancel()
        note('outcomes', self.ended if self.ended == 'cancelled' else refusal or 'granted')
        reply = {'type': 'response', 'id': self.request['id'], 'operationId': self.request['operationId']}
        if self.ended == 'cancelled':
            send(**reply, error={'code': 'cancelled', 'message': 'cancelled'})
        elif refusal:
            text = 'a step needs root on the host and did not get it'
            send(**reply, error={'code': 'operation_failed', 'message': 'private owner text', 'data': {
                'schemaVersion': 1, 'refusals': [{'source': 'host', 'code': refusal, 'text': text}]}})
        else:
            plan = dict(plans[self.request['operationId']], confirmed=True)
            send(**reply, result={'plan': plan, 'result': {'status': 'ok'}})
        running.pop(self.request['operationId'], None)


def answer(request):
    method, operation = request['method'], request.get('operationId') or request['id']
    if method == 'rpc.negotiate':
        result = fixture('negotiate')
        result['contractRevision'] = 7
        result['capabilities'] += ['root-authorization-v1', 'root-password-input-v1']
        # The negotiation is bound to no operation.
        return send(type='response', id=request['id'], result=result)
    if method == 'operation.execute':
        running[operation] = Operation(request)
        return threading.Thread(target=running[operation].run).start()
    if method == 'operation.plan':
        result = fixture('operation-exact')
        plans[operation] = result['plan']
        result['plan'].update(operationId=operation, command=request['params']['command'])
        result['plan']['privilege'] = {'root': 'required', 'authorization': 'prompt', 'steps': ['config.write']}
        expires = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(seconds=300)
        result['expiresAt'] = expires.isoformat().replace('+00:00', 'Z')
    elif method == 'context.get':
        result = dict(fixture('context'), yardName=YARD)
    elif method == 'owner.inventory':
        result = fixture('owner-inventory')
        result['yards'].append(dict(result['yards'][0], name='work', projects=[]))
    else:
        result = {}
    return send(type='response', id=request['id'], operationId=operation, result=result)


plans, running = {}, {}
note('process', {'pid': os.getpid(), 'arguments': sys.argv, 'environment': dict(os.environ)})
while len(header := source.read(4)) == 4:
    request = json.loads(source.read(struct.unpack('>I', header)[0]))
    note('frames', request)
    if request['type'] == 'cancel':
        if request['operationId'] in running:
            running[request['operationId']].end('cancelled')
    else:
        answer(request)
# A half-closed session finishes what it accepted.
while running:
    time.sleep(0.01)
