#!/usr/bin/env python3
"""Host-free tests of the e2e.yml helpers dev/ci/plan-e2e.py and dev/ci/e2e-evidence.py."""
import base64
import contextlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), HERE / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


plan = load("plan-e2e")
evidence = load("e2e-evidence")


def matrix(*names):
    output = io.StringIO()
    with contextlib.redirect_stdout(output):
        plan.main(list(names))
    line = output.getvalue().splitlines()[0] + "\n"
    assert line.startswith("matrix=") and line.count("\n") == 1, line
    return json.loads(line.removeprefix("matrix="))


class PlanTests(unittest.TestCase):
    def test_default_lanes_run_on_current_and_previous(self):
        lock = json.loads((HERE.parent / "engines.json").read_text())
        versions = sorted((entry["version"] for entry in lock["engines"]),
                          key=lambda version: tuple(map(int, version.split("."))))
        self.assertEqual(matrix(), {"include": [
            {"lane": "x11", "engine": versions[-1], "options": "--x11"},
            {"lane": "wayland", "engine": versions[-1], "options": ""},
            {"lane": "x11-previous", "engine": versions[0], "options": "--x11"},
            {"lane": "release-gui", "engine": versions[-1], "options": ""},
        ]})

    def test_refused_fixture_does_not_change_admitted_roles(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'dev').mkdir()
            (root / 'dev/engines.json').write_text(json.dumps({
                'engines': [{'version': '0.34.0'}, {'version': '0.35.0'}],
                'refusedEngine': {'version': '0.33.0'}}))
            with patch.object(plan, 'ROOT', root):
                self.assertEqual(matrix('release-gui', 'x11-previous')['include'], [
                    {'lane': 'release-gui', 'engine': '0.35.0', 'options': ''},
                    {'lane': 'x11-previous', 'engine': '0.34.0', 'options': '--x11'}])

    def test_named_lanes_keep_order_without_duplicates(self):
        include = matrix("wayland-ime", "x11-remote-ui", "wayland-ime")["include"]
        self.assertEqual([(row["lane"], row["options"]) for row in include],
                         [("wayland-ime", "--ime"), ("x11-remote-ui", "--x11 --remote --ui")])
        self.assertTrue(all(set(row) == {"lane", "engine", "options"} for row in include))

    def test_unknown_lanes_and_metacharacters_are_refused(self):
        for name in ("bogus", "x11;id", "$(id)", "x11 wayland", "`id`", "x11\nwayland", "", "X11"):
            with self.subTest(name=name), contextlib.redirect_stdout(io.StringIO()) as output:
                with self.assertRaises(SystemExit) as error:
                    plan.main([name])
                self.assertIn("unknown lanes", str(error.exception))
                self.assertEqual(output.getvalue(), "")


