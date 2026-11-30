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
    line = output.getvalue()
    assert line.startswith("matrix=") and line.count("\n") == 1, line
    return json.loads(line.removeprefix("matrix="))


class PlanTests(unittest.TestCase):
    def test_default_is_the_scheduled_lanes_on_current_and_previous(self):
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
