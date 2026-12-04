#!/usr/bin/env python3
"""Host-free tests of the e2e.yml helpers dev/ci/plan-e2e.py and dev/ci/e2e-evidence.py."""
import base64
import contextlib
import importlib.util
import io
import json
from pathlib import Path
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
        ]})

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
        self.assertEqual(argv[-3:], ['--', 'user@127.0.0.1', 'yard'])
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

    def test_missing_result_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            log = Path(temporary) / "short.log"
            log.write_text("no result\n")
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(evidence.main(log, Path(temporary) / "out"), 1)


if __name__ == "__main__":
    unittest.main()