class ReleaseGuiTests(unittest.TestCase):
    def test_admission_reports_bounded_inner_failure_on_stderr(self):
        spec = importlib.util.spec_from_file_location('release_gui', HERE.parent / 'e2e/veranda-release-gui.py')
        gui = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gui)
        lock = json.loads((HERE.parent / 'engines.json').read_text())
        def failed_session(*args, stdout, stderr):
            stdout.write('x' * 20000 + '\nTraceback: inner session\nAssertionError: mutation enabled\n')
            return 1, False
        with tempfile.TemporaryDirectory() as temporary, \
             patch('tempfile.mkdtemp', return_value=temporary), \
             patch.object(gui.subprocess, 'check_output', return_value='/unused-engine\n'), \
             patch.object(gui, 'supervise', side_effect=failed_session), \
             contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()) as stderr:
            self.assertEqual(gui.admission(['/unused-gui', lock['engines'][0]['version']]), 1)
        self.assertIn('Traceback: inner session\nAssertionError: mutation enabled\n', stderr.getvalue())
        self.assertLessEqual(len(stderr.getvalue()), 16384)

    @unittest.skipUnless(sys.platform == 'linux', 'Linux child subreaper')
    def test_supervisor_reaps_detached_children_on_exit_and_sigterm(self):
        # A detached grandchild ignores TERM and outlives its original parent.
        child = '''import os, signal, sys, time
from pathlib import Path
marker = Path(sys.argv[1])
if os.fork():
    while not marker.exists(): time.sleep(.01)
    if sys.argv[2] == 'sigterm': time.sleep(60)
    sys.exit(0)
os.setsid()
if os.fork(): os._exit(0)
signal.signal(signal.SIGTERM, signal.SIG_IGN)
marker.write_text(str(os.getpid()))
time.sleep(60)
'''
        worker = '''import importlib.util, json, os, signal, sys, threading, time
from pathlib import Path
root, marker = map(Path, sys.argv[1:3])
spec = importlib.util.spec_from_file_location('gui', root / 'dev/e2e/veranda-release-gui.py')
gui = importlib.util.module_from_spec(spec); spec.loader.exec_module(gui)
def interrupt():
    deadline = time.monotonic() + 10
    while not marker.exists() and time.monotonic() < deadline: time.sleep(.01)
    os.kill(os.getpid(), signal.SIGTERM)
if sys.argv[3] == 'sigterm': threading.Thread(target=interrupt, daemon=True).start()
rc, remaining = gui.supervise(root, [sys.executable, '-c', sys.argv[4], str(marker), sys.argv[3]], 15,
                              stdout=sys.stderr, stderr=sys.stderr)
print(json.dumps([rc, remaining]))
'''
        with tempfile.TemporaryDirectory() as temporary:
            for mode, expected in [('exit', 0), ('sigterm', 124)]:
                with self.subTest(mode=mode):
                    marker = Path(temporary) / mode
                    result = subprocess.run([sys.executable, '-c', worker, str(HERE.parents[1]),
                                             str(marker), mode, child], text=True, capture_output=True, timeout=25)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(json.loads(result.stdout), [expected, False])
                    self.assertFalse(Path('/proc', marker.read_text()).exists())

    def test_refused_release_fetch_uses_its_separate_digest(self):
        spec = importlib.util.spec_from_file_location('fetch', HERE.parent / 'fetch-engines.py')
        fetch = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(fetch)
        lock = json.loads((HERE.parent / 'engines.json').read_text())
        refused = lock['refusedEngine']
        self.assertNotIn(refused['version'], [entry['version'] for entry in lock['engines']])
        with patch.object(fetch.platform, 'machine', return_value='x86_64'), \
             patch.object(fetch.sys, 'platform', 'linux'), \
             patch.object(fetch.sys, 'argv', ['fetch', '--release', refused['version'], '/unused-stage']), \
             patch.object(fetch, 'release', return_value=Path('/unused-engine')) as release, \
             contextlib.redirect_stdout(io.StringIO()) as output:
            fetch.main()
        release.assert_called_once_with(lock['repository'], refused['version'], 'amd64',
                                        refused['sha256']['linux-amd64'], Path('/unused-stage'))
        self.assertEqual(output.getvalue(), '/unused-engine\n')

    def test_admission_rejects_refused_release(self):
        spec = importlib.util.spec_from_file_location('release_gui', HERE.parent / 'e2e/veranda-release-gui.py')
        gui = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(gui)
        lock = json.loads((HERE.parent / 'engines.json').read_text())
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            gui.admission_options(['/unused-gui', lock['refusedEngine']['version']])
        args, _ = gui.admission_options(['/unused-gui', lock['engines'][0]['version']])
        self.assertEqual(args.version, lock['engines'][0]['version'])


