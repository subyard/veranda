#!/usr/bin/env python3
"""Regression for the shared runner's isolated Linux temporary-path probe."""
from contextlib import redirect_stderr, redirect_stdout
import importlib.util
import io
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location("veranda_checks", Path(__file__).with_name("check-veranda.py"))
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class RustTemporaryPathTest(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "linux", "Linux symlink TMPDIR probe")
    def test_child_environment_failure_and_cleanup(self):
        env = {"TMPDIR": "/synthetic-original", "FIXTURE": "inherited", "RUSTUP_TOOLCHAIN": "uninstalled-override"}
        original = dict(env)
        ambient = dict(os.environ)
        paths = []

        def child(_name, command, child_env):
            self.assertEqual(command[:3], ["cargo", "+stable", "test"])
            alias = Path(child_env["TMPDIR"])
            self.assertTrue(alias.is_symlink())
            self.assertTrue(alias.resolve().is_dir())
            self.assertEqual(alias.resolve().stat().st_mode & 0o777, 0o700)
            self.assertEqual(alias.parent.stat().st_mode & 0o777, 0o700)
            self.assertEqual(alias.parent.parent, Path("/tmp"))
            self.assertEqual(child_env, dict(original, TMPDIR=str(alias), VERANDA_TEST_ENGINES="0.0.1=/engine"))
            self.assertEqual(env, original)
            self.assertEqual(dict(os.environ), ambient)
            paths.append(alias)
            return 7

        with patch.object(runner, "check", side_effect=child) as check, \
                patch.object(runner, "locked_engines", return_value="0.0.1=/engine"):
            self.assertEqual(runner.rust_check(env), 7)
            check.assert_called_once()
        self.assertEqual(env, original)
        self.assertEqual(dict(os.environ), ambient)
        self.assertFalse(paths[0].is_symlink())
        self.assertFalse(paths[0].parent.exists())


class ContractArgumentsTest(unittest.TestCase):
    def test_help_and_unknown_arguments_download_nothing(self):
        script = str(Path(__file__).with_name("check-contract.py"))
        for argument, code in (("--help", 0), ("-h", 0), ("--unknown", 2), ("unknown", 2)):
            with self.subTest(argument), patch.object(sys, "argv", [script, argument]), \
                    patch("urllib.request.urlopen", side_effect=AssertionError("download")) as download, \
                    redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as ended:
                    runpy.run_path(script, run_name="__main__")
                self.assertEqual(ended.exception.code, code)
                download.assert_not_called()


class ShippedDesktopTest(unittest.TestCase):
    def check(self, measured, shipped):
        """Run the check with a cargo that answers each query with (output, exit status)."""
        with tempfile.TemporaryDirectory(prefix="veranda-shipped-") as temporary:
            cargo = Path(temporary, "cargo")
            cargo.write_text("#!/bin/sh\ncase \"$*\" in\n"
                             f"*--features*) echo '{measured[0]}'; exit {measured[1]};;\n"
                             f"*) echo '{shipped[0]}'; exit {shipped[1]};;\nesac\n")
            cargo.chmod(0o700)
            return subprocess.run(["bash", str(Path(__file__).with_name("check-shipped-desktop.sh"))],
                                  env=dict(os.environ, PATH=f"{temporary}:{os.environ['PATH']}"),
                                  capture_output=True).returncode

    @unittest.skipUnless(sys.platform == "linux", "the check runs on Linux only")
    def test_a_linked_crate_and_every_failed_query_fail_the_check(self):
        linked, clean = "subyard-veranda-measurement v0.1.0", "subyard-veranda v0.1.0"
        self.assertEqual(self.check((linked, 0), (clean, 0)), 0)
        for measured, shipped in (
            ((linked, 0), (linked, 0)), ((clean, 0), (clean, 0)),
            ((linked, 0), (clean, 101)), ((linked, 101), (clean, 0)),
        ):
            with self.subTest(measured=measured, shipped=shipped):
                self.assertNotEqual(self.check(measured, shipped), 0)


class RustLintTest(unittest.TestCase):
    def test_lint_failure_does_not_skip_independent_checks(self):
        env = {"FIXTURE": "inherited", "RUSTUP_TOOLCHAIN": "uninstalled-override"}
        with patch.object(runner, "check", side_effect=[7, 9]) as check:
            self.assertEqual(runner.rust_lint(env), 7)
        self.assertEqual(check.call_args_list, [
            unittest.mock.call("Rust formatting", [
                "cargo", "+stable", "fmt", "--manifest-path", "client/Cargo.toml", "--check"], env),
            unittest.mock.call("Rust Clippy", [
                "cargo", "+stable", "clippy", "--manifest-path", "client/Cargo.toml",
                "--locked", "--all-targets", "--", "-D", "warnings"], env),
        ])
        self.assertEqual(env, {"FIXTURE": "inherited", "RUSTUP_TOOLCHAIN": "uninstalled-override"})

    def test_success(self):
        with patch.object(runner, "check", return_value=0):
            self.assertEqual(runner.rust_lint({}), 0)

    def test_rust_only_includes_lints_and_tests_after_failure(self):
        with patch.object(sys, "argv", ["check-veranda.py", "--rust-only"]), \
                patch.object(runner, "check", return_value=0) as vocabulary, \
                patch.object(runner, "rust_lint", return_value=7) as lint, \
                patch.object(runner, "rust_check", return_value=9) as tests:
            self.assertEqual(runner.main(), 7)
        vocabulary.assert_any_call("generated Rust RPC vocabulary", [
            sys.executable, "dev/generate-vocabulary.py", "--check"], lint.call_args.args[0])
        lint.assert_called_once()
        tests.assert_called_once_with(lint.call_args.args[0])


class LockedEngineTest(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "linux", "released engines exist for Linux")
    def test_fetch_failure_still_runs_other_tests_and_fails(self):
        commands = []

        def child(_name, command, child_env):
            commands.append(command)
            self.assertNotIn("VERANDA_TEST_ENGINES", child_env)
            return 0

        with patch.object(runner, "check", side_effect=child), \
                patch.object(runner, "locked_engines", return_value=None):
            self.assertEqual(runner.rust_check({}), 1)
        self.assertEqual(commands[0][-3:], ["--", "--skip", "released_engines_negotiate_with_native_rust_client"])

    def test_contract_check_runs_only_on_linux_full_checks_and_does_not_stop_rust(self):
        for platform, argv, expected in (("linux", [], True), ("linux", ["--rust-only"], False),
                                         ("win32", [], False), ("darwin", [], False)):
            with self.subTest(platform=platform, argv=argv), \
                    patch.object(sys, "platform", platform), \
                    patch.object(sys, "argv", ["check-veranda.py", *argv]), \
                    patch.object(runner, "check", side_effect=lambda name, *_: 5 if name.startswith("contract") else 0) as check, \
                    patch.object(runner, "rust_lint", return_value=0), \
                    patch.object(runner, "rust_check", return_value=0) as tests:
                code = runner.main()
                names = [call.args[0] for call in check.call_args_list]
                self.assertEqual(any(name.startswith("contract") for name in names), expected)
                self.assertEqual(code, 5 if expected else 0)
                tests.assert_called_once()


if __name__ == "__main__":
    unittest.main()
