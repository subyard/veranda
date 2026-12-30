"""Drive the installed desktop and its replacement on a private display."""
import hashlib
import http.server
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
import time

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

assert os.geteuid() and Path('/run/veranda-disposable').exists()
case = sys.argv[1]
home = Path.home() / case
home.mkdir(mode=0o700)
store = home / 'subyard/veranda'
store.mkdir(parents=True, mode=0o700)
os.umask(0o077)
source = Path(sys.argv[2])
owner = (source/'desktop/src/window_tests.rs').read_text().split('const OWNER: &str = r#"', 1)[1].split('"#;', 1)[0]
revision = re.search(r'CONTRACT_REVISION: u32 = (\d+)', (source/'client/src/vocabulary.rs').read_text())[1]
(home/'yard').write_text(owner.replace('CONTRACT_REVISION', revision))
(home/'yard').chmod(0o700)
(home/'yards').write_text('[["default", ["one", "two"], {}]]')
os.environ.update(PATH=str(home)+':'+os.environ['PATH'], XDG_DATA_HOME=str(home),
                  VERANDA_WINDOW_FRAMES=str(source/'contract/yard-rpc/v1/fixtures'))
servers = dict(schemaVersion=1, revision=1, selectedConnectionId=None, connections=[dict(
    id='server', hostId='remote', destination='user@example.invalid', auth=dict(kind='agent'),
    publicHostKey='ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEB',
    fingerprint='SHA256:'+'A'*43)])
drafts = [dict(scope=dict(connection=None, host='local', yard=None), field='create:name', value='work')]
(store/'connections.json').write_text(json.dumps(servers))
(store/'navigation.json').write_text(json.dumps(dict(schemaVersion=2, connectionId=None,
    yardName='default', yardId=None, tab='Settings')))
(store/'desktop.json').write_text(json.dumps(dict(schema=2, drafts=drafts, operations=[], advanced=True)))

interrupted = case in ('retry', 'restore')
if interrupted:
    state = json.loads((store/'desktop.json').read_text())
    state['update'] = dict(pending=['0.1.0', '0.1.1'])
    (store/'desktop.json').write_text(json.dumps(state))
package = Path('broken.deb' if case == 'broken' else 'gui-new.deb').read_bytes()
files = {'subyard-veranda_0.1.1_amd64.deb': package, 'update.json': json.dumps(dict(
    schema=1, version='0.1.1', notes='Save settings for several yards at once.',
    size=dict(amd64=len(package), arm64=len(package)))).encode()}
files['subyard-veranda_0.1.1.sigstore.json'] = json.dumps({
    'VERANDA_UNSIGNED_TEST_ORIGIN': 'refs/tags/v0.1.1',
    'predicateType': 'https://slsa.dev/provenance/v1',
    'subject': [dict(name=k, digest=dict(sha256=hashlib.sha256(v).hexdigest())) for k,v in files.items()]
}).encode()
downloads = []


class Release(http.server.BaseHTTPRequestHandler):
    def do_HEAD(self):
        assert self.path == '/latest'
        self.send_response(200)
        self.send_header('Location', base+'/tag/v0.1.1')
        self.end_headers()

    def do_GET(self):
        name = self.path.removeprefix('/download/v0.1.1/')
        body = files[name]
        downloads.append(name)
        self.send_response(200)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Release)
base = 'http://127.0.0.1:'+str(server.server_port)
os.environ['VERANDA_TEST_RELEASES'] = base
threading.Thread(target=server.serve_forever, daemon=True).start()


def widgets(node):
    yield node
    for i in range(node.get_child_count()):
        part = node.get_child_at_index(i)
        if part:
            yield from widgets(part)


def wait(name, click=False):
    end = time.monotonic()+100
    while time.monotonic() < end:
        time.sleep(.2)
        names = []
        try:
            for part in widgets(Atspi.get_desktop(0)):
                label = part.get_name() or ''
                if label:
                    names.append(label)
                if name in label and (not click or part.get_n_actions() and part.do_action(0)):
                    print(case, label, flush=True)
                    return
        except GLib.Error:
            pass
    raise AssertionError((name, names[:80]))


first = subprocess.Popen(['/usr/bin/subyard-veranda'])
if interrupted:
    wait('The update was interrupted')
    wait('Review', True)
    wait('Install again' if case == 'retry' else 'Go back to 0.1.0', True)
else:
    wait('Review update', True)
    wait('Save settings for several yards')
    assert not any(f.endswith('.deb') for f in downloads)
    wait('Download and install', True)
if case == 'refused':
    wait('Nothing was installed. Veranda 0.1.0 keeps running.')
    wait('Try again', True)
    wait('Review update', True)
    wait('Later', True)
    assert first.poll() is None
    assert not json.loads((store/'desktop.json').read_text())['update']['pending']
    print('refused authorization kept the window usable and cleared the marker')
    sys.exit(0)
if case == 'broken':
    wait('Go back to 0.1.0', True)
    wait('did not start on this computer')
elif case == 'restore':
    wait('Veranda 0.1.0 runs now')
else:
    wait('Veranda 0.1.1 runs now')
assert first.wait(timeout=10) == 0
time.sleep(1)
state = json.loads((store/'desktop.json').read_text())
assert state['advanced'] and state['drafts'] == drafts and not state.get('update', {}).get('pending')
assert (state.get('update', {}).get('skipped') == '0.1.1') == (case == 'broken')
assert json.loads((store/'connections.json').read_text()) == servers
assert json.loads((store/'navigation.json').read_text())['tab'] == 'Settings'
print(case, 'replacement kept the page, servers, settings and drafts')