class RemoteTests(unittest.TestCase):
    def test_remote_versions_and_gui_independence(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            plan.main(['remote'])
        rows = dict(line.split('=', 1) for line in output.getvalue().splitlines())
        self.assertEqual(json.loads(rows['matrix']), {'include': []})
        versions = [entry['version'] for entry in json.loads((HERE.parent / 'engines.json').read_text())['engines']]
        self.assertEqual(sorted(row['engine'] for row in json.loads(rows['remote'])['include']), sorted({min(versions), max(versions)}))

    def test_remote_role_names_select_only_current_and_previous(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'dev').mkdir()
            (root / 'dev/engines.json').write_text(json.dumps({'engines': [
                {'version': version} for version in ('0.10.0', '0.9.0', '0.11.0')]}))
            output = io.StringIO()
            with patch.object(plan, 'ROOT', root), contextlib.redirect_stdout(output):
                plan.main(['remote'])
            rows = dict(line.split('=', 1) for line in output.getvalue().splitlines())
            self.assertEqual(json.loads(rows['remote'])['include'], [
                {'lane': 'remote', 'engine': '0.11.0', 'options': ''},
                {'lane': 'remote-previous', 'engine': '0.9.0', 'options': ''}])

    def test_fixture_inputs(self):
        spec = importlib.util.spec_from_file_location('remote', HERE.parent / 'e2e/veranda-remote.py')
        remote = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(remote)
        self.assertEqual(remote.validate_version('0.34.0'), '0.34.0')
        for value in ('--help', '0.34.0;id', '../0.34.0', '0.34.0\n'):
            with self.assertRaises(ValueError):
                remote.validate_version(value)
        for port, account in ((0, 'user'), (65536, 'user'), ('22;id', 'user'), (22, '-oBad'), (22, 'user@host')):
            with self.assertRaises(ValueError):
                remote.ssh_owner_argv(Path('/synthetic'), port, account)
        argv = remote.ssh_owner_argv(Path('/synthetic'), '2222', 'user')
        self.assertEqual(argv[-3:-1], ['--', 'user@127.0.0.1'])
        self.assertEqual(remote.ssh_fixture.owner_argv(argv[-1]), ['yard'])
        self.assertIn('IdentityFile=none', argv)
        self.assertIn('StrictHostKeyChecking=yes', argv)


class EvidenceTests(unittest.TestCase):
    def test_only_plain_names_are_written_inside_the_directory(self):
        blob = base64.b64encode(b"data").decode()
        names = ["app.log", "useful.png", "../escape", "/abs", ".hidden", "a/b", "", "x" * 200]
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            log = root / "short.log"
            log.write_text("VERANDA_WAYLAND_LOGS " + json.dumps({name: "text" for name in names}) + "\n"
                           + "VERANDA_GTK_SHORT " + json.dumps({
                               "original_exit_code": 0, "stage": "completed", "backend": "x11",
                               "private_logs": {name: blob for name in names},
                               "screenshots": {name: blob for name in names}}) + "\n")
            out = root / "out"
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(evidence.main(log, out), 0)
            written = sorted(path.relative_to(root).as_posix() for path in root.rglob("*") if path.is_file())
            self.assertEqual(written, ["out/logs/app.log", "out/logs/useful.png", "out/result.json",
                                       "out/screenshots/app.log", "out/screenshots/useful.png", "short.log"])
            result = json.loads((out / "result.json").read_text())
            self.assertNotIn("private_logs", result)
            self.assertNotIn("screenshots", result)

    def test_summary_names_the_command_that_timed_out(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / "short.log"
            log.write_text("VERANDA_GTK_SHORT " + json.dumps({
                "original_exit_code": 1, "stage": "packages", "backend": "wayland",
                "failure_type": "TimeoutExpired", "failure_command": "apt-get update (limit 5 s)"}) + "\n")
            with patch.dict(evidence.os.environ, {"GITHUB_STEP_SUMMARY": ""}), \
                 contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(evidence.main(log, Path(temporary)), 0)
            self.assertEqual(output.getvalue(), "Result: exit 1, stage packages, backend wayland, "
                                                "failure TimeoutExpired: apt-get update (limit 5 s)\n")

    def test_missing_result_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / "short.log"
            log.write_text("no result\n")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(evidence.main(log, Path(temporary) / "out"), 1)


if __name__ == "__main__":
    unittest.main()
