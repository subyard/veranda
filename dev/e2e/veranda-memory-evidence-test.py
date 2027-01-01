#!/usr/bin/python3
"""Host-free completed-case retention and owned cleanup boundary checks."""
import contextlib
import ast
import hashlib
import importlib.util
import io
import json
import os
import shlex
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('memory_evidence', ROOT / 'dev/e2e/veranda-memory-research.py')
memory = importlib.util.module_from_spec(spec)
spec.loader.exec_module(memory)
fixture = memory.fixture


def accessible_driver():
    """The input driver, names for its accessibility interface and a maker of synthetic nodes."""
    spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
    driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
    roles = ('LIST', 'LIST_ITEM', 'LABEL', 'PANEL', 'GROUPING', 'TEXT', 'ENTRY', 'PUSH_BUTTON', 'MENU_ITEM')
    states = ('SHOWING', 'SELECTED', 'FOCUSED', 'EDITABLE', 'DEFUNCT')
    atspi = SimpleNamespace(Role=SimpleNamespace(**{name: name for name in roles}),
                            StateType=SimpleNamespace(**{name: name.lower() for name in states}))
    class Node:
        def __init__(self, role, name, parent=None, states=('showing',)):
            self.role, self.name, self.states, self.pid, self.children = role, name, set(states), 7, []
            self.parent = parent
            if parent is not None: parent.children.append(self)
        def get_parent(self): return self.parent
        def get_child_count(self): return len(self.children)
        def get_child_at_index(self, index): return self.children[index]
        def get_role(self): return self.role
        def get_name(self): return self.name
        def get_description(self): return 'Running'
        def get_process_id(self): return self.pid
        def get_text_iface(self): return self
        def get_state_set(self): return SimpleNamespace(contains=lambda state: state in self.states)
    return driver, atspi, Node


class EvidenceChecks(unittest.TestCase):
    def test_menu_input_needs_the_focus_on_the_first_of_two_entries(self):
        driver, atspi, Node = accessible_driver()
        for focus, entries, expected in ((0, 2, True), (1, 2, False), (None, 2, False), (0, 1, False), (0, 3, False)):
            with self.subTest(focus=focus, entries=entries):
                group = Node('PANEL', '')
                items = [Node('MENU_ITEM', '', group, ('showing', 'focused') if index == focus else ('showing',))
                         for index in range(entries)]
                self.assertEqual(driver.first_menu_item_focused([group, *items], 7, atspi), expected)
        outside = Node('PUSH_BUTTON', 'More actions', None, ('showing', 'focused'))
        self.assertFalse(driver.first_menu_item_focused([outside, group, *items], 7, atspi))

    def test_resource_environment_never_inherits_forced_renderer_or_trace(self):
        spec=importlib.util.spec_from_file_location('measure_default_renderer',ROOT/'dev/measure-veranda.py')
        measure=importlib.util.module_from_spec(spec);spec.loader.exec_module(measure)
        with tempfile.TemporaryDirectory(prefix='veranda-default-renderer-',dir='/tmp') as temporary:
            root=Path(temporary);root.chmod(0o700)
            with patch.dict(os.environ,{'GSK_RENDERER':'cairo','SUBYARD_VERANDA_TRACE':'PRIVATE','DBUS_SESSION_BUS_ADDRESS':'fixture','STORAGE_PATH':str(root/'external')}):
                env=measure.environment(root,':private',root/'engine',gtk=True)
            self.assertNotIn('GSK_RENDERER',env);self.assertNotIn('SUBYARD_VERANDA_TRACE',env)
            self.assertEqual(env['GSK_DEBUG'],'renderer')

    def short(self):
        spec = importlib.util.spec_from_file_location('latency_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        return short, ast.parse((ROOT / 'desktop/wayland-short.py').read_text())

    def test_short_latency_env_is_per_gui_lifecycle_and_never_reaches_drivers_and_services(self):
        short, source = self.short()
        variable = short.latency.OUTPUT_ENV
        assignments = [node for node in ast.walk(source) if isinstance(node, ast.Assign)]
        def assignment(name, predicate=lambda node: True):
            return next(node for node in assignments if any(isinstance(target, ast.Name) and target.id == name for target in node.targets) and predicate(node))
        whitelist = assignment('env', lambda node: isinstance(node.value, ast.Dict))
        app_env, launch, driver = assignment('app_env'), assignment('app'), assignment('driver_env')
        remote, action = assignment('remote_env'), assignment('action')
        service = next(node for node in ast.walk(source) if isinstance(node, ast.FunctionDef) and node.name == 'service')
        for enabled in (False, True):
            with self.subTest(enabled=enabled), tempfile.TemporaryDirectory(prefix='veranda-latency-env-', dir='/tmp') as temporary:
                state = Path(temporary); state.chmod(0o700)
                latencies = short.latency.Latencies(state) if enabled else None
                namespace = dict(vars(short), state=state, args=SimpleNamespace(x11=False, ui=False, engine=state/'runtime/bin/yard-engine', gui=state/'gui'), runtime=state/'runtime',
                                 operator=state/'operator', latencies=latencies, scenario='local', app_log=io.StringIO(),
                                 result={'backend': 'wayland'}, capture=state/'capture')
                with patch.dict(os.environ, {variable: 'PRIVATE_OUTER_VALUE'}), patch.object(short.subprocess, 'Popen', return_value=SimpleNamespace(pid=77)) as popen:
                    for statement in (whitelist, app_env, launch, driver, remote):
                        exec(compile(ast.Module(body=[statement], type_ignores=[]), 'actual-latency-env-path', 'exec'), namespace)
                    gui_env = popen.call_args.kwargs['env']
                    namespace.update(driver=ROOT/'desktop/wayland-input.py', output=io.StringIO())
                    exec(compile(ast.Module(body=[action], type_ignores=[]), 'actual-driver-launch', 'exec'), namespace)
                    self.assertNotIn(variable, popen.call_args.kwargs['env'])
                    with contextlib.ExitStack() as stack, patch.object(short.probe, 'Tree', return_value=SimpleNamespace(stop=lambda process: None)):
                        namespace['stack'] = stack
                        exec(compile(ast.Module(body=[service], type_ignores=[]), 'actual-service-launch', 'exec'), namespace)
                        namespace['service']('owned-service', ['owned-service'])
                        self.assertNotIn(variable, popen.call_args.kwargs['env'])
                for child_env in (namespace['env'], namespace['driver_env'], namespace['remote_env']):
                    self.assertNotIn(variable, child_env)
                if enabled:
                    path = Path(gui_env[variable]); self.assertFalse(path.exists())
                    self.assertEqual(path.parent.stat().st_mode & 0o777, 0o700)
                    self.assertNotEqual(gui_env[variable], latencies.app_env(namespace['env'], 'ime-restore')[variable])
                    path.write_text('')
                    with self.assertRaises(AssertionError): latencies.app_env(namespace['env'], 'local')
                else:
                    self.assertIs(gui_env, namespace['env'])
                    self.assertFalse((state/'latencies').exists())

    def latency_report(self):
        return {'schema_version': 1, 'exit_success': True, 'renderer': 'cairo', 'display': 'x11',
                'latencies': [{'kind': 'local_request', 'micros': 900}, {'kind': 'selection', 'micros': 30}, {'kind': 'selection', 'micros': 20}],
                'unknown': {'selection': 0, 'local_request': 1, 'owner_event': 0, 'reconnect': 0}}

    def test_short_latencies_are_read_only_from_a_private_complete_report(self):
        latency = self.short()[0].latency
        faults = ('missing', 'symlink', 'hardlink', 'mode', 'parent', 'oversize', 'marker', 'not-closed', 'extra', 'bool', 'float',
                  'kind', 'renderer', 'empty', 'failed', 'schema', 'nan', 'duplicate-key')
        for fault in ('none', *faults):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory(prefix='veranda-latencies-', dir='/tmp') as temporary:
                state = Path(temporary); state.chmod(0o700); collector = latency.Latencies(state)
                path = Path(collector.app_env({}, 'local')[latency.OUTPUT_ENV]); log = state/'app.log'
                log.write_bytes(b'Veranda trace: UNKNOWN\n' if fault == 'marker' else b''); log.chmod(0o600)
                value = self.latency_report(); row = value['latencies'][0]
                if fault == 'extra': row['text'] = 'PRIVATE'
                if fault == 'bool': row['micros'] = True
                if fault == 'float': row['micros'] = 1.5
                if fault == 'kind': row['kind'] = 'PRIVATE'
                if fault == 'renderer': value['renderer'] = 'PRIVATE'
                if fault == 'empty': value['latencies'] = []
                if fault == 'failed': value['exit_success'] = False
                if fault == 'schema': value['schema_version'] = 2
                text = json.dumps(value)
                if fault == 'nan': text = text.replace('900', 'NaN')
                if fault == 'duplicate-key': text = text.replace('"micros": 900', '"micros": 900, "micros": 900')
                if fault != 'missing': path.write_text(text); path.chmod(0o600)
                if fault == 'symlink': path.unlink(); path.symlink_to(log)
                if fault == 'hardlink': os.link(path, state/'extra')
                if fault == 'mode': path.chmod(0o644)
                if fault == 'parent': path.parent.chmod(0o755)
                if fault == 'oversize': os.truncate(path, latency.LIMIT + 1)
                result = collector.collect('local', SimpleNamespace(returncode=None if fault == 'not-closed' else 0), log)
                self.assertNotIn('PRIVATE', json.dumps(result))
                self.assertEqual(result['status'], 'passed' if fault == 'none' else 'UNKNOWN')
                if fault == 'none':
                    self.assertEqual(result['kinds']['selection'], {'measured': 2, 'unknown': 0, 'p95_micros': 30, 'max_micros': 30})
                    self.assertEqual(result['kinds']['local_request']['unknown'], 1)
                    self.assertEqual(result['kinds']['reconnect'], {'measured': 0, 'unknown': 0, 'p95_micros': None, 'max_micros': None})

    def test_short_collects_latencies_only_after_a_natural_close(self):
        short, source = self.short()
        wait = next(node for node in ast.walk(source) if isinstance(node, ast.Assign) and isinstance(node.value, ast.Call)
                    and isinstance(node.value.func, ast.Attribute) and ast.unparse(node.value.func) == 'app.wait')
        check = next(node for node in ast.walk(source) if isinstance(node, ast.Assert) and ast.unparse(node.test) == 'app.returncode == 0')
        collect = next(node for node in ast.walk(source) if isinstance(node, ast.If) and ast.unparse(node.test) == 'latencies is not None')
        for mode in ('enabled', 'default', 'timeout', 'exit'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory(prefix='veranda-latency-close-', dir='/tmp') as temporary:
                state = Path(temporary); state.chmod(0o700)
                latencies = short.latency.Latencies(state) if mode != 'default' else None
                if latencies: path = Path(latencies.app_env({}, 'local')[short.latency.OUTPUT_ENV])
                log = state/'app.log'; log.write_bytes(b''); log.chmod(0o600)
                app = SimpleNamespace(returncode=None)
                def wait_app(timeout):
                    self.assertEqual(timeout, 15)
                    if mode == 'timeout': raise subprocess.TimeoutExpired('owned-app', 15)
                    app.returncode = 1 if mode == 'exit' else 0
                    if latencies: path.write_text(json.dumps(self.latency_report())); path.chmod(0o600)
                    return app.returncode
                app.wait = wait_app; lifetime = {}
                namespace = dict(vars(short), lifetime=lifetime, app=app, latencies=latencies, scenario='local', state=state, suffix='')
                def close(): exec(compile(ast.Module(body=[wait, check, collect], type_ignores=[]), 'actual-latency-close-path', 'exec'), namespace)
                if mode in ('timeout', 'exit'):
                    with self.assertRaises(subprocess.TimeoutExpired if mode == 'timeout' else AssertionError): close()
                    self.assertNotIn('latencies', lifetime)
                else:
                    close()
                    self.assertEqual(lifetime['gui_original_exit_code'], 0)
                    self.assertEqual('latencies' in lifetime, mode == 'enabled')

    @contextlib.contextmanager
    def prepared_assets_fixture(self):
        with tempfile.TemporaryDirectory(prefix='veranda-prepared-contract-', dir='/tmp') as temporary:
            root = Path(temporary); root.chmod(0o700)
            assets = root / 'assets'; assets.mkdir(mode=0o700)
            for name in ('runtime', 'image'): (assets / name).mkdir(mode=0o700)
            engine = root / 'yard'; payload = bytearray(64); payload[:4] = b'\x7fELF'; payload[5] = 1; payload[18] = 62
            engine.write_bytes(payload); engine.chmod(0o755)
            archive = assets / 'runtime/subyard-0.99.1-linux-amd64.tar.gz'
            with tarfile.open(archive, 'w:gz') as bundle:
                entry = tarfile.TarInfo('bin/yard-engine'); entry.mode = 0o755; entry.size = len(payload)
                bundle.addfile(entry, io.BytesIO(payload))
            digest = fixture.prepared.digest
            (Path(str(archive) + '.sha256')).write_text(digest(archive) + '  ' + archive.name + '\n')
            (Path(str(archive) + '.manifest.json')).write_text(json.dumps({'version': '0.99.1', 'kind': 'runtime', 'os': 'linux', 'arch': 'amd64'}))
            (Path(str(archive) + '.provenance.json')).write_text(json.dumps({'version': '0.99.1', 'artifact': archive.name, 'sha256': digest(archive)}))
            (assets / 'image/metadata.tar.xz').write_bytes(b'not a native image; validator contract only')
            files = []
            for path in sorted(assets.rglob('*')):
                if path.is_file():
                    path.chmod(0o600)
                    files.append({'path': path.relative_to(assets).as_posix(), 'sha256': digest(path), 'bytes': path.stat().st_size, 'mode': 0o600})
            data = {'schemaVersion': 1, 'engine': {'version': '0.99.1', 'sha256': digest(engine), 'architecture': 'amd64'},
                    'helpers': [], 'runtime': {'bundle': archive.relative_to(assets).as_posix()},
                    'image': {'source': 'images:debian/13', 'fingerprint': 'a' * 64, 'type': 'container', 'architecture': 'x86_64', 'parts': ['image/metadata.tar.xz']}, 'files': files}
            manifest = assets / 'prepared-assets.json'; manifest.write_text(json.dumps(data)); manifest.chmod(0o600)
            yield root, assets, engine, data

    def test_ime_observation_keeps_original_read_order_result_and_bounded_values(self):
        spec = importlib.util.spec_from_file_location('ime_observed_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        proof = dict(owned=True, unique_editor=True, focused=True, same_editor=True)
        for count, text, kind in [(0, '', 'empty'), (1, 'r', 'nonempty'), (0, 'r', 'none'),
                                  (1, None, 'none'), (20, 'x' * 20, 'nonempty')]:
            with self.subTest(count=count, kind=kind):
                calls = []; interface = object()
                api = SimpleNamespace(get_character_count=lambda current: calls.append(('count', current)) or count,
                    get_text=lambda current, start, end: calls.append(('text', current, start, end)) or text)
                plain = driver.interface_text(interface, api); expected = list(calls); calls.clear()
                observation = {'reads': [], 'dropped': 0}
                self.assertEqual(driver.interface_text(interface, api, observation, proof), plain)
                self.assertEqual(calls, expected)
                row = observation['reads'][0]
                self.assertEqual(row['character_count'], count); self.assertEqual(row['normalized_kind'], kind)
                self.assertEqual(row['raw_type'], type(text).__name__)
                self.assertEqual(row['raw_length'], len(text) if isinstance(text, str) else None)
                self.assertEqual(row['codepoints'], [ord(value) for value in text[:16]] if isinstance(text, str) else [])
                self.assertEqual(row['truncated'], isinstance(text, str) and len(text) > 16)
                self.assertEqual(row['proof'], proof)
                with patch.object(driver, 'record_ime_read', side_effect=RuntimeError('PRIVATE_DIAGNOSTIC')):
                    self.assertEqual(driver.interface_text(interface, api, observation, proof), plain)
                self.assertEqual(observation['failure_type'], 'RuntimeError')
                self.assertNotIn('PRIVATE_DIAGNOSTIC', json.dumps(observation))
        observation = {'reads': [], 'dropped': 0}
        for _ in range(20): driver.record_ime_read(observation, 1, 'r', 'r', proof)
        self.assertEqual(len(observation['reads']), 16); self.assertEqual(observation['dropped'], 4)

    def test_ime_observation_preserves_original_composition_failure_and_keys(self):
        spec = importlib.util.spec_from_file_location('ime_observed_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        for enabled in (False, True):
            with self.subTest(enabled=enabled):
                values = iter(['', 'r']); observation = {'reads': [], 'dropped': 0} if enabled else None
                api = SimpleNamespace(get_character_count=lambda _: 0, get_text=lambda *_: next(values))
                keys, captures = [], []
                with self.assertRaisesRegex(AssertionError, '^ime_preedit_committed_early$'):
                    driver.compose_ime(lambda *args: keys.append(args),
                        lambda: driver.interface_text(None, api, observation,
                            dict(owned=True, unique_editor=True, focused=True, same_editor=True)),
                        lambda _: self.fail('wait must not run'), lambda *args: captures.append(args),
                        lambda: self.fail('persist must not run'))
                self.assertEqual(keys, [('-M', 'shift', '-k', 'space', '-m', 'shift'), ('-k', 'r')])
                self.assertEqual(captures, [])
                if enabled: self.assertEqual(observation['reads'][-1]['normalized_kind'], 'none')

    def test_ime_failure_png_uses_original_deadline_identity_and_private_capture(self):
        import socket
        spec = importlib.util.spec_from_file_location('ime_observed_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        for fault in ('none', 'expired', 'identity', 'private-root', 'capture', 'late', 'header', 'symlink'):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory(prefix='veranda-ime-failure-', dir='/tmp') as name:
                root = Path(name); root.chmod(0o700); runtime = root / 'runtime'; runtime.mkdir(mode=0o700)
                with socket.socket(socket.AF_UNIX) as bus:
                    bus.bind(str(runtime / 'wayland-0'))
                    capture = root / 'ime-failure.png'; canary = root / 'canary'; canary.write_bytes(b'preserve')
                    if fault == 'private-root': root.chmod(0o755)
                    if fault == 'symlink': capture.symlink_to(canary)
                    now = [20 if fault == 'expired' else 1]; identity = (os.getuid(), 123, 4, 5)
                    images = {}; lifetime = {'input_exit_code': 1, 'input': {'original_exit_code': 1}}
                    def screenshot(command, **options):
                        self.assertEqual(command, ['grim', '-']); self.assertLessEqual(options['timeout'], 5)
                        if fault == 'capture': raise subprocess.TimeoutExpired(['PRIVATE'], 5)
                        options['stdout'].write(b'bad' if fault == 'header' else b'\x89PNG\r\n\x1a\nowned')
                        if fault == 'late': now[0] = 20
                    with patch.object(short.time, 'monotonic', side_effect=lambda: now[0]), \
                            patch.object(short.input_driver, 'process_identity', return_value=(999, 123, 4, 5) if fault == 'identity' else identity), \
                            patch.object(short.input_driver.subprocess, 'run', side_effect=screenshot) as physical:
                        short.capture_ime_failure(lifetime, SimpleNamespace(pid=77, poll=lambda: None), identity,
                            'wayland', {'WAYLAND_DISPLAY': str(runtime / 'wayland-0')}, capture, 10, images)
                    self.assertEqual(lifetime['input_exit_code'], 1); self.assertEqual(lifetime['input']['original_exit_code'], 1)
                    if fault == 'none':
                        self.assertEqual(lifetime['ime_failure_capture']['status'], 'CAPTURED')
                        self.assertEqual(set(images), {'ime-failure.png'})
                        self.assertEqual(capture.stat().st_mode & 0o777, 0o600)
                    else:
                        self.assertEqual(lifetime['ime_failure_capture']['status'], 'UNKNOWN'); self.assertEqual(images, {})
                        if fault in ('expired', 'identity', 'private-root', 'symlink'): physical.assert_not_called()
                        if fault != 'symlink': self.assertFalse(capture.exists())
                    self.assertEqual(canary.read_bytes(), b'preserve')
                    self.assertNotIn('PRIVATE', json.dumps(lifetime))

    def test_ime_failure_capture_precedes_original_assert_and_survives_retention(self):
        spec = importlib.util.spec_from_file_location('ime_observed_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        tree = ast.parse((ROOT / 'desktop/wayland-short.py').read_text())
        candidates = [n for n in ast.walk(tree) if isinstance(n, ast.If) and len(n.body) == 1
            and isinstance(n.body[0], ast.Expr) and isinstance(n.body[0].value, ast.Call)
            and isinstance(n.body[0].value.func, ast.Name) and n.body[0].value.func.id == 'capture_ime_failure']
        self.assertEqual(len(candidates), 1); call = candidates[0]
        body = next(n.body for n in ast.walk(tree) if isinstance(n, ast.Try) and call in n.body)
        original_assert = body[body.index(call) + 1]
        self.assertEqual(ast.dump(original_assert, include_attributes=False),
                         ast.dump(ast.parse('assert action.returncode == 0').body[0], include_attributes=False))
        for enabled, code in ((True, 1), (False, 1), (True, 0)):
            events = []; namespace = dict(vars(short), args=SimpleNamespace(ime=enabled), scenario='ime',
                result={'backend': 'wayland'}, action=SimpleNamespace(returncode=code), lifetime={}, app=None,
                gui_identity=None, env={}, state=Path('/unused'), deadline=90, ime_failure_images={},
                capture_ime_failure=lambda *args: events.append('capture'))
            actual = compile(ast.Module(body=[call, original_assert], type_ignores=[]), 'actual-ime-capture-admission', 'exec')
            if code:
                with self.assertRaises(AssertionError): exec(actual, namespace)
            else: exec(actual, namespace)
            self.assertEqual(events, ['capture'] if enabled and code else [])
        retain = next(n for n in ast.walk(tree) if isinstance(n, ast.FunctionDef) and n.name == 'retain_evidence')
        with tempfile.TemporaryDirectory(prefix='veranda-ime-retain-', dir='/tmp') as name:
            state = Path(name); state.chmod(0o700); result = {'original_exit_code': 1}
            images = {'ime-failure.png': 'iVBORw0KGgo='}
            namespace = dict(vars(short), state=state, result=result, ime_failure_images=images)
            exec(compile(ast.Module(body=[retain], type_ignores=[]), 'actual-ime-retention', 'exec'), namespace)
            namespace['retain_evidence']()
            self.assertEqual(result['screenshots']['ime-failure.png'], images['ime-failure.png'])
            self.assertEqual(result['original_exit_code'], 1)

    def test_text_content_uses_explicit_interface_despite_accessible_method_collision(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        class Accessible:
            contents = '庭院 مرحبا α'
            def get_text(self):
                raise AssertionError('Accessible accessor must never read content')
        interface = Accessible()
        with self.assertRaises(TypeError):
            interface.get_text(0, -1)  # Exercise the real GI-shaped name collision.
        calls = []
        class TextAPI:
            def get_character_count(value):
                self.assertIs(value, interface)
                return len(value.contents)
            def get_text(value, start, end):
                calls.append((value, start, end))
                # GTK Editable clamps both offsets to Unicode character count.
                length = len(value.contents)
                return value.contents[max(0, min(start, length)):max(0, min(end, length))]
        self.assertEqual(driver.interface_text(interface, TextAPI), '庭院 مرحبا α')
        self.assertNotEqual(len(interface.contents), len(interface.contents.encode('utf-8')))
        self.assertEqual(calls, [(interface, 0, len(interface.contents))])
        with patch.object(TextAPI, 'get_text', return_value=interface.contents[:-1]):
            self.assertIsNone(driver.interface_text(interface, TextAPI))
        for count in (-1, 32769, True):
            with self.subTest(count=count), patch.object(TextAPI, 'get_character_count', return_value=count), \
                    patch.object(TextAPI, 'get_text') as content:
                with self.assertRaisesRegex(AssertionError, 'accessible_text_limit_exceeded'):
                    driver.interface_text(interface, TextAPI)
                content.assert_not_called()

    def test_resource_prepared_assets_requires_gtk_before_native_work(self):
        for flags in ([], ['--configured-fleet'], ['--x11'], ['--short'], ['--diagnostic-gdk-gl']):
            with self.subTest(flags=flags), \
                    patch.object(sys, 'argv', ['resources', '/unused/package.deb', '/unused/engine',
                                              '--prepared-assets', '/unused/assets', *flags]), \
                    patch.object(fixture.subprocess, 'run') as native, \
                    patch.object(fixture.probe, 'command_output') as query, \
                    patch.object(fixture, 'prepared_platform') as platform, \
                    contextlib.redirect_stderr(io.StringIO()) as error:
                with self.assertRaises(SystemExit) as caught: fixture.main()
                self.assertEqual(caught.exception.code, 2)
                self.assertIn('--prepared-assets requires --gtk', error.getvalue())
                native.assert_not_called(); query.assert_not_called(); platform.assert_not_called()
        with patch.object(sys, 'argv', ['resources', '/unused/package.deb', '/unused/engine',
                                       '--gtk', '--diagnostic-gdk-gl', '--prepared-assets', '/unused/assets']), \
                patch.object(fixture.subprocess, 'run') as native, \
                patch.object(fixture.probe, 'command_output') as query, \
                contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit) as caught: fixture.main()
            self.assertEqual(caught.exception.code, 2)
            native.assert_not_called(); query.assert_not_called()

    def test_resource_prepared_assets_forwards_exact_path_and_preserves_unset_and_legacy(self):
        cases = [(['--gtk'], True), (['--gtk', '--short'], True), (['--gtk'], False),
                 ([], False), (['--configured-fleet'], False)]
        for flags, enabled in cases:
            with self.subTest(flags=flags, prepared=enabled), \
                    tempfile.TemporaryDirectory(prefix='veranda-resource-assets-main-', dir='/tmp') as temporary:
                root = Path(temporary); root.chmod(0o700)
                state = root / 'state'; state.mkdir(mode=0o700)
                deb, engine, assets = root / 'candidate.deb', root / 'engine', root / 'assets'
                assets.mkdir(mode=0o700)
                for path in (deb, engine):
                    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
                    os.fchmod(fd, 0o600); os.close(fd)
                events, seen_args, commands = [], [], []
                @contextlib.contextmanager
                def platform(current_state, current_engine, **options):
                    self.assertEqual((current_state, current_engine), (state, engine))
                    events.append('platform-enter')
                    yield
                    events.append('platform-exit')
                def measure(current_state, args, env):
                    self.assertEqual(current_state, state); seen_args.append(args)
                    events.append('gtk' if args.gtk else 'legacy')
                    return {}
                def command(argv, **options):
                    commands.append(argv); return SimpleNamespace(returncode=0)
                def output(argv):
                    if argv[0] == 'dpkg-deb':
                        return 'Package: subyard-veranda\nVersion: 0.99.1\nArchitecture: amd64'
                    if argv[0] == '/usr/bin/subyard-veranda': return 'Subyard Veranda 0.99.1'
                    self.assertEqual(argv, [str(engine), 'version']); return 'yard 0.99.1'
                argv = ['resources', str(deb), str(engine), *flags]
                if enabled: argv += ['--prepared-assets', str(assets)]
                with patch.object(sys, 'argv', argv), \
                        patch.dict(os.environ, {'SUBYARD_E2E_VM': '1', 'SUBYARD_E2E_TYPE': 'android-test'}, clear=True), \
                        patch.object(fixture.os, 'getuid', return_value=1001), \
                        patch.object(fixture, 'recorded_state', return_value=contextlib.nullcontext(state)), \
                        patch.object(fixture.subprocess, 'run', side_effect=command), \
                        patch.object(fixture.probe, 'command_output', side_effect=output), \
                        patch.object(fixture.probe, 'webkit_version') as webkit, \
                        patch.object(fixture, 'prepared_platform', side_effect=platform) as preparation, \
                        patch.object(fixture, 'measure_gtk', side_effect=measure), \
                        patch.object(fixture, 'measure', side_effect=measure), \
                        contextlib.redirect_stdout(io.StringIO()):
                    fixture.main()
                self.assertEqual(len(seen_args), 1)
                configured = '--gtk' in flags or '--configured-fleet' in flags
                if configured:
                    preparation.assert_called_once()
                    self.assertEqual(preparation.call_args.args, (state, engine))
                    if enabled:
                        self.assertEqual(preparation.call_args.kwargs, {'prepared_assets': assets})
                        self.assertIs(preparation.call_args.kwargs['prepared_assets'], seen_args[0].prepared_assets)
                    else: self.assertEqual(preparation.call_args.kwargs, {})
                    self.assertEqual(events, ['platform-enter', 'gtk' if '--gtk' in flags else 'legacy', 'platform-exit'])
                else:
                    preparation.assert_not_called(); self.assertEqual(events, ['legacy'])
                self.assertEqual(webkit.call_count, 0 if '--gtk' in flags else 1)
                installs = [command for command in commands if 'install' in command]
                self.assertEqual(len(installs), 1)
                self.assertEqual(installs[0][:8], ['sudo', '-n', 'env', 'DEBIAN_FRONTEND=noninteractive',
                                                 'apt-get', 'install', '-y', '--no-install-recommends'])
                self.assertEqual(installs[0][-1], str(deb))

    def test_prepared_assets_reject_missing_symlink_digest_engine_and_version(self):
        for fault in ('valid', 'missing', 'symlink', 'digest', 'engine', 'version', 'mode', 'extra'):
            with self.subTest(fault=fault), self.prepared_assets_fixture() as (root, assets, engine, data):
                path = assets / 'image/metadata.tar.xz'
                if fault == 'missing': path.unlink()
                elif fault == 'symlink': path.unlink(); path.symlink_to(engine)
                elif fault == 'digest': path.write_bytes(b'corrupt')
                elif fault == 'engine': engine.write_bytes(engine.read_bytes() + b'changed')
                elif fault == 'mode': path.chmod(0o644)
                elif fault == 'extra': (assets / 'unexpected').touch()
                if fault == 'valid': self.assertEqual(fixture.prepared.validate(assets, engine, '0.99.1', root), data)
                else:
                    with self.assertRaises((AssertionError, FileNotFoundError)):
                        fixture.prepared.validate(assets, engine, 'other' if fault == 'version' else '0.99.1', root)

    def test_prepared_runtime_still_installs_verifies_migrates_and_checks_ready(self):
        with self.prepared_assets_fixture() as (root, assets, engine, data):
            state = root / 'state'; state.mkdir(mode=0o700); env = {'SUBYARD_HOME': str(root / 'data')}; commands = []
            def command(argv, current, log, **options):
                commands.append(argv)
                if '--bundle' in argv:
                    installed = Path(env['YARD_RUNTIME_ROOT']) / 'current/bin/yard-engine'
                    installed.parent.mkdir(parents=True); installed.write_bytes(engine.read_bytes())
                if '--check' in argv: log.write('{"outcome":{"status":"ready"}}')
                return 0
            with patch.object(fixture.subprocess, 'check_output', return_value='yard 0.99.1\n'), \
                 patch.object(fixture, 'ROOT', root), patch.object(fixture, 'run_probe', side_effect=command):
                fixture.prepare_release(state, engine, env, assets)
            self.assertEqual(len(commands), 4)
            self.assertIn('install-runtime-release.sh', commands[0][1])
            self.assertEqual(commands[-2][-2:], ['migrate', '--yes'])
            self.assertEqual(commands[-1][-3:], ['migrate', '--check', '--json'])

    def test_prepared_image_requires_exact_fingerprint_type_and_architecture(self):
        image = {'fingerprint': 'a' * 64, 'type': 'container', 'architecture': 'x86_64'}
        self.assertEqual(fixture.prepared.verify_image([dict(image)], image), image)
        for rows in ([], [dict(image, fingerprint='b' * 64)], [dict(image, type='virtual-machine')],
                     [dict(image, architecture='aarch64')], [dict(image), dict(image)]):
            with self.subTest(rows=rows), self.assertRaises(AssertionError): fixture.prepared.verify_image(rows, image)

    def test_prepared_image_pin_keeps_canonical_init_and_teardown_in_one_context(self):
        with self.prepared_assets_fixture() as (root, assets, engine, data):
            state = root / 'veranda-wayland-prepared'; state.mkdir(mode=0o700)
            platform = root / 'platform'; platform.mkdir(mode=0o700); (platform / 'incus').mkdir(mode=0o700)
            config = state / 'config'; (config / 'yards/prepared').mkdir(parents=True)
            yard_config = config / 'yards/prepared/config.env'; yard_config.write_text('')
            env = {'HOME': str(root), 'SUBYARD_CONFIG_HOME': str(config)}
            events = []
            @contextlib.contextmanager
            def image(*arguments):
                events.append('image-open')
                try: yield 'fixture:' + 'a' * 64
                finally: events.append('image-close')
            def product(argv, current, log, **options):
                events.append(argv[3:-1])
                self.assertEqual(yard_config.read_text(), 'YARD_IMAGE=fixture:' + 'a' * 64 + '\nYARD_IMAGE_FALLBACK=fixture:' + 'a' * 64 + '\n')
                return 0
            with patch.object(fixture, 'ROOT', root), \
                 patch.object(fixture, 'platform_environment', return_value=(platform, 'prepared', env)), \
                 patch.object(fixture, 'product_stop_check'), patch.object(fixture, 'prepare_release') as release, \
                 patch.object(fixture.subprocess, 'check_output', return_value='yard 0.99.1\n'), \
                 patch.object(fixture.subprocess, 'run'), patch.object(fixture, 'run_probe', side_effect=product), \
                 patch.object(fixture.prepared, 'image_remote', side_effect=image):
                with fixture.prepared_platform(state, engine, prepared_assets=assets): events.append('gui')
            release.assert_called_once_with(state, engine, env, assets)
            self.assertEqual(events, ['image-open', ['init'], 'gui', ['teardown'], 'image-close'])

    def test_prepared_image_public_remote_is_pinned_and_owned_cleanup_runs_on_failure(
            self, state_name='veranda-wayland-owned', expected_remote='veranda-assets-owned-image',
            faults=('none', 'consumer', 'type', 'preexisting', 'listener', 'tls', 'certificate-missing', 'certificate-malformed')):
        for fault in faults:
            with self.subTest(fault=fault), self.prepared_assets_fixture() as (root, assets, engine, data):
                state = root / state_name; state.mkdir(mode=0o700)
                home = root / 'home'; home.mkdir(mode=0o700)
                remote = expected_remote; certificate = '-----BEGIN CERTIFICATE-----\ndGVzdA==\n-----END CERTIFICATE-----\n'
                image = dict(data['image'], public=True, aliases=[{'name': remote}])
                images = [image] if fault == 'preexisting' else []
                remotes = {'local': {'Addr': 'unix://', 'Public': False}}
                listener = ['127.0.0.1:1234' if fault == 'listener' else '']
                commands = []
                def command(argv, timeout):
                    commands.append(argv[1:]); words = argv[1:]
                    if words == ['version']: return 'Client version: fixture\nServer version: fixture\n'
                    if '--help' in words: return '--public --protocol'
                    if words[:2] == ['image', 'list']: return json.dumps(images)
                    if words[:2] == ['remote', 'list']: return json.dumps(remotes)
                    if words[:2] == ['remote', 'get-default']: return 'local'
                    if words[:2] == ['config', 'get']: return listener[0]
                    if words[0] == 'query':
                        # `incus query /1.0` prints the response Metadata directly.
                        environment = {'certificate': certificate, 'certificate_fingerprint': 'fixture', 'server_name': 'fixture'}
                        if fault == 'certificate-missing': del environment['certificate']
                        if fault == 'certificate-malformed': environment['certificate'] = 'invalid PEM'
                        return json.dumps({'api_version': '1.0', 'environment': environment})
                    if words[:2] == ['image', 'import']:
                        alias = words[words.index('--alias') + 1]
                        imported = dict(image, aliases=[{'name': alias}])
                        # Incus can retain the imported fingerprint when alias creation fails.
                        if not (alias[0].isascii() and alias[0].isalnum() and alias[-1].isascii() and alias[-1].isalnum()):
                            images.append(dict(imported, aliases=[]))
                            raise subprocess.CalledProcessError(1, argv, stderr='Invalid image alias name: Names must start and end with an alphanumeric character')
                        images.append(dict(imported, type='virtual-machine') if fault == 'type' else imported)
                    elif words[:2] == ['image', 'delete']: images.clear()
                    elif words[:2] == ['config', 'set']: listener[0] = words[3]
                    elif words[:2] == ['config', 'unset']: listener[0] = ''
                    elif words[:2] == ['remote', 'add']:
                        self.assertNotIn('--accept-certificate', words)
                        self.assertEqual((home / '.config/incus/servercerts' / (remote + '.crt')).read_text(), certificate)
                        remotes[remote] = {'Addr': words[3], 'Public': True}
                    elif words[:2] == ['remote', 'remove']: del remotes[remote]
                    else: self.fail('unexpected command ' + str(words))
                    return ''
                tls = SimpleNamespace(getpeercert=lambda binary_form: b'wrong' if fault == 'tls' else b'test')
                context = SimpleNamespace(wrap_socket=lambda *a, **k: contextlib.nullcontext(tls))
                reservation = SimpleNamespace(bind=lambda *a: None, getsockname=lambda: ('127.0.0.1', 2345))
                with patch.object(fixture.prepared.socket, 'socket', return_value=contextlib.nullcontext(reservation)), \
                     patch.object(fixture.prepared.socket, 'create_connection', return_value=contextlib.nullcontext(None)), \
                     patch.object(fixture.prepared.ssl, 'SSLContext', return_value=context):
                    consumer_failure = RuntimeError('consumer failed')
                    def consume():
                        with fixture.prepared.image_remote(assets, data, state, {'HOME': str(home)}, command) as reference:
                            self.assertEqual(reference, remote + ':' + image['fingerprint'])
                            if fault == 'consumer': raise consumer_failure
                    if fault == 'none': consume()
                    else:
                        expected = {'certificate-missing': KeyError, 'certificate-malformed': ValueError}.get(fault, (AssertionError, RuntimeError))
                        with self.assertRaises(expected) as caught: consume()
                        if fault == 'consumer': self.assertIs(caught.exception, consumer_failure)
                self.assertEqual(remotes, {'local': {'Addr': 'unix://', 'Public': False}})
                self.assertFalse((home / '.config/incus/servercerts' / (remote + '.crt')).exists())
                if fault in ('preexisting', 'listener'):
                    self.assertFalse(any(words[:2] == ['image', 'import'] and '--help' not in words for words in commands))
                elif fault != 'type':
                    self.assertFalse(images)
                    self.assertEqual(listener[0], '')
                if fault.startswith('certificate-'):
                    self.assertFalse((home / '.config').exists())
                    self.assertFalse(any(words[:2] in (['image', 'import'], ['config', 'set'], ['remote', 'add'])
                                         and '--help' not in words for words in commands))


    def test_prepared_image_alias_handles_captured_trailing_and_all_underscore_state_names(self):
        for state_name,remote in (
                ('veranda-wayland-jf3hrcp_', 'veranda-assets-jf3hrcp--image'),
                ('veranda-wayland-_edge_', 'veranda-assets--edge--image'),
                ('veranda-wayland-_edge', 'veranda-assets--edge-image'),
                ('veranda-wayland-________', 'veranda-assets----------image')):
            with self.subTest(state_name=state_name):
                self.test_prepared_image_public_remote_is_pinned_and_owned_cleanup_runs_on_failure(
                    state_name, remote, faults=('none', 'consumer'))

    def test_named_focus_and_button_reads_recover_before_single_physical_input(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        class ApiError(Exception): domain, code = 'atspi_error', 1
        atspi = SimpleNamespace(Role=SimpleNamespace(PUSH_BUTTON=43),
            StateType=SimpleNamespace(FOCUSED='focused', SHOWING='showing', DEFUNCT='defunct'))
        for predicate in (driver.focus_matches, driver.focused_button):
            reads, commands, diagnostics = [], [], {}
            def read(end):
                reads.append(True)
                def name():
                    if len(reads) == 1: raise ApiError()
                    return 'Connect'
                return [SimpleNamespace(get_state_set=lambda: SimpleNamespace(contains=lambda state: state!='defunct'),
                    get_process_id=lambda: 7, get_name=name, get_role=lambda: 43)]
            with patch.object(driver.time, 'sleep'):
                matched = driver.coherent_observation(read, lambda items: predicate(items, 7, 'Connect', atspi),
                    driver.time.monotonic() + 20, diagnostics, ApiError, 'activate-focus')
            self.assertTrue(matched)
            commands.append('space')  # Dispatch occurs only after the coherent predicate returns.
            self.assertEqual(commands, ['space'])
            self.assertEqual(len(reads), 2)
            self.assertEqual(diagnostics['read_error_count'], 1)
        wrong_role = SimpleNamespace(get_state_set=lambda: SimpleNamespace(contains=lambda state: state!='defunct'),
            get_process_id=lambda: 7, get_name=lambda: 'Connect', get_role=lambda: 29)
        self.assertFalse(driver.focused_button([wrong_role], 7, 'Connect', atspi))

    def test_coherent_owner_read_deadline_and_fatal_boundaries(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        class ApiError(Exception):
            def __init__(self, domain='atspi_error', code=1): self.domain, self.code = domain, code
        now, reads, diagnostics = [0.0], [], {}
        def broken(row): reads.append(now[0]); raise ApiError()
        with patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]), \
                patch.object(driver.time, 'sleep', side_effect=lambda seconds: now.__setitem__(0, now[0] + seconds)):
            with self.assertRaises(TimeoutError):
                driver.coherent_observation(lambda end: None, broken, .12, diagnostics, ApiError, 'final-focus')
        self.assertEqual(len(reads), 3)
        self.assertEqual(now[0], .12)
        self.assertEqual(diagnostics['first_read_error']['site'], 'final-focus')
        for error in (ApiError(code=99), ApiError(domain='other'), AssertionError('foreign_accessible_node')):
            reads = []
            def fatal(row): reads.append(True); raise error
            with self.subTest(error=type(error).__name__), self.assertRaises(type(error)) as caught:
                driver.coherent_observation(lambda end: None, fatal, driver.time.monotonic() + 20, {}, ApiError, 'navigation')
            self.assertIs(caught.exception, error)
            self.assertEqual(reads, [True])
        commands = []
        error = ApiError()
        def failed_input(key): commands.append(key); raise error
        with self.assertRaises(ApiError) as caught:
            driver.focus_control(lambda: False, failed_input)
        self.assertIs(caught.exception, error)
        self.assertEqual(commands, ['Tab'])

    def test_coherent_read_reports_timeout_after_ambiguity_gives_way_to_incomplete_tree(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        now, deadlines, diagnostics = [0.0], [], {}
        def read(end):
            deadlines.append(end)
            if len(deadlines) > 1:
                raise driver.IncompleteTree()
        def observe(items):
            raise driver.InconsistentNavigation('Navigation row 0 has an empty name')
        with patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]), \
                patch.object(driver.time, 'sleep', side_effect=lambda seconds: now.__setitem__(0, now[0] + seconds)):
            with self.assertRaisesRegex(TimeoutError, 'accessible_tree_unavailable'):
                driver.coherent_observation(read, observe, .1, diagnostics, RuntimeError, 'navigation')
        self.assertEqual(deadlines, [.1, .1])
        self.assertEqual(diagnostics, {'incomplete_tree_retries': 2})

    def test_coherent_read_reports_last_completed_outcome_at_expiry(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)

        class ApiError(Exception):
            domain, code = 'atspi_error', 1

        cases = (
            ((('A', .4), ('cut', .7)), 'A', 1),
            ((('A', .2), ('B', .2), ('cut', .7)), 'B', 2),
            ((('A', .2), ('plain', .2), ('cut', .7)), 'timeout', 2),
            ((('A', .2), ('API', .2), ('cut', .7)), 'timeout', 2),
            ((('A', .4), ('value', .7)), 'timeout', 1),
            ((('A', .4), ('B', .7)), 'B', 2),
            ((('A', .4), ('fatal', .2)), 'fatal', 1),
        )
        deadline = 1.0
        for steps, verdict, retries in cases:
            clock, reads, observations, diagnostics = [0.0], [], [], {}
            errors = {
                'A': driver.InconsistentNavigation('Navigation row 0 has an empty name'),
                'B': driver.InconsistentNavigation('Navigation row 1 has the wrong list parent'),
                'API': ApiError(),
                'fatal': AssertionError('local_scope_changed'),
                'timeout': TimeoutError('accessible_tree_unavailable'),
            }
            pending = iter(steps)

            def read(end):
                self.assertEqual(end, deadline)
                outcome, duration = next(pending)
                reads.append(outcome)
                if outcome == 'cut':
                    leaf = SimpleNamespace(get_process_id=lambda: 7, get_child_count=lambda: 0,
                                           get_state_set=lambda: SimpleNamespace(contains=lambda state: False))
                    def child_at(index):
                        self.assertEqual(index, 0)
                        clock[0] += duration
                        return leaf
                    root = SimpleNamespace(get_process_id=leaf.get_process_id, get_child_count=lambda: 1,
                                           get_state_set=leaf.get_state_set, get_child_at_index=child_at)
                    return driver.owned_tree(root, 7, 'defunct', end)
                clock[0] += duration
                if outcome == 'plain':
                    raise driver.IncompleteTree()
                return outcome

            def observe(outcome):
                observations.append(outcome)
                if outcome in errors:
                    raise errors[outcome]
                return outcome

            with self.subTest(outcomes=[outcome for outcome, _ in steps]), \
                    patch.object(driver.time, 'monotonic', side_effect=lambda: clock[0]), \
                    patch.object(driver.time, 'sleep', side_effect=lambda seconds: clock.__setitem__(0, clock[0] + seconds)):
                expected = errors[verdict]
                with self.assertRaises(type(expected)) as caught:
                    driver.coherent_observation(read, observe, deadline, diagnostics, ApiError, 'navigation')
                self.assertEqual(str(caught.exception), str(expected))
                if verdict != 'timeout':
                    self.assertIs(caught.exception, expected)
                self.assertEqual(reads, [outcome for outcome, _ in steps])
                self.assertEqual(observations, [outcome for outcome in reads if outcome not in ('plain', 'cut')])
                self.assertEqual(diagnostics['incomplete_tree_retries'], retries)
                self.assertEqual(diagnostics.get('read_error_count', 0), reads.count('API'))
                self.assertEqual(clock[0] < deadline, verdict == 'fatal')

    def test_failed_lifetime_retains_history(self):
        def load(name, path):
            spec = importlib.util.spec_from_file_location(name, ROOT / path)
            value = importlib.util.module_from_spec(spec); spec.loader.exec_module(value)
            return value
        short = load('gtk_short', 'desktop/wayland-short.py')
        history = [{'pid': 12, 'start_ticks': 34, 'alive_at_end': True}]
        tree = SimpleNamespace(sample=lambda: {'processes': history}, process_history=lambda: history)
        lifetime = {'input_exit_code': 1}
        short.retain_lifetime_snapshot(lifetime, tree, SimpleNamespace(poll=lambda: None))
        self.assertEqual(lifetime['input_exit_code'], 1)
        self.assertEqual(lifetime['observed_process_history'], history)
        self.assertIsNone(lifetime['gui_exit_at_snapshot'])
        def failed(): raise OSError('snapshot failed')
        short.retain_lifetime_snapshot(lifetime, SimpleNamespace(sample=failed), SimpleNamespace(poll=lambda: None))
        self.assertEqual(lifetime['process_snapshot_failure_type'], 'OSError')
        self.assertEqual(lifetime['input_exit_code'], 1)

    def test_navigation_context_needs_one_selected_row_and_the_page_of_its_name(self):
        driver, atspi, node = accessible_driver()
        def tree(change=lambda nodes: None):
            nodes = {'list': node(atspi.Role.LIST, 'Navigator')}
            for name in ('Hosts and yards', 'This computer', 'This computer / default', 'server / default'):
                nodes[name] = node(atspi.Role.LIST_ITEM, name, parent=nodes['list'])
            nodes['This computer / default'].states.add('selected')
            nodes['page'] = node(atspi.Role.GROUPING, 'default')
            # A list elsewhere has rows as well.
            nodes['other'] = node(atspi.Role.LIST_ITEM, 'project', parent=nodes['page'])
            change(nodes)
            return list(reversed(nodes.values()))
        self.assertEqual(driver.navigation_context(tree(), 7, atspi), {
            'order': ['Hosts and yards', 'This computer', 'This computer / default', 'server / default'],
            'selected': 2, 'focused': None, 'scope': 'This computer / default', 'state': 'Running'})
        focused = driver.navigation_context(tree(lambda nodes: nodes['This computer'].states.add('focused')), 7, atspi)
        self.assertEqual(focused['focused'], 1)
        def rename(name, new): return lambda nodes: setattr(nodes[name], 'name', new)
        for change in (lambda nodes: nodes['This computer / default'].states.remove('selected'),
                       lambda nodes: nodes['This computer'].states.add('selected'),
                       lambda nodes: nodes['server / default'].states.add('defunct'),
                       lambda nodes: nodes['server / default'].states.remove('showing'),
                       lambda nodes: setattr(nodes['server / default'], 'pid', 8),
                       rename('server / default', 'This computer / default'), rename('server / default', ''),
                       rename('Hosts and yards', 'Something else'), rename('list', 'Another list'),
                       rename('page', 'server'), lambda nodes: nodes['page'].states.remove('showing')):
            with self.assertRaises(driver.InconsistentNavigation):
                driver.navigation_context(tree(change), 7, atspi)

    def test_an_inconsistent_tree_is_read_again_and_never_repeats_a_key(self):
        driver, atspi, node = accessible_driver()
        class ApiError(Exception): domain, code = 'atspi_error', 1
        reads, sent, diagnostics = [], [], {}
        def observe(items):
            reads.append(True)
            if len(reads) == 2: raise ApiError()
            if len(reads) == 3: raise driver.InconsistentNavigation('two rows are selected')
            return bool(sent)
        with patch.object(driver.time, 'sleep'):
            driver.focus_control(lambda: driver.coherent_observation(lambda end: None, observe,
                driver.time.monotonic() + 20, diagnostics, ApiError, 'named-focus'), sent.append)
        self.assertEqual((sent, len(reads)), (['Tab'], 4))
        self.assertEqual(diagnostics['read_error_count'], 1)
        sent.clear()
        with self.assertRaisesRegex(AssertionError, 'focus_target_unavailable'):
            driver.focus_control(lambda: False, sent.append, 'Down')
        self.assertEqual(sent, ['Down'] * 64)

    def test_text_goes_only_to_the_one_focused_owned_editable_entry(self):
        driver, atspi, node = accessible_driver()
        def entry(role=atspi.Role.TEXT, name='Server address', states=('focused', 'editable')):
            return node(role, name, states=('showing', *states))
        valid = entry()
        self.assertIs(driver.focused_editable([valid, node(atspi.Role.LABEL, 'Server address')], 7, 'Server address', atspi), valid)
        foreign, hidden = entry(), entry()
        foreign.pid = 8; hidden.states.remove('showing')
        for items in ([], [foreign], [hidden], [entry(role=atspi.Role.LABEL)], [entry(name='Yard name')],
                      [entry(states=('editable',))], [entry(states=('focused',))], [valid, entry()]):
            self.assertIsNone(driver.focused_editable(items, 7, 'Server address', atspi))

    def test_the_key_page_tells_a_first_key_from_a_known_and_a_changed_one(self):
        driver, _, _ = accessible_driver()
        server, print_, other = 'fixture@127.0.0.1:43771', 'SHA256:fixture', 'SHA256:other'
        first = {f'This is the first connection to {server}. Only its public key has been requested so far. '
                 'Compare its fingerprint before you accept it.', print_, 'Accept and connect'}
        known = {f'The key of {server} is the one you confirmed before.', print_, 'Connect'}
        changed = {'Key you confirmed', print_, 'Key shown now', other, 'Accept and connect'}
        self.assertTrue(driver.review_ready(first, server, print_))
        self.assertTrue(driver.review_ready(known, server, print_, known_key=True))
        self.assertTrue(driver.repair_ready(changed, print_, other))
        for names, known_key in ((known, False), (first, True), (changed, False), (changed, True)):
            self.assertFalse(driver.review_ready(names, server, print_, known_key))
        for page, known_key in ((first, False), (known, True)):
            self.assertFalse(driver.review_ready(page, 'other@127.0.0.1:43771', print_, known_key))
            self.assertFalse(driver.review_ready(page, server, other, known_key))
            for line in page:
                self.assertFalse(driver.review_ready(page - {line}, server, print_, known_key))
        for line in changed: self.assertFalse(driver.repair_ready(changed - {line}, print_, other))

    def test_a_draft_counts_only_when_the_entry_and_the_exact_scope_have_it(self):
        driver, atspi, node = accessible_driver()
        text, observation = '庭院 مرحبا α', {}
        entry = node(atspi.Role.TEXT, 'Yard name', states=('showing', 'focused', 'editable'))
        for shown, reported, same in ((text, len(text), True), ('PRIVATE', 7, False), (text[:-1], len(text), False)):
            atspi.Text = SimpleNamespace(get_character_count=lambda _: reported, get_text=lambda *_: shown)
            self.assertEqual(driver.committed_editor([entry], 7, text, atspi, observation), same)
        record = {'id': 'PRIVATE_ID', 'hostId': 'PRIVATE_HOST'}
        exact = {'scope': driver.host_scope(record), 'field': 'create:name', 'value': text}
        with tempfile.TemporaryDirectory(prefix='veranda-draft-', dir='/tmp') as temporary:
            root = Path(temporary)
            self.assertFalse(driver.persisted_host_draft(root, record, text, observation))
            for drafts, saved in (([exact], True), ([], False), ([exact, exact], False), ([dict(exact, value='x')], False),
                                  ([dict(exact, scope=dict(exact['scope'], connection='other'))], False),
                                  ([dict(exact, field='create:preset')], False)):
                (root / 'desktop.json').write_text(json.dumps({'drafts': drafts}))
                self.assertEqual(driver.persisted_host_draft(root, record, text, observation), saved)
        self.assertTrue(all(value is None or type(value) in (bool, int) for value in observation.values()))

    def test_a_refresh_must_leave_the_entry_its_text_caret_and_selection(self):
        driver, atspi, node = accessible_driver()
        text = '庭院 مرحبا α'
        entry = node(atspi.Role.ENTRY, 'Search settings', states=('showing', 'focused', 'editable'))
        state = SimpleNamespace(text=text, caret=4, selections=[(2, 4)])
        entry.get_text_iface = lambda: SimpleNamespace(get_caret_offset=lambda: state.caret)
        atspi.Text = SimpleNamespace(get_character_count=lambda _: len(state.text), get_text=lambda *_: state.text,
            get_n_selections=lambda _: len(state.selections),
            get_selection=lambda _, index: SimpleNamespace(start_offset=state.selections[index][0], end_offset=state.selections[index][1]))
        self.assertEqual(driver.selection_baseline(entry.get_text_iface(), atspi.Text, len(text)), (4, [(2, 4)]))
        def same(original=entry): return driver.editor_continuity([entry], 7, atspi, original, text, 4, [(2, 4)])
        self.assertTrue(same())
        with self.assertRaisesRegex(AssertionError, 'refresh_replaced_editor'):
            same(node(atspi.Role.ENTRY, 'Search settings'))
        for field, value, reason in (('text', 'other text', 'unicode_gtk_text_mismatch'), ('caret', 3, 'refresh_reset_caret'),
                                     ('selections', [], 'refresh_reset_selection'), ('selections', [(3, 4)], 'refresh_reset_selection')):
            before = getattr(state, field); setattr(state, field, value)
            with self.assertRaisesRegex(AssertionError, reason): same()
            setattr(state, field, before)
        entry.states.remove('focused')
        with self.assertRaisesRegex(AssertionError, 'focus_target_unavailable'): same()

    def test_each_lifetime_leaves_the_place_that_the_next_one_restores(self):
        driver, _, _ = accessible_driver()
        for scenario, connection, yard, section in (('connect', 'saved', 'default', 'Settings'),
                ('remote-restore', None, 'default', 'Settings'), ('local-restore', 'saved', None, 'Overview')):
            selected = {'connectionId': connection, 'yardName': yard, 'tab': section}
            self.assertTrue(driver.saved_selection(selected, 'saved', scenario))
            for field, wrong in (('connectionId', 'other'), ('yardName', 'fleet-19'), ('tab', 'Environments')):
                self.assertFalse(driver.saved_selection(dict(selected, **{field: wrong}), 'saved', scenario))

    def test_the_environments_flow_discards_its_plan_and_its_diagnostic_is_one_lifetime(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        self.assertEqual(short.short_scenarios(False), ['local'])
        self.assertEqual(short.short_scenarios(True), ['connect', 'remote-restore', 'local-restore'])
        self.assertEqual(short.short_scenarios(False, False, True), ['environments-diagnostic'])
        for modes in ((True, True, False), (True, False, True), (False, True, True)):
            with self.assertRaises(ValueError): short.short_scenarios(*modes)
        events, visible, result = [], {'user-skills'}, {}
        def press(key):
            focused = events[-1]
            events.append(key)
            if focused == 'Review change': visible.add('Discard')
            if focused == 'Discard': visible.remove('Discard')
        short.input_driver.environments_plan_discard(lambda name, scope: events.append((name, scope)),
            lambda done: self.assertTrue(done()), lambda: visible, events.append, press, 'This computer / default', result)
        self.assertEqual(events, [('Environments', 'This computer / default'), 'user-skills', 'space',
                                  'Review change', 'space', 'Discard', 'space'])
        self.assertTrue(result['typed_environments_exact_plan_discard'])
        for flag in ('--remote', '--ui', '--ime'):
            run = subprocess.run([sys.executable, str(ROOT / 'desktop/wayland-short.py'),
                '/not-executed-gui', '/not-executed-engine', '--environments-diagnostic', flag], capture_output=True, text=True)
            self.assertEqual(run.returncode, 2); self.assertIn('standalone local lifetime', run.stderr)

    def test_manual_block_uses_owned_proc_socket_and_private_nonce_receipt(self):
        spec = importlib.util.spec_from_file_location('ssh_fixture', ROOT / 'desktop/ssh-fixture.py')
        helper = importlib.util.module_from_spec(spec); spec.loader.exec_module(helper)
        with tempfile.TemporaryDirectory(prefix='veranda-ssh-attribution-', dir='/tmp') as temporary:
            root = Path(temporary); root.chmod(0o700)
            proc = root / 'proc'; (proc / 'net').mkdir(parents=True)
            binary = root / 'ssh'; binary.write_bytes(b'fixture only'); binary.chmod(0o700)
            alias = 'veranda-' + 'b' * 48
            for pid, parent, start in ((7, 1, 10), (9, 7, 12), (10, 99, 13)):
                path = proc / str(pid); (path / 'fd').mkdir(parents=True)
                fields = ['0'] * 22; fields[0] = 'S'; fields[1] = str(parent); fields[19] = str(start)
                (path / 'stat').write_text(str(pid) + ' (fixture) ' + ' '.join(fields))
                (path / 'exe').symlink_to(binary)
                (path / 'cmdline').write_bytes('\0'.join(['ssh', '-o', 'HostKeyAlias=' + alias, '--', '127.0.0.1', "exec sh -c '" + helper.ENGINE_LOOKUP + "' yard rpc --stdio", '']).encode())
                (path / 'fd/3').symlink_to('socket:[42]')
            (proc / 'net/tcp').write_text('header\n 0: 0100007F:ABE0 0100007F:AAFB 01 0:0 00:0 0 1000 0 42\n')
            gui = {'pid': 7, 'start': 10}; clients = helper.owned_ssh(gui, proc)
            self.assertEqual([row['pid'] for row in clients], [9])
            self.assertEqual(clients[0]['route'], helper.HOST_RPC)
            self.assertEqual(clients[0]['peers'], [['127.0.0.1', 44000, '127.0.0.1', 43771]])
            with self.assertRaises(AssertionError): helper.owned_ssh({'pid': 7, 'start': 99}, proc)
            arm = {'nonce': 'a' * 32, 'gui': gui, 'port': 43771, 'baseline': []}
            helper.private_json(root / 'block', arm)
            stored = dict(clients[0], alias='veranda-stored-' + 'b' * 48)
            with patch.object(helper, 'owned_ssh', return_value=[stored]):
                self.assertFalse(helper.maybe_block(root, helper.HOST_RPC, '127.0.0.1 44000 127.0.0.1 43771'))
            self.assertFalse((root / ('blocked-' + arm['nonce'] + '.json')).exists())
            with patch.object(helper, 'owned_ssh', return_value=clients):
                self.assertTrue(helper.maybe_block(root, helper.HOST_RPC, '127.0.0.1 44000 127.0.0.1 43771'))
            marker = root / ('blocked-' + arm['nonce'] + '.json')
            self.assertEqual(marker.stat().st_mode & 0o777, 0o600)
            receipt = helper.read_private_json(marker)
            self.assertEqual(helper.verify_block(arm, receipt, clients), clients[0])
            marker.chmod(0o644)
            with self.assertRaises(AssertionError): helper.read_private_json(marker)

    def test_captured_ssh_routes_and_cancel_oracle(self):
        spec = importlib.util.spec_from_file_location('ssh_fixture', ROOT / 'desktop/ssh-fixture.py')
        helper = importlib.util.module_from_spec(spec); spec.loader.exec_module(helper)
        yards = ['default', 'fleet-01', 'fleet-19']
        for argv in (['yard', 'rpc', '--stdio'], *(['yard', '-Y', yard, 'rpc', '--stdio'] for yard in yards)):
            with self.subTest(argv=argv): self.assertTrue(helper.allowed_rpc(argv, yards))
        for argv in (['yard', '-Y', 'fleet-02', 'rpc', '--stdio'], ['yard', '-Y', '../fleet-01', 'rpc', '--stdio'],
                     ['yard', 'rpc', '--stdio', 'extra'], ['yard', 'shell'], ['sh', '-c', 'yard rpc --stdio']):
            with self.subTest(argv=argv): self.assertFalse(helper.allowed_rpc(argv, yards))
        for command in ('yard rpc --stdio', "exec sh -c 'exec yard' yard rpc --stdio", ''):
            with self.subTest(command=command): self.assertFalse(helper.allowed_rpc(helper.owner_argv(command), yards))
        self.assertTrue(helper.cancel_complete(True, True, False))
        for values in ((False, True, False), (True, False, False), (True, True, True)):
            self.assertFalse(helper.cancel_complete(*values))

    def test_manual_ssh_attribution_rejects_background_stale_and_ambiguous_receipts(self):
        spec = importlib.util.spec_from_file_location('ssh_fixture', ROOT / 'desktop/ssh-fixture.py')
        helper = importlib.util.module_from_spec(spec); spec.loader.exec_module(helper)
        arm = {'nonce': 'a' * 32, 'gui': {'pid': 7, 'start': 10}, 'port': 43771, 'baseline': [[8, 11]]}
        peer = ['127.0.0.1', 44000, '127.0.0.1', 43771]
        client = {'pid': 9, 'start': 12, 'parent': 7, 'uid': 1000, 'alias': 'veranda-' + 'b' * 48,
                  'route': ['yard', 'rpc', '--stdio'], 'peers': [peer]}
        receipt = {'nonce': arm['nonce'], 'gui': arm['gui'], 'peer': peer, 'client': client, 'route': client['route']}
        self.assertEqual(helper.verify_block(arm, receipt, [client]), client)
        for changed in (dict(client, pid=8, start=11), dict(client, alias='veranda-stored-' + 'b' * 48),
                        dict(client, route=['yard', '-Y', 'fleet-01', 'rpc', '--stdio']), dict(client, peers=[])):
            with self.subTest(client=changed): self.assertIsNone(helper.match_manual(arm, peer, [changed]))
        for changed in (dict(receipt, nonce='c' * 32), dict(receipt, gui={'pid': 7, 'start': 99}),
                        dict(receipt, client=dict(client, start=99))):
            with self.subTest(receipt=changed), self.assertRaises(AssertionError):
                helper.verify_block(arm, changed, [client])
        with self.assertRaises(AssertionError): helper.match_manual(arm, peer, [client, dict(client, pid=10)])
        self.assertEqual(helper.peer_tuple('127.0.0.1 44000 127.0.0.1 43771'), peer)
        for invalid in ('10.0.0.1 44000 127.0.0.1 43771', '127.0.0.1 0 127.0.0.1 43771'):
            with self.subTest(peer=invalid), self.assertRaises(AssertionError): helper.peer_tuple(invalid)

    def test_ssh_preflight_uses_the_owner_rpc_suffix_exactly_once(self):
        def load(name, path):
            spec = importlib.util.spec_from_file_location(name, ROOT / path)
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
            return module
        short = load('gtk_short', 'desktop/wayland-short.py')
        owner = load('gtk_owner', 'dev/e2e/veranda-owner.py')
        with patch.object(owner.subprocess, 'Popen') as launch, patch.object(owner.threading.Thread, 'start'):
            owner.Owner(short.ssh_owner_argv(Path('/owned'), '43771', 'fixture'), env={})
        argv = launch.call_args.args[0]
        self.assertEqual(short.ssh_fixture.owner_argv(' '.join(argv[argv.index('--') + 2:])), ['yard', 'rpc', '--stdio'])

    def test_x11_readiness_requires_live_owned_services_and_actual_ewmh_before_gui(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(short)
        live = SimpleNamespace(poll=lambda: None)
        dead = SimpleNamespace(poll=lambda: 1)
        for scenario in ('ready', 'display-dead', 'manager-dead', 'timeout', 'ewmh-unready'):
            now = [0.0]
            def advance(seconds): now[0] += seconds
            replies = [SimpleNamespace(returncode=0, stdout='1280 800\n', stderr=''),
                       SimpleNamespace(returncode=0, stdout='4\n', stderr='')]
            if scenario == 'ewmh-unready':
                replies = replies[:1] + [SimpleNamespace(returncode=0, stdout='0\n', stderr='')] * 2
            with self.subTest(scenario=scenario), \
                    patch.object(short.fixture, 'private_log', side_effect=lambda path: contextlib.nullcontext(io.StringIO())), \
                    patch.object(short.time, 'monotonic', side_effect=lambda: now[0]), \
                    patch.object(short.time, 'sleep', side_effect=advance), \
                    patch.object(short.subprocess, 'run', side_effect=(subprocess.TimeoutExpired('xdotool', .1)
                                 if scenario == 'timeout' else replies)) as query, \
                    patch.object(short.subprocess, 'Popen') as gui:
                def launch():
                    short.wait_x11_ready(dead if scenario == 'display-dead' else live, None, {}, .1, Path('display.log'))
                    short.wait_x11_ready(live, dead if scenario == 'manager-dead' else live, {}, .1, Path('wm.log'))
                    gui(['gui'])
                if scenario == 'ready':
                    launch()
                    gui.assert_called_once_with(['gui'])
                    self.assertEqual([call.args[0] for call in query.call_args_list],
                                     [['xdotool', 'getdisplaygeometry'], ['xdotool', 'get_num_desktops']])
                else:
                    with self.assertRaises((AssertionError, TimeoutError)):
                        launch()
                    gui.assert_not_called()
                    if scenario == 'display-dead': query.assert_not_called()
                    if scenario == 'manager-dead': self.assertEqual(query.call_count, 1)
                    if scenario in ('timeout', 'ewmh-unready'): self.assertEqual(now[0], .1)

    def test_local_sections_are_reached_by_keyboard_and_other_focus_is_rejected(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        tree = ast.parse((ROOT / 'desktop/wayland-input.py').read_text())
        # Execute the actual local navigation stage, including its focus allowlist.
        def stage_of(value):
            return lambda statement: (isinstance(statement, ast.Assign) and isinstance(statement.value, ast.Constant)
                                      and statement.value.value == value)
        for parent in ast.walk(tree):
            for _, block in ast.iter_fields(parent):
                if isinstance(block, list) and any(map(stage_of('physical-section-tab'), block)):
                    statements = block[next(index for index, item in enumerate(block)
                                            if stage_of('physical-section-tab')(item)):]
        stage = compile(ast.fix_missing_locations(ast.Module(body=statements, type_ignores=[])),
                        'actual-local-section-stage', 'exec')
        atspi = SimpleNamespace(Role=SimpleNamespace(LABEL=29, LIST_ITEM=32, PUSH_BUTTON=43, PAGE_TAB=37, PANEL=39, GROUPING=98),
                                StateType=SimpleNamespace(SHOWING='showing', SELECTED='selected', FOCUSED='focused'))
        def node(role, name, *states):
            return SimpleNamespace(get_role=lambda: role, get_name=lambda: name,
                                   get_state_set=lambda: SimpleNamespace(contains=lambda state: state in states))
        row, create, overview = (32, driver.LOCAL_YARD), (43, 'Create\u2026'), (37, 'Overview')
        switched = ['Right', 'space', 'Left', 'space']
        # Later GTK goes back to the selected section, GTK 4.14 through all of them.
        near, far = [overview], [(37, 'Environments'), (37, 'Settings'), (37, 'Apps'), overview]
        for start, after_f6, back, keys_sent in (
                (row, create, near, ['F6', 'shift+Tab', *switched]), (row, create, far, ['F6', *['shift+Tab'] * 4, *switched]),
                (row, create, [(43, 'Refresh')], ['F6', 'shift+Tab']), (row, create, far[:3] * 2, ['F6', *['shift+Tab'] * 4]),
                ((43, 'Stop\u2026'), create, near, []), (row, (43, 'Stop\u2026'), near, ['F6'])):
            with self.subTest(start=start, after_f6=after_f6, back=back):
                back = iter(back)
                at, section, keys, result = [start], ['Overview'], [], {}
                def items():
                    tabs = [node(37, name, 'showing', *(['selected'] if section[0] == name else []))
                            for name in ('Overview', 'Apps')]
                    return [node(32, driver.LOCAL_YARD, 'showing', 'selected'), node(98, 'default', 'showing'),
                            *tabs, node(*at[0], 'showing', 'focused')]
                def key(value):
                    keys.append(value)
                    if value == 'F6': at[0] = after_f6
                    elif value == 'shift+Tab': at[0] = next(back)
                    elif value == 'Right': at[0] = (37, 'Apps')
                    elif value == 'Left': at[0] = overview
                    else: section[0] = at[0][1]
                def view(deadline):
                    return driver.default_observation(items(), atspi)
                def wait(predicate, **kwargs):
                    value = predicate(); self.assertTrue(value); return value
                namespace = dict(vars(driver), Atspi=atspi, default_view=view, wait=wait, result=result,
                                 current_focus=lambda: view(None)['focused'],
                                 observe_nodes=lambda observe, site: observe(items()),
                                 default_key=lambda value, deadline, focus: driver.default_input(
                                     view, focus, deadline, lambda: key(value)))
                with patch.object(driver.time, 'monotonic', return_value=0):
                    if keys_sent[-1:] == ['space']:
                        exec(stage, namespace)
                        self.assertTrue(result['sections_switched_by_keyboard'])
                    else:
                        with self.assertRaisesRegex(AssertionError, 'focus_target_unavailable'):
                            exec(stage, namespace)
                    self.assertEqual(keys, keys_sent)

    def test_state_and_time_come_from_the_descriptions_of_the_row_and_of_refresh(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        atspi = SimpleNamespace(Role=SimpleNamespace(LIST_ITEM=32, PUSH_BUTTON=43),
                                StateType=SimpleNamespace(SHOWING='showing'))
        def node(role, name, description, showing=True):
            return SimpleNamespace(get_role=lambda: role, get_name=lambda: name, get_description=lambda: description,
                                   get_state_set=lambda: SimpleNamespace(contains=lambda state: showing))
        self.assertEqual(driver.row_state([node(32, 'This computer', 'Old', False),
                                           node(32, 'This computer', 'Connected')], atspi, 'This computer'), 'Connected')
        self.assertIsNone(driver.row_state([node(43, 'This computer', 'Connected')], atspi, 'This computer'))
        self.assertEqual(driver.read_time([node(43, 'Refresh', 'Refresh (F5) \u00b7 read today 09:54:42')], atspi),
                         'today 09:54:42')
        self.assertIsNone(driver.read_time([node(43, 'Refresh', 'Refresh (F5)')], atspi))

    def test_default_input_requires_the_actual_body_and_expected_typed_focus(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        atspi = SimpleNamespace(Role=SimpleNamespace(LABEL=29, LIST_ITEM=32, PUSH_BUTTON=43, PAGE_TAB=37, PANEL=39, GROUPING=98),
                                StateType=SimpleNamespace(SHOWING='showing', SELECTED='selected', FOCUSED='focused'))
        def node(role, name, *states):
            return SimpleNamespace(get_role=lambda: role, get_name=lambda: name,
                                   get_state_set=lambda: SimpleNamespace(contains=lambda state: state in states))
        selected = node(32, 'This computer / default', 'showing', 'selected')
        # GTK 4.14 has a panel where later GTK has a grouping.
        for page in (39, 98):
            driver.default_scope([selected, node(page, 'default', 'showing')], atspi)
        body = node(98, 'default', 'showing')
        for role, name, physical_key in ((43, 'Refresh', 'space'), (37, 'Overview', 'Right'),
                                         (32, 'This computer / default', 'Tab')):
            correct = node(role, name, 'showing', 'focused')
            for items in ([selected, node(98, 'fleet-01', 'showing'), correct],
                          [selected, body, node(43, 'More actions', 'showing', 'focused')],
                          [selected, body, node(43 if role == 29 else 29, name, 'showing', 'focused')],
                          [selected, body, node(role, name + ' wrong', 'showing', 'focused')]):
                with self.subTest(role=role, name=name, items=items), \
                        patch.object(driver.time, 'monotonic', return_value=0), \
                        patch.object(driver, 'x11_key') as key:
                    with self.assertRaises(AssertionError):
                        driver.default_input(lambda deadline: driver.default_observation(items, atspi),
                                             (role, name), 1, lambda: key(77, physical_key))
                    key.assert_not_called()
            with patch.object(driver.time, 'monotonic', return_value=0), \
                    patch.object(driver, 'x11_key') as key:
                driver.default_input(lambda deadline: driver.default_observation([selected, body, correct], atspi),
                                     (role, name), 1, lambda: key(77, physical_key))
                key.assert_called_once_with(77, physical_key)

    def test_a_node_vanishing_in_the_default_scope_discards_the_observation_but_never_repeats_a_key(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        atspi = SimpleNamespace(Role=SimpleNamespace(LABEL=29, LIST_ITEM=32, PANEL=39, GROUPING=98),
                                StateType=SimpleNamespace(SHOWING='showing', SELECTED='selected', FOCUSED='focused'))
        class ApiError(Exception):
            def __init__(self, code, domain='atspi_error'): self.code, self.domain = code, domain
        def node(role, name, *states):
            return SimpleNamespace(get_role=lambda: role, get_name=lambda: name,
                                   get_state_set=lambda: SimpleNamespace(contains=lambda state: state in states))
        def vanished(*error):
            def fail(): raise ApiError(*error)
            return SimpleNamespace(get_role=fail, get_name=fail, get_state_set=fail)
        focus = (43, 'Refresh')
        body = [node(32, 'This computer / default', 'showing', 'selected'), node(98, 'default', 'showing')]
        ready = body + [node(*focus, 'showing', 'focused')]
        other_scope = [body[0], node(98, 'fleet-01', 'showing'), ready[2]]
        other_focus = body + [node(43, 'Stop', 'showing', 'focused')]
        for name, trees, expected, reads in (
                ('vanished', [[vanished(1)] + ready, [vanished(0)] + ready, ready], None, 3),
                ('then other scope', [[vanished(1)] + ready, other_scope, ready], 'local_scope_changed', 2),
                ('then other focus', [[vanished(1)] + ready, other_focus, ready], 'focus_target_unavailable', 2),
                ('other code', [[vanished(2)] + ready, ready], ApiError, 1),
                ('other domain', [[vanished(1, 'g-io-error-quark')] + ready, ready], ApiError, 1),
                ('never coherent', [[vanished(1)] + ready] * 9, TimeoutError, 2)):
            now, sent, count, diagnostics = [0.0], [], [0], {}
            def read_tree(deadline):
                count[0] += 1
                return trees[count[0] - 1]
            def read(deadline):
                return driver.coherent_observation(read_tree, lambda items: driver.default_observation(items, atspi),
                                                   deadline, diagnostics, ApiError, 'default-scope')
            def advance(seconds): now[0] += seconds
            with self.subTest(name), patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]), \
                    patch.object(driver.time, 'sleep', side_effect=advance):
                def run(): driver.default_input(read, focus, .1 if expected is TimeoutError else 1, lambda: sent.append('space'))
                if expected is None: run()
                elif isinstance(expected, str):
                    with self.assertRaisesRegex(AssertionError, expected): run()
                else:
                    with self.assertRaises(expected): run()
                self.assertEqual(sent, ['space'] if expected is None else [])
                self.assertEqual(count[0], reads)
                self.assertLessEqual(now[0], .1)

    def test_whole_accessible_tree_retry_never_authorizes_partial_or_unowned_input(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        class Node:
            def __init__(self, children=(), pid=77, count=None):
                self.children, self.pid, self.count = children, pid, count
            def get_process_id(self): return self.pid
            def get_state_set(self): return SimpleNamespace(contains=lambda state: False)
            def get_child_count(self): return len(self.children) if self.count is None else self.count
            def get_child_at_index(self, index): return self.children[index]
        for broken in (Node(count=-1), Node([None]), Node([Node(count=-1)])):
            with self.subTest(broken=broken), patch.object(driver.time, 'monotonic', return_value=0), \
                    patch.object(driver.time, 'sleep'), patch.object(driver, 'x11_key') as key:
                trees = iter((broken, Node([Node()])))
                diagnostics = {}
                items = driver.complete_tree(lambda deadline: driver.owned_tree(next(trees), 77, 'defunct', deadline), 1, diagnostics)
                self.assertEqual(len(items), 2)
                key(77, 'space')
                key.assert_called_once_with(77, 'space')
                self.assertEqual(diagnostics['incomplete_tree_retries'], 1)
        now = [0.0]
        def advance(seconds): now[0] += seconds
        with patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]), \
                patch.object(driver.time, 'sleep', side_effect=advance), patch.object(driver, 'x11_key') as key:
            diagnostics = {}
            with self.assertRaises(TimeoutError):
                driver.complete_tree(lambda deadline: driver.owned_tree(Node(count=-1), 77, 'defunct', deadline), .1, diagnostics)
                key(77, 'space')
            key.assert_not_called()
            self.assertEqual(now[0], .1)
            self.assertEqual(diagnostics['incomplete_tree_retries'], 2)
        shared = Node([Node()])
        with patch.object(driver.time, 'monotonic', return_value=0):
            items = driver.owned_tree(Node([Node([shared]), Node([shared])]), 77, 'defunct', 1)
        self.assertEqual((len(items), items.count(shared)), (5, 1))
        deep = Node()
        for _ in range(33): deep = Node([deep])
        large = Node([Node([Node() for _ in range(512)]) for _ in range(4)])
        for tree, reason in ((Node(pid=88), 'foreign_accessible_node'),
                             (Node(count=513), 'accessible_child_limit_exceeded'),
                             (deep, 'accessible_depth_exceeded'),
                             (large, 'accessible_node_limit_exceeded')):
            with self.subTest(reason=reason), patch.object(driver.time, 'monotonic', return_value=0), \
                    patch.object(driver.time, 'sleep') as retry, patch.object(driver, 'x11_key') as key:
                with self.assertRaisesRegex(AssertionError, reason):
                    driver.complete_tree(lambda deadline: driver.owned_tree(tree, 77, 'defunct', deadline), 1, {})
                    key(77, 'space')
                retry.assert_not_called()
                key.assert_not_called()

    def test_capped_progress_keeps_safe_private_last_checkpoint(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        with tempfile.TemporaryDirectory(prefix='veranda-checkpoint-', dir='/tmp') as temporary:
            root = Path(temporary); root.chmod(0o700); path = root / 'last.json'
            result = {}; state = {'checkpoint': path}
            with patch('builtins.print') as output, patch.object(driver, 'owned_tree') as read:
                for index in range(530):
                    result['physical_key_commands'] = index
                    driver.input_progress(result, 'yard-profiles-exact-plan-discard', 'key-start',
                                          'named-focus:PRIVATE', 'Tab', {}, [], state)
                self.assertEqual(output.call_count, 512); read.assert_not_called()
            value = driver.read_input_checkpoint(path)
            self.assertEqual(value['key_commands'], 529)
            self.assertEqual(value['sequence'], 530)
            self.assertLessEqual(path.stat().st_size, 1024)
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            self.assertNotIn('PRIVATE', json.dumps(value))
            for invalid in ({'stage': 'PRIVATE'}, dict(value, key='PRIVATE'), dict(value, extra='PRIVATE')):
                driver.ssh_fixture.replace_private_json(path, invalid)
                with self.assertRaises((AssertionError, ValueError)): driver.read_input_checkpoint(path)
            driver.ssh_fixture.replace_private_json(path, value)
            path.chmod(0o644)
            with self.assertRaises(AssertionError): driver.read_input_checkpoint(path)
            with self.assertRaises(AssertionError): driver.ssh_fixture.replace_private_json(path, value)
            path.chmod(0o600); path.unlink(); path.symlink_to(root / 'absent')
            with self.assertRaises(OSError): driver.read_input_checkpoint(path)
            with self.assertRaises(OSError): driver.ssh_fixture.replace_private_json(path, value)
            path.unlink(); root.chmod(0o755)
            with self.assertRaises(AssertionError): driver.ssh_fixture.replace_private_json(path, value)

    def test_watchdog_retains_checkpoint_when_window_capture_fails(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        with tempfile.TemporaryDirectory(prefix='veranda-watchdog-checkpoint-', dir='/tmp') as temporary:
            root = Path(temporary); root.chmod(0o700); capture = root / 'failure.png'; path = root / 'last.json'
            with patch('builtins.print'):
                short.input_driver.input_progress({'physical_key_commands': 700}, 'yard-profiles-exact-plan-discard',
                    'read-start', 'named-focus:PRIVATE', 'none', {}, [], {'checkpoint': path})
            identity = (os.getuid(), 123, 4, 5); lifetime = {}
            with patch.object(short.input_driver, 'process_identity', return_value=identity), \
                 patch.object(short.probe, 'X11Toplevel', side_effect=RuntimeError('PRIVATE')):
                short.capture_input_watchdog(lifetime, SimpleNamespace(pid=77, poll=lambda: None), identity,
                                             'x11', {}, capture, 600, path)
            self.assertEqual(lifetime['input_checkpoint']['key_commands'], 700)
            self.assertEqual(lifetime['watchdog_capture_failure_stage'], 'window-before')
            self.assertNotIn('PRIVATE', json.dumps(lifetime))

    def test_x11_watchdog_uses_unique_visible_owned_window(self):
        probe = fixture.probe
        for values, status, pid, accepted in ((['12'], 0, '77', True), ([], 1, '77', False),
                (['12', '13'], 0, '77', False), (['bad'], 0, '77', False), (['12'], 2, '77', False),
                (['12'], 0, '88', False), (['12'], 1, '77', False), (['١٢'], 0, '77', False)):
            with self.subTest(values=values, status=status, pid=pid):
                def query(argv, **options):
                    self.assertIn('--onlyvisible', argv)
                    return SimpleNamespace(returncode=status, stdout='\n'.join(values))
                with patch.object(probe.subprocess, 'run', side_effect=query), \
                     patch.object(probe.subprocess, 'check_output', return_value=pid), patch('builtins.print'):
                    if accepted:
                        window = probe.X11Toplevel(77, {}, lambda: None, visible_only=True)
                        self.assertEqual(window.window, '12')
                    else:
                        with self.assertRaises(RuntimeError): probe.X11Toplevel(77, {}, lambda: None, visible_only=True)

    def test_input_progress_is_bounded_deduplicated_cached_and_excludes_text(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        result={'physical_key_commands':0,'selection_trace':[{'selected':1,'focused':None,'heading':True,'scope':'private text'}]}
        snapshot={'truncated':False};cached=[{'role':37,'name':'private text','states':['FOCUSED']}];state={}
        with patch('builtins.print') as output, patch.object(driver,'owned_tree') as ui_read, \
             patch.object(driver.time,'monotonic') as clock:
            clock.return_value=10
            for _ in range(3):driver.input_progress(result,'first-key-decline','read-start','named-focus:private text','none',snapshot,cached,state)
            self.assertEqual(output.call_count,1)
            self.assertEqual(json.loads(output.call_args.args[0].split(' ',1)[1])['cached_focused_roles'],[37])
            clock.return_value=12.5
            driver.input_progress(result,'first-key-decline','read-start','named-focus:private text','none',snapshot,cached,state)
            self.assertEqual(output.call_count,1)  # Time alone cannot defeat deduplication.
            for index in range(600):
                result['physical_key_commands']=index
                driver.input_progress(result,'first-key-decline','key-start','navigation','Tab',snapshot,cached,state)
            self.assertEqual(output.call_count,512)
            frames=[call.args[0] for call in output.call_args_list]
            self.assertTrue(all(len(frame.encode())<=1050 and 'private text' not in frame for frame in frames))
            self.assertTrue(json.loads(frames[-1].split(' ',1)[1])['truncated'])
            self.assertEqual(json.loads(frames[-1].split(' ',1)[1])['elapsed_seconds'],2.5)
            self.assertTrue(all(call.kwargs=={'flush':True} for call in output.call_args_list))
            ui_read.assert_not_called()
        # Execute the actual coherent nodes path: progress cannot add a read.
        nodes=next(node for node in ast.walk(ast.parse((ROOT/'desktop/wayland-input.py').read_text()))
                   if isinstance(node,ast.FunctionDef) and node.name=='nodes')
        reads=[];namespace={'progress':lambda *args:None,'coherent_observation':driver.coherent_observation,
            'read_tree':lambda end:reads.append(end) or [],'read_deadline':None,'time':driver.time,
            'result':{},'GLib':SimpleNamespace(Error=RuntimeError)}
        exec(compile(ast.Module(body=[nodes],type_ignores=[]),'actual-nodes','exec'),namespace)
        self.assertEqual(namespace['nodes'](len,'navigation'),0)
        self.assertEqual(len(reads),1)

    def test_ime_is_two_local_lifetimes_and_conflicting_flags_fail_before_native_work(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        self.assertEqual(short.short_scenarios(False, True), ['ime', 'ime-restore'])
        self.assertEqual(short.keyboard_lifetime_ms(['ime', 'ime-restore'], short.workload_budget(False, False)), 240000)
        for flags in (('--ime', '--remote'), ('--ime', '--ui'),
                      ('--latencies', '--ime'), ('--latencies', '--environments-diagnostic')):
            with self.subTest(flags=flags), patch.object(sys, 'argv', ['short', '/unused/gui', '/unused/engine', *flags]), \
                 patch.object(short.subprocess, 'run') as native, patch.object(short.subprocess, 'check_output') as query, \
                 contextlib.redirect_stderr(io.StringIO()) as message:
                with self.assertRaises(SystemExit) as error: short.main()
                self.assertIn(f'error: {flags[0]} ', message.getvalue())
                self.assertEqual(error.exception.code, 2)
                native.assert_not_called(); query.assert_not_called()

    def test_delayed_ime_setup_does_not_consume_window_manager_startup_budget(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        tree = ast.parse((ROOT / 'desktop/wayland-short.py').read_text())
        # Run the actual orchestration from IME setup through WM readiness.
        setup = next(node for node in ast.walk(tree) if isinstance(node, ast.If)
                     and any(isinstance(call, ast.Call) and isinstance(call.func, ast.Name)
                             and call.func.id == 'prepare_ime' for call in ast.walk(node)))
        body = next(node.body for node in ast.walk(tree) if isinstance(node, ast.With) and setup in node.body)
        start = body.index(setup)
        window_manager = next(node for node in body[start:] if isinstance(node, ast.If)
                              and isinstance(node.test, ast.Attribute) and node.test.attr == 'x11')
        now = [0.0]; live = SimpleNamespace(poll=lambda: None); setup_calls = []
        def delayed_setup(*args): setup_calls.append(True); now[0] += 15
        namespace = dict(vars(short), args=SimpleNamespace(ime=True, x11=True, remote=False, owner_focus=False, ui=False),
            state=Path('/unused'), env={}, result={}, display=live, x11_deadline=10,
            service=lambda *args: (live, None), prepare_ime=delayed_setup)
        with patch.object(short.time, 'monotonic', side_effect=lambda: now[0]), \
             patch.object(short.fixture, 'private_log', side_effect=lambda path: contextlib.nullcontext(io.StringIO())), \
             patch.object(short.subprocess, 'run', return_value=SimpleNamespace(returncode=0, stdout='4\n', stderr='')) as query:
            exec(compile(ast.Module(body=[setup, window_manager], type_ignores=[]), 'actual-ime-wm-startup', 'exec'), namespace)
        self.assertEqual(setup_calls, [True])
        self.assertEqual(namespace['x11_deadline'] - now[0], 10)
        self.assertEqual(query.call_args.args[0], ['xdotool', 'get_num_desktops'])
        self.assertEqual(query.call_args.kwargs['timeout'], 1)

    def test_ime_uses_physical_two_set_keys_and_rejects_early_or_wrong_commits(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        toggle = ('-M', 'shift', '-k', 'space', '-m', 'shift')
        for readings, accepted in ((['', '', '', '\uac00'], True), (['', 'r'], False), (['', '', '', 'rk'], False)):
            with self.subTest(accepted=accepted):
                values = iter(readings); keys = []; captures = []; persisted = []
                def wait(predicate): self.assertTrue(predicate())
                def execute():
                    driver.compose_ime(lambda *args: keys.append(args), lambda: next(values), wait,
                        lambda *args: captures.append(args), lambda: persisted.append(True) or True)
                if accepted: execute()
                else:
                    with self.assertRaises(AssertionError): execute()
                self.assertEqual(keys[:2], [toggle, ('-k', 'r')])
                if accepted:
                    self.assertEqual(keys, [toggle, ('-k', 'r'), ('-k', 'k'), toggle])
                    self.assertEqual(captures, [('consonant', ''), ('syllable', ''), ('committed', '\uac00')])
                    self.assertEqual(persisted, [True])
                else:
                    self.assertNotIn(('committed', '\uac00'), captures)
                    self.assertEqual(persisted, [])

    def test_wayland_letters_for_an_input_method_have_their_us_key_codes(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        for key, code in (('r', 19), ('k', 37)):  # KEY_R and KEY_K of linux/input-event-codes.h
            arguments = driver.at_its_place(key)
            names = []
            for name in arguments[1::2]:
                if name not in names: names.append(name)  # As wtype numbers them.
            self.assertEqual(names.index(key) + 1, code)
            self.assertEqual(arguments[-2:], ['-k', key])
            self.assertEqual(set(arguments[:-2:2]), {'-p'})

    def test_ime_draft_equality_requires_exact_local_owner_scope_and_field(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        with tempfile.TemporaryDirectory(prefix='veranda-ime-draft-', dir='/tmp') as temporary:
            root = Path(temporary); root.chmod(0o700)
            self.assertTrue(driver.local_ime_draft(root, ''))
            self.assertFalse(driver.local_ime_draft(root))
            for scope, field, value, expected in (({'connection': None, 'host': 'shared', 'yard': None}, 'create:name', '\uac00', True),
                    ({'connection': 'remote', 'host': 'shared', 'yard': None}, 'create:name', '\uac00', False),
                    ({'connection': None, 'host': 'shared', 'yard': {'name': 'default'}}, 'create:name', '\uac00', False),
                    ({'connection': None, 'host': 'shared', 'yard': None}, 'setting:LABEL', '\uac00', False),
                    ({'connection': None, 'host': 'shared', 'yard': None}, 'create:name', 'rk', False)):
                (root / 'desktop.json').write_text(json.dumps({'drafts': [{'scope': scope, 'field': field, 'value': value}]}))
                (root / 'desktop.json').chmod(0o600)
                self.assertEqual(driver.local_ime_draft(root), expected)
            (root / 'desktop.json').write_text(json.dumps({'drafts': []}))
            self.assertTrue(driver.local_ime_draft(root, ''))
            (root / 'desktop.json').chmod(0o644)
            with self.assertRaisesRegex(AssertionError, 'ime_draft_unavailable'):
                driver.local_ime_draft(root, '')

    def test_ime_install_argv_declares_gsettings_provider_only_for_ime(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        class InstallBoundary(Exception): pass
        for x11 in (False, True):
            observed = {}
            for ime in (False, True):
                with self.subTest(x11=x11, ime=ime), tempfile.TemporaryDirectory(prefix='veranda-ime-packages-', dir='/tmp') as temporary:
                    state = Path(temporary); state.chmod(0o700)
                    (state / 'gui').write_bytes(b'host-free input')
                    engine = self.staged_engine(state)
                    commands = []
                    def run(command, *args):
                        commands.append(command)
                        if command[3] == 'install': raise InstallBoundary()
                    argv = ['short', str(state / 'gui'), str(engine)]
                    argv += (['--x11'] if x11 else []) + (['--ime'] if ime else [])
                    with patch.object(short.sys, 'argv', argv), patch.dict(short.os.environ, {'SUBYARD_E2E_VM': '1'}), \
                         patch.object(short.fixture, 'recorded_state', return_value=contextlib.nullcontext(state)), \
                         patch.object(short, 'run', side_effect=run), contextlib.redirect_stdout(io.StringIO()):
                        self.assertEqual(short.main(), 1)
                    self.assertEqual(len(commands), 2)
                    self.assertEqual(commands[0], ['sudo', '-n', 'apt-get', 'update', '-qq'])
                    display = ['xvfb', 'openbox', 'xdotool', 'libx11-6'] if x11 else ['labwc', 'wlrctl', 'wlr-randr', 'wayland-utils', 'wtype', 'grim']
                    base = ['sudo', '-n', 'apt-get', 'install', '-y', '--no-install-recommends', *display,
                            'libgtk-4-1', 'libadwaita-1-0', 'librsvg2-common', 'dbus', 'at-spi2-core', 'python3-gi', 'gir1.2-atspi-2.0', 'openssh-server']
                    observed[ime] = commands[1]
                    if not ime: self.assertEqual(commands[1], base)
                    else:
                        self.assertEqual(commands[1][6 + len(display):11 + len(display)],
                                         ['libglib2.0-bin', 'ibus', 'ibus-hangul', 'ibus-gtk4', 'fonts-noto-cjk'])
                        self.assertEqual([part for part in commands[1] if part not in
                                          ('libglib2.0-bin', 'ibus', 'ibus-hangul', 'ibus-gtk4', 'fonts-noto-cjk')], base)
            self.assertNotIn('libglib2.0-bin', observed[False])

    def test_short_result_names_the_command_that_timed_out(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        with tempfile.TemporaryDirectory(prefix='veranda-short-timeout-', dir='/tmp') as temporary:
            state = Path(temporary); state.chmod(0o700)
            (state / 'gui').write_bytes(b'host-free input')
            engine = self.staged_engine(state)
            def run(command, env, log, timeout):
                if command[3] == 'install': raise subprocess.TimeoutExpired(command, timeout)
            with patch.object(short.sys, 'argv', ['short', str(state / 'gui'), str(engine)]), \
                 patch.dict(short.os.environ, {'SUBYARD_E2E_VM': '1'}), \
                 patch.object(short.fixture, 'recorded_state', return_value=contextlib.nullcontext(state)), \
                 patch.object(short, 'run', side_effect=run), contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(short.main(), 1)
            result = json.loads(output.getvalue().removeprefix('VERANDA_GTK_SHORT '))
            self.assertEqual((result['stage'], result['failure_type']), ('packages', 'TimeoutExpired'))
            self.assertRegex(result['failure_command'], r'^sudo -n apt-get install .* \(limit %d s\)$' % short.APT_TIMEOUT)

    def test_ime_settings_provenance_matches_executed_package_tool_not_completion_basename(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        # Execute the actual command-provider loop bodies, without settings/IBus prerequisites.
        function = next(node for node in ast.parse((ROOT / 'desktop/wayland-short.py').read_text()).body
                        if isinstance(node, ast.FunctionDef) and node.name == 'prepare_ime')
        loop = next(node for node in ast.walk(function) if isinstance(node, ast.For)
                    and isinstance(node.target, ast.Tuple) and [item.id for item in node.target.elts] == ['package', 'basename'])
        for tool_name, fault in ((name, fault) for name in ('gsettings', 'gdbus')
                                for fault in ('none', 'alias', 'foreign', 'missing', 'wrong-package', 'writable', 'not-executable')):
            literal = next(item for item in loop.iter.elts if ast.literal_eval(item) == ('libglib2.0-bin', tool_name))
            first = ast.For(target=loop.target, iter=ast.List(elts=[literal], ctx=ast.Load()), body=loop.body, orelse=[])
            code = compile(ast.fix_missing_locations(ast.Module(body=[first], type_ignores=[])), 'actual IME installed tool', 'exec')
            with self.subTest(tool=tool_name, fault=fault), tempfile.TemporaryDirectory(prefix='veranda-ime-tool-', dir='/tmp') as temporary:
                root = Path(temporary); root.chmod(0o700)
                for name in ('bin', 'completions', 'foreign'): (root / name).mkdir(mode=0o700)
                tool = root / 'bin' / tool_name; tool.write_bytes(b'#!/bin/sh\nexit 0\n'); tool.chmod(0o755)
                metadata = root / 'completions' / tool_name; metadata.write_bytes(b'completion metadata'); metadata.chmod(0o644)
                foreign = root / 'foreign' / tool_name; foreign.write_bytes(tool.read_bytes()); foreign.chmod(0o755)
                (root / 'bin-alias').symlink_to(root / 'bin', target_is_directory=True)
                path = str(root / ('bin-alias' if fault == 'alias' else 'foreign' if fault == 'foreign' else 'bin'))
                if fault == 'missing': path = ''
                if fault == 'writable': tool.chmod(0o777)
                if fault == 'not-executable': tool.chmod(0o644)
                declared = [metadata] if fault == 'wrong-package' else [tool, metadata]
                def query(command):
                    self.assertEqual(command, ['dpkg-query', '-L', 'libglib2.0-bin'])
                    return '\n'.join(str(item) for item in declared)
                evidence = {'installed_files': []}
                namespace = dict(short.__dict__, query=query, env={'PATH': path}, evidence=evidence)
                if fault in ('none', 'alias'):
                    exec(code, namespace)
                    self.assertEqual(evidence['installed_files'], [{'package': 'libglib2.0-bin', 'basename': tool_name,
                        'sha256': hashlib.sha256(tool.read_bytes()).hexdigest()}])
                else:
                    with self.assertRaisesRegex(AssertionError, 'ime_installed_input_missing'): exec(code, namespace)
                    self.assertEqual(evidence['installed_files'], [])

    def test_ime_setup_checks_real_script_readback_and_owns_a_foreground_private_daemon(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        for fault in ('none', 'settings', 'engine', 'config-unavailable', 'config-probe-timeout', 'daemon-dead', 'config-late'):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory(prefix='veranda-ime-setup-', dir='/tmp') as temporary:
                state = Path(temporary); state.chmod(0o700); settings = {}; services = []; env = {'PATH': str(state)}; evidence = {}
                names = ('gsettings', 'gdbus', 'ibus-dconf', 'libim-ibus.so', 'ibus-engine-hangul', 'org.freedesktop.ibus.engine.hangul.gschema.xml')
                for name in names: (state / name).write_bytes(b'host-free metadata fixture')
                (state / 'gsettings').chmod(0o755)
                (state / 'gdbus').chmod(0o755)
                (state / 'ibus-dconf').chmod(0o755)
                clock = [0.0]; config_queries = []; engine_started = []; order = []
                def sleep(seconds): clock[0] += seconds
                def run(command, **kwargs):
                    if command[0] == 'gsettings': settings[tuple(command[2:4])] = command[4]
                    else:
                        self.assertEqual(command, ['ibus', 'engine', 'hangul'])
                        self.assertIn('config-ready', order)
                        engine_started.append(True)
                    return SimpleNamespace(returncode=0)
                def query(command, **kwargs):
                    if command[0] == 'gdbus':
                        self.assertEqual(command, ['gdbus', 'call', '--address', env['IBUS_ADDRESS'],
                            '--dest', 'org.freedesktop.DBus', '--object-path', '/org/freedesktop/DBus',
                            '--method', 'org.freedesktop.DBus.GetNameOwner', 'org.freedesktop.IBus.Config'])
                        self.assertGreater(kwargs['timeout'], 0)
                        self.assertLessEqual(kwargs['timeout'], min(1, 10 - clock[0]))
                        config_queries.append((clock[0], kwargs['timeout']))
                        if fault == 'config-probe-timeout':
                            clock[0] += kwargs['timeout']
                            raise subprocess.TimeoutExpired(command, kwargs['timeout'])
                        if fault == 'config-unavailable' or len(config_queries) == 1:
                            raise subprocess.CalledProcessError(1, command)
                        if fault == 'config-late': clock[0] = 10.1
                        order.append('config-ready')
                        return "(':1.1',)"
                    if command[:2] == ['gsettings', 'get']:
                        return "'wrong'" if fault == 'settings' else settings[tuple(command[2:4])]
                    if command[:2] == ['ibus', 'engine']: return 'wrong' if fault == 'engine' else 'hangul'
                    if command[:2] == ['dpkg-query', '-W']:
                        self.assertEqual(command[3:], ['libglib2.0-bin', 'ibus', 'ibus-hangul', 'ibus-gtk4', 'fonts-noto-cjk'])
                        return 'libglib2.0-bin fixture-version\nibus fixture-version'
                    self.assertEqual(command[:2], ['dpkg-query', '-L'])
                    return '\n'.join(str(state / name) for name in names)
                def service(name, command):
                    services.append((name, command))
                    return SimpleNamespace(poll=lambda: 1 if fault == 'daemon-dead' else None), None
                with patch.object(short.subprocess, 'run', side_effect=run), \
                     patch.object(short.subprocess, 'check_output', side_effect=query), patch.object(Path, 'is_socket', return_value=True), \
                     patch.object(short.time, 'monotonic', side_effect=lambda: clock[0]), patch.object(short.time, 'sleep', side_effect=sleep):
                    if fault == 'none': short.prepare_ime(state, env, service, evidence)
                    else:
                        expected = 'ime_.*readback_mismatch' if fault in ('settings', 'engine') else 'ime_(daemon|config)_unavailable'
                        with self.assertRaisesRegex(AssertionError, expected):
                            short.prepare_ime(state, env, service, evidence)
                if fault in ('config-unavailable', 'config-probe-timeout', 'daemon-dead', 'config-late'):
                    self.assertEqual(engine_started, [])
                if fault == 'config-unavailable': self.assertLess(clock[0], 10.051)
                if fault == 'config-late': self.assertEqual(clock[0], 10.1)
                if fault == 'settings': self.assertEqual(services, [])
                else:
                    self.assertEqual(len(services), 1)
                    name, command = services[0]
                    self.assertEqual(name, 'ibus'); self.assertNotIn('--single', command)
                    self.assertIn('--config=' + shlex.quote(str(state / 'ibus-dconf')), command); self.assertIn('--panel=disable', command)
                    self.assertNotIn('--daemonize', command); self.assertNotIn('--replace', command)
                    self.assertIn('--address=unix:path=' + str(state / 'ibus-bus'), command)
                if fault == 'none':
                    self.assertEqual(evidence['stage'], 'ready')
                    self.assertEqual(env['GTK_IM_MODULE'], 'ibus')
                    self.assertEqual(env['GSETTINGS_BACKEND'], 'keyfile')
                    self.assertEqual(evidence['settings']['use-system-keyboard-layout'], 'true')
                    self.assertTrue(evidence['config_ready_on_private_bus'])
                    self.assertGreaterEqual(len(config_queries), 2)
                    self.assertIn('libglib2.0-bin fixture-version', evidence['packages'])
                    self.assertIn({'package': 'libglib2.0-bin', 'basename': 'gsettings',
                                   'sha256': hashlib.sha256((state / 'gsettings').read_bytes()).hexdigest()},
                                  evidence['installed_files'])

    def test_functional_workload_budgets_distinguish_expanded_remote_ui(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        self.assertEqual([short.workload_budget(remote, ui) for remote, ui in
            ((False, False), (False, True), (True, False), (True, True))], [90, 90, 360, 600])
        lifetimes = []
        for remote, ui in ((False, False), (False, True), (True, False), (True, True)):
            scenarios = short.short_scenarios(remote)
            workload = short.workload_budget(remote, ui)
            lifetime = short.keyboard_lifetime_ms(scenarios, workload)
            self.assertGreaterEqual(lifetime, len(scenarios) * (workload + 15) * 1000)
            self.assertLessEqual(lifetime * 1000, 2**31 - 1)  # wtype converts milliseconds to microseconds.
            lifetimes.append(lifetime)
        self.assertEqual(lifetimes, [120000, 120000, 1170000, 1890000])

    def test_package_wayland_close_rejects_foreign_ambiguous_inactive_or_changed_owner(self):
        spec = importlib.util.spec_from_file_location('gtk_package', ROOT / 'dev/e2e/veranda-package-ui.py')
        package = importlib.util.module_from_spec(spec); spec.loader.exec_module(package)
        for fault in ('foreign-process', 'foreign-window', 'ambiguous', 'inactive', 'changed-owner', 'none'):
            with self.subTest(fault=fault):
                window = fixture.probe.WlrToplevel('/synthetic/wayland', 'org.subyard.Veranda')
                guards = []
                def owned():
                    guards.append(True)
                    if fault == 'foreign-process' or fault == 'changed-owner' and len(guards) > 1:
                        raise AssertionError('owned_gui_identity_changed')
                def command(action, *matches):
                    if action == 'list':
                        return {'foreign-window': 'foreign: title\n',
                                'ambiguous': 'org.subyard.Veranda: one\norg.subyard.Veranda: two\n'}.get(fault, 'org.subyard.Veranda: title\n')
                    if action == 'find':
                        self.assertEqual(matches, ('app_id:org.subyard.Veranda', 'state:unminimized', 'state:active'))
                        if fault == 'inactive': raise RuntimeError('no active window acknowledgement')
                    return ''
                with patch.object(window, 'command', side_effect=command), \
                     patch.object(fixture.probe.time, 'monotonic', side_effect=[0, 6] if fault == 'inactive' else None), \
                     patch.object(package.subprocess, 'run') as physical:
                    if fault == 'none':
                        receipt = package.wayland_close(SimpleNamespace(owned=owned), window)
                        self.assertTrue(receipt['activated_acknowledged'])
                        self.assertIn('protocol has no PID', receipt['binding'])
                        physical.assert_called_once_with(['wtype', '-s', '100', '-M', 'alt', '-k', 'F4', '-m', 'alt', '-s', '100'], check=True, timeout=3)
                        self.assertEqual(len(guards), 3)
                    else:
                        with self.assertRaises((RuntimeError, AssertionError)):
                            package.wayland_close(SimpleNamespace(owned=owned), window)
                        physical.assert_not_called()

    def test_package_wayland_nonempty_compositor_prevents_actual_app_launch(self):
        code = (ROOT / 'dev/e2e/veranda-package.sh').read_text().split("<<'PY'\n", 1)[1].split('\nPY\n', 1)[0]
        boundary = next(node for node in ast.walk(ast.parse(code)) if isinstance(node, ast.If)
            and any(isinstance(item, ast.Expr) and isinstance(item.value, ast.Call)
                    and isinstance(item.value.func, ast.Attribute) and item.value.func.attr == 'require_empty' for item in node.body))
        launch = next(node for node in ast.walk(ast.parse(code)) if isinstance(node, ast.Assign)
            and isinstance(node.value, ast.Call) and isinstance(node.value.func, ast.Name)
            and node.value.func.id == 'launch_logged' and isinstance(node.targets[0], ast.Tuple)
            and node.targets[0].elts[0].id == 'app')
        actual = compile(ast.Module(body=[boundary, launch], type_ignores=[]), 'actual-package-prelaunch', 'exec')
        for initial in ('foreign: existing\n', 'org.subyard.Veranda: existing\n', ''):
            with self.subTest(initial=bool(initial)), patch.object(fixture.probe.WlrToplevel, 'command', return_value=initial), \
                 patch.object(subprocess, 'run') as physical:
                launches = []
                namespace = {'backend': 'wayland', 'probe': fixture.probe,
                    'environment': {'WAYLAND_DISPLAY': '/synthetic/wayland'}, 'subprocess': subprocess,
                    'launch_logged': lambda *args, **kwargs: launches.append(args) or (None, None)}
                if initial:
                    with self.assertRaisesRegex(RuntimeError, 'initially empty'):
                        exec(actual, namespace)
                    self.assertEqual(launches, [])
                else:
                    exec(actual, namespace)
                    self.assertEqual(len(launches), 1)
                physical.assert_not_called()

    def test_package_cleanup_attempts_every_owned_tree_and_preserves_original_failure(self):
        code = (ROOT / 'dev/e2e/veranda-package.sh').read_text().split("<<'PY'\n", 1)[1].split('\nPY\n', 1)[0]
        parsed = ast.parse(code)
        stop = next(node for node in parsed.body if isinstance(node, ast.FunctionDef) and node.name == 'stop_owned')
        final = next(node.finalbody for node in ast.walk(parsed) if isinstance(node, ast.Try)
                     and node.finalbody and isinstance(node.finalbody[0], ast.Assign)
                     and any(isinstance(target, ast.Name) and target.id == 'original_failure' for target in node.finalbody[0].targets))
        for original in (False, True):
            with self.subTest(original=original), tempfile.TemporaryDirectory(prefix='veranda-package-cleanup-', dir='/tmp') as temporary:
                events = []
                def owned(name, fail=False):
                    def stop(process):
                        events.append((name, process))
                        if fail: raise RuntimeError('private cleanup detail')
                    return SimpleNamespace(stop=stop)
                namespace = {'cleanup_errors': [], 'sys': sys, 'contextlib': contextlib, 'display_state': Path(temporary),
                    'tree': owned('app', True), 'app': 1, 'services': [(2, owned('bus')), (3, owned('compositor'))],
                    'stderr_workers': [], '__import__': __import__,
                    'x11': SimpleNamespace(close=lambda: events.append(('x11', None)))}
                exec(compile(ast.Module(body=[stop], type_ignores=[]), 'actual-stop-owned', 'exec'), namespace)
                final_code = compile(ast.Module(body=final, type_ignores=[]), 'actual-package-cleanup', 'exec')
                with contextlib.redirect_stderr(io.StringIO()) as diagnostic:
                    if original:
                        with self.assertRaisesRegex(ValueError, 'original failure'):
                            try: raise ValueError('original failure')
                            finally: exec(final_code, namespace)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'fixture cleanup failed'):
                            exec(final_code, namespace)
                self.assertEqual(events, [('app', 1), ('compositor', 3), ('bus', 2), ('x11', None)])
                self.assertNotIn('private', diagnostic.getvalue())

    def test_package_stderr_is_private_bounded_and_drained_during_wait(self):
        code=(ROOT/'dev/e2e/veranda-package.sh').read_text().split("<<'PY'\n",1)[1].split('\nPY\n',1)[0]
        launch=next(node for node in ast.parse(code).body if isinstance(node,ast.FunctionDef) and node.name=='launch_logged')
        with tempfile.TemporaryDirectory(prefix='veranda-package-stderr-',dir='/tmp') as temporary:
            state=Path(temporary);state.chmod(0o700)
            namespace={'os':os,'state':state,'phase':'install','threading':__import__('threading'),'subprocess':subprocess}
            exec(compile(ast.Module(body=[launch],type_ignores=[]),'actual-package-log','exec'),namespace)
            process,worker=namespace['launch_logged']([sys.executable,'-c',
                "import sys;sys.stderr.buffer.write(b'x'*(2*1024*1024+65536));sys.stderr.flush();print('done')"],
                'app',stdout=subprocess.PIPE)
            self.assertIsNone(process.stderr)  # communicate cannot race the private drain.
            self.assertEqual(process.communicate(timeout=5)[0],b'done\n')
            self.assertEqual(process.returncode,0)
            worker.join(timeout=2);self.assertFalse(worker.is_alive())
            path=state/'gtk-install-app-stderr.log'
            self.assertEqual(path.stat().st_size,2*1024*1024)
            self.assertEqual(path.stat().st_mode & 0o777,0o600)
            self.assertEqual(path.stat().st_nlink,1)
            fdopen=os.fdopen
            class FailedLog:
                def __init__(self,file):self.file=file
                def __enter__(self):return self
                def __exit__(self,*args):self.file.close()
                def write(self,data):raise OSError('diagnostic write failed')
            def failing_log(fd,mode,*args,**kwargs):
                file=fdopen(fd,mode,*args,**kwargs)
                return FailedLog(file) if mode=='wb' else file
            with patch.object(os,'fdopen',side_effect=failing_log):
                process,worker=namespace['launch_logged']([sys.executable,'-c',
                    "import sys;sys.stderr.buffer.write(b'x'*131072);sys.exit(17)"],
                    'driver',stdout=subprocess.PIPE)
                process.communicate(timeout=5);worker.join(timeout=2)
            self.assertEqual(process.returncode,17)  # Diagnostic I/O preserves the child's original failure.
            self.assertFalse(worker.is_alive())

    def test_package_diagnostic_uses_cached_readiness_without_extra_getters_or_text(self):
        spec=importlib.util.spec_from_file_location('gtk_package',ROOT/'dev/e2e/veranda-package-ui.py')
        package=importlib.util.module_from_spec(spec);spec.loader.exec_module(package)
        atspi=SimpleNamespace(Role=SimpleNamespace(LABEL=29,PUSH_BUTTON=43,LIST_ITEM=32,PANEL=39,GROUPING=98),
            StateType=SimpleNamespace(SHOWING='showing',ENABLED='enabled',SENSITIVE='sensitive',SELECTED='selected'))
        calls=[]
        def node(role,name,state=None):
            return SimpleNamespace(get_state_set=lambda:SimpleNamespace(contains=lambda state:state in ('showing','sensitive')),
                get_role=lambda:role,get_name=lambda:calls.append(True) or name,get_description=lambda:state)
        def host(state,*said,connects=1,again=1):return [node(43,'Refresh'),node(32,'This computer',state),
            *[node(43,'Connect a server')]*connects,*[node(43,'Try again')]*again,*(node(29,text) for text in said)]
        diagnostics={}
        self.assertEqual(package.gtk_ready([*host('Can\u2019t be reached','Subyard is not on this computer',connects=2),
            node(29,'private_error: private detail')],atspi,diagnostics=diagnostics)['kind'],
            'gtk-controllable-actionable-owner-error')
        needs='Veranda and the Subyard on this computer do not fit together'
        absent,silent='Subyard is not on this computer','Subyard on this computer does not answer'
        error='gtk-controllable-actionable-owner-error'
        for state,said,kind in (('Needs an update',[needs],error),('Needs an update',[],None),
                ('Needs an update',['Another text'],None),('Can\u2019t be reached',[needs],None),
                ('Can\u2019t be reached',[silent],error),('Can\u2019t be reached',[absent],None),
                ('Can\u2019t be reached',[silent,absent],None),('Can\u2019t be reached',[],None),
                ('Sign-in refused',[silent],None),
                ('Connected',[],'gtk-controllable-fleet'),('Connecting\u2026',[],None),('Not connected',[],None)):
            found=package.gtk_ready(host(state,*said),atspi)
            self.assertEqual(found and found['kind'],kind,(state,said))
        for state,said,connects,again in (('Connected',[],2,0),('Can\u2019t be reached',[silent],2,1),
                ('Can\u2019t be reached',[silent],1,0),('Can\u2019t be reached',[absent],2,2),
                ('Needs an update',[needs],2,1),('Needs an update',[needs],0,1)):
            self.assertIsNone(package.gtk_ready(host(state,*said,connects=connects,again=again),atspi),(state,said))
        diagnostics['last_readiness']['private_text']='private detail'
        before=len(calls);observer=SimpleNamespace(diagnostics=diagnostics)
        with contextlib.redirect_stderr(io.StringIO()) as output:
            package.package_diagnostic('readiness',observer,RuntimeError('private detail'))
        self.assertEqual(len(calls),before)
        frame=json.loads(output.getvalue().split(' ',1)[1])
        self.assertEqual(frame['failure_type'],'RuntimeError')
        self.assertEqual(frame['last_complete_readiness']['enabled_refresh'],0)
        self.assertEqual(frame['last_complete_readiness']['sensitive_refresh'],1)
        self.assertNotIn('private',output.getvalue())
        with patch('builtins.print',side_effect=OSError('private')):
            package.package_diagnostic('readiness',observer,RuntimeError('original'))

    def test_actual_input_watchdog_captures_before_cleanup_without_masking_timeout(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec); spec.loader.exec_module(short)
        loop=next(node for node in ast.walk(ast.parse((ROOT/'desktop/wayland-short.py').read_text()))
                  if isinstance(node,ast.While) and ast.unparse(node.test)=='action.poll() is None')
        for fault in ('none','capture','process','window','window-before'):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory(prefix='veranda-watchdog-',dir='/tmp') as temporary:
                state=Path(temporary);state.chmod(0o700);events=[];lifetime={};identity=(os.getuid(),123,4,5)
                checkpoint=state/'last.json'
                with patch('builtins.print'):
                    short.input_driver.input_progress({'physical_key_commands':700},'yard-profiles-exact-plan-discard',
                        'read-start','named-focus:PRIVATE','none',{},[],{'checkpoint':checkpoint})
                window=SimpleNamespace(window='12',singleton=lambda:'13' if fault=='window' else '12')
                def window_probe(*args, **options):
                    self.assertEqual(options, {'visible_only': True})
                    if fault=='window-before':raise RuntimeError('private diagnostic detail')
                    return window
                def capture(argv,**options):
                    events.append('capture')
                    self.assertEqual(options['env']['DISPLAY'],':99')
                    if fault=='capture':raise subprocess.TimeoutExpired(['capture'],5)
                    Path(argv[-1]).write_bytes(b'owned screenshot')
                namespace={'action':SimpleNamespace(poll=lambda:None),'tree':SimpleNamespace(sample=lambda:events.append('sample')),
                    'time':short.time,'deadline':0,'capture_input_watchdog':short.capture_input_watchdog,
                    'lifetime':lifetime,'app':SimpleNamespace(pid=77,poll=lambda:None),'gui_identity':identity,
                    'result':{'backend':'x11'},'env':{'DISPLAY':':99'},'state':state,'args':SimpleNamespace(remote=True),
                    'workload_seconds':600,'checkpoint':checkpoint,'observations':None}
                with patch.object(short.time,'monotonic',return_value=1), \
                     patch.object(short.input_driver,'process_identity',return_value=(999,123,4,5) if fault=='process' else identity), \
                     patch.object(short.probe,'X11Toplevel',side_effect=window_probe), \
                     patch.object(short.input_driver.subprocess,'run',side_effect=capture):
                    with self.assertRaisesRegex(AssertionError,'physical_input_watchdog'):
                        with fixture.cleanup_on_exit(lambda:events.append('cleanup'),'test'):
                            exec(compile(ast.Module(body=[loop],type_ignores=[]),'actual-watchdog','exec'),namespace)
                self.assertEqual(events,['sample','cleanup'] if fault in ('process','window-before') else ['sample','capture','cleanup'])
                self.assertIn('watchdog_capture_seconds',lifetime)
                self.assertEqual(lifetime['input_checkpoint']['key_commands'],700)
                if fault=='none':
                    self.assertEqual(lifetime['watchdog_capture']['workload_deadline_seconds'],600)
                    self.assertEqual((state/'failure.png').stat().st_mode & 0o777,0o600)
                else:
                    self.assertIn('watchdog_capture_failure_type',lifetime)
                    self.assertEqual(lifetime['watchdog_capture_failure_stage'],
                        {'capture':'screenshot','process':'process-before','window':'window-after','window-before':'window-before'}[fault])
                    self.assertNotIn('private diagnostic detail',json.dumps(lifetime))
                    self.assertFalse((state/'failure.png').exists())

    def test_failure_handler_retains_only_last_owned_source_frame_and_original_classification(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        tree = ast.parse((ROOT / 'desktop/wayland-input.py').read_text())
        handler = next(node for node in ast.walk(tree) if isinstance(node, ast.ExceptHandler)
                       and node.name == 'error' and node.body
                       and ast.unparse(node.body[0]).startswith('result.update(failure_stage=stage'))
        actual = ast.fix_missing_locations(ast.Module(body=[ast.Try(
            body=[ast.Expr(value=ast.Call(func=ast.Name(id='own_outer', ctx=ast.Load()), args=[], keywords=[]))],
            handlers=[handler], orelse=[], finalbody=[])], type_ignores=[]))
        for failure in ('focus', 'structure', 'foreign'):
            with self.subTest(failure=failure):
                result = {'original_exit_code': 1}; collectors = []
                detail = 'Navigation row 0 has the wrong list parent'
                owned_error = (driver.InconsistentNavigation(detail) if failure == 'structure'
                               else AssertionError('focus_target_unavailable'))
                namespace = dict(vars(driver), result=result, stage='synthetic-stage', deeper_foreign=failure == 'foreign',
                                 ime_observation=None, owned_error=owned_error,
                                 retain_failure_diagnostics=lambda value, collect: collectors.append(collect))
                private = 'PRIVATE_TRACE_MARKER'
                exec(compile("def foreign_private_frame():\n    raise RuntimeError('" + private + "')\n",
                             '/private/' + private, 'exec'), namespace)
                source = ("def own_outer():\n    own_inner()\n"
                          "def own_inner():\n    if deeper_foreign:\n        foreign_private_frame()\n"
                          "    else:\n        raise owned_error\n")
                exec(compile(source, driver.__file__, 'exec'), namespace)
                with patch.object(driver.subprocess, 'run') as rpc, \
                        patch.object(driver.subprocess, 'check_output') as read, \
                        patch.object(driver, 'capture_view') as capture:
                    exec(compile(actual, 'actual-exception-handler', 'exec'), namespace)
                    rpc.assert_not_called(); read.assert_not_called(); capture.assert_not_called()
                self.assertEqual(result['original_exit_code'], 1)
                self.assertEqual(result['failure_stage'], 'synthetic-stage')
                self.assertEqual(result['failure_type'], 'RuntimeError' if failure == 'foreign' else type(owned_error).__name__)
                if failure == 'foreign':
                    self.assertNotIn('failure_reason', result)
                elif failure == 'structure':
                    self.assertEqual(result['failure_reason'], 'inconsistent_navigation_snapshot')
                    self.assertEqual(result['failure_detail'], detail)
                else:
                    self.assertEqual(result['failure_reason'], 'focus_target_unavailable')
                self.assertEqual(result['failure_source_frame'], {'function': 'own_inner', 'line': 5 if failure == 'foreign' else 7})
                self.assertEqual(len(collectors), 1)  # Existing diagnostic callback remains deferred.
                self.assertNotIn(private, json.dumps(result))
                self.assertNotIn(driver.__file__, json.dumps(result))
                self.assertNotIn('foreign_private_frame', json.dumps(result))

    def test_failed_diagnostics_preserve_original_failure_and_remove_partial_image(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        original = {'original_exit_code': 1, 'failure_type': 'TimeoutError', 'failure_stage': 'local-connected'}
        result = dict(original)
        def failed():
            raise subprocess.TimeoutExpired(['diagnostic'], 5)
        driver.retain_failure_diagnostics(result, failed)
        self.assertEqual({key: result[key] for key in original}, original)
        self.assertEqual(result['diagnostic_failure_type'], 'TimeoutExpired')
        with tempfile.TemporaryDirectory(prefix='veranda-diagnostic-', dir='/tmp') as temporary:
            capture = Path(temporary) / 'failure.png'
            with patch.dict(os.environ, DISPLAY=':99'), \
                    patch.object(driver.subprocess, 'run', side_effect=subprocess.TimeoutExpired(['capture'], 5)):
                with self.assertRaises(subprocess.TimeoutExpired):
                    driver.capture_view('x11', capture)
            self.assertFalse(capture.exists())

    def test_x11_physical_input_refuses_foreign_or_ambiguous_windows(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        for windows, owner in ((b'12\n13\n', b'77\n'), (b'12\n', b'88\n')):
            with self.subTest(windows=windows, owner=owner), \
                    patch.object(driver.subprocess, 'check_output', side_effect=[windows, owner]), \
                    patch.object(driver.subprocess, 'run') as physical:
                with self.assertRaises(AssertionError):
                    driver.x11_key(77, 'alt+r')
                physical.assert_not_called()
        with patch.object(driver.subprocess, 'check_output') as windows, \
                patch.object(driver.subprocess, 'run') as physical:
            with self.assertRaises(ValueError):
                driver.x11_key(77, 'Delete')
            windows.assert_not_called()
            physical.assert_not_called()
        with patch.object(driver.subprocess, 'check_output', side_effect=[b'12\n', b'77\n', b'12\n', b'77\n']), \
                patch.object(driver.subprocess, 'run') as physical:
            driver.x11_key(77, 'F6')
            self.assertEqual(physical.call_args_list[-1].args[0],
                             ['xdotool', 'key', '--clearmodifiers', 'F6'])

    def test_x11_unicode_survives_queued_input_after_temporary_keymap_reset(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec); spec.loader.exec_module(driver)
        queued = []
        with patch.object(driver, 'x11_input', side_effect=lambda pid, args: queued.append(args)):
            driver.x11_keys(77, ('-M', 'ctrl', '-k', 'a', '-m', 'ctrl', '庭院 مرحبا α'), lambda: None)
        # A busy GTK consumer handles these after xdotool has restored its
        # temporary Unicode mappings. Ordinary ASCII keycodes remain available;
        # GTK's native Unicode entry uses only those stable physical keys.
        text, composing = '', None
        for args in queued:
            if args[0] == 'type':
                text += ''.join(char for char in args[-1] if 32 <= ord(char) < 127)
                continue
            for key in args[4:] if len(args) > 3 else args[2:]:
                if key == 'ctrl+a': text = ''
                elif key == 'ctrl+shift+u': composing = ''
                elif key == 'Return':
                    self.assertIsNotNone(composing)
                    text += chr(int(composing, 16)); composing = None
                else:
                    self.assertIsNotNone(composing)
                    self.assertIn(key, '0123456789abcdef')  # gitleaks:allow (hex digits)
                    composing += key
        self.assertIsNone(composing)
        self.assertEqual(text, '庭院 مرحبا α')

    def test_x11_translation_preserves_shortcuts_text_and_per_event_guards(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        with patch.object(driver, 'x11_key') as key, patch.object(driver, 'x11_input') as text:
            owned = unittest.mock.Mock()
            driver.x11_keys(77, ('-M', 'ctrl', '-k', 'a', '-m', 'ctrl', '庭院 مرحبا α',
                                 '-k', 'Return', '-k', 'Down', '-k', 'F6'), owned)
            self.assertEqual([call.args for call in key.call_args_list],
                             [(77, 'ctrl+a'), (77, 'Return'), (77, 'Down'), (77, 'F6')])
            self.assertEqual(text.call_count, 10)
            self.assertEqual(text.call_args_list[0].args,
                             (77, ['key', '--clearmodifiers', '--delay', '25', 'ctrl+shift+u', '5', 'e', 'a', 'd', 'Return']))
            self.assertEqual(text.call_args_list[-1].args,
                             (77, ['key', '--clearmodifiers', '--delay', '25', 'ctrl+shift+u', '3', 'b', '1', 'Return']))
            self.assertEqual(owned.call_count, 14)
            key.reset_mock(); text.reset_mock(); owned.reset_mock()
            for arguments in (('-k', 'Tab', '-k'), ('-M', 'alt', '-k', 'r'), ('-k', 'Delete'),
                              ('-k', 'F7'), ('-M', 'alt', '-k', 'F6'),
                              ('-M', 'ctrl', 'text', '-m', 'ctrl'), ('--window', '12')):
                with self.subTest(arguments=arguments), self.assertRaises(ValueError):
                    driver.x11_keys(77, arguments, owned)
            key.assert_not_called(); text.assert_not_called(); owned.assert_not_called()

    def test_x11_activation_must_retain_the_exact_owned_window(self):
        spec = importlib.util.spec_from_file_location('gtk_input', ROOT / 'desktop/wayland-input.py')
        driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(driver)
        for replies in ([b'12\n', b'77\n', b'13\n'], [b'12\n', b'77\n', b'12\n', b'88\n']):
            with self.subTest(replies=replies), patch.object(driver.subprocess, 'check_output', side_effect=replies), \
                    patch.object(driver.subprocess, 'run') as physical:
                with self.assertRaisesRegex(AssertionError, 'owned_x11_window_changed'):
                    driver.x11_key(77, 'Return')
                self.assertEqual(physical.call_args_list[0].args[0], ['xdotool', 'windowactivate', '--sync', '12'])
                self.assertEqual(physical.call_count, 1)

    def test_x11_remote_and_ui_reach_the_vm_guard(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(short)
        # A self-hosted runner or another CI is not a disposable machine.
        for machine in ({'SUBYARD_E2E_VM': '0', 'GITHUB_ACTIONS': '', 'RUNNER_ENVIRONMENT': ''},
                        {'SUBYARD_E2E_VM': '', 'GITHUB_ACTIONS': 'true', 'RUNNER_ENVIRONMENT': 'self-hosted'},
                        {'SUBYARD_E2E_VM': '', 'GITHUB_ACTIONS': '', 'RUNNER_ENVIRONMENT': 'github-hosted'}):
            for flags in (['--remote'], ['--remote', '--ui']):
                stderr = io.StringIO()
                with self.subTest(flags=flags, machine=machine), patch.object(sys, 'argv', ['short', 'gui', 'engine', '--x11', *flags]), \
                        patch.dict(os.environ, machine), \
                        patch.object(short.subprocess, 'run') as native, contextlib.redirect_stderr(stderr):
                    with self.assertRaises(SystemExit) as error:
                        short.main()
                    self.assertEqual(error.exception.code, 2)
                    self.assertIn('requires an unprivileged user on a disposable', stderr.getvalue())
                    native.assert_not_called()
        self.assertTrue(short.disposable_machine({'GITHUB_ACTIONS': 'true', 'RUNNER_ENVIRONMENT': 'github-hosted'}))
        self.assertTrue(short.disposable_machine({'SUBYARD_E2E_VM': '1'}))

    def test_short_refuses_prepared_assets(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(short)
        stderr = io.StringIO()
        with patch.object(sys, 'argv', ['short', 'gui', 'engine', '--x11', '--prepared-assets', 'assets']), \
                patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'RUNNER_ENVIRONMENT': 'github-hosted'}), \
                patch.object(short.subprocess, 'run') as native, contextlib.redirect_stderr(stderr):
            with self.assertRaises(SystemExit) as error:
                short.main()
        self.assertEqual(error.exception.code, 2)
        self.assertIn('--prepared-assets is not ported', stderr.getvalue())
        native.assert_not_called()

    def test_sshd_option_is_dropped_only_when_sshd_does_not_know_it(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(short)
        for stderr, supported in (('', True),
                                  ('check: line 2: Bad configuration option: PerSourcePenalties\n', False),
                                  ('Missing privilege separation directory: /run/sshd\n', True)):
            with self.subTest(stderr=stderr), tempfile.TemporaryDirectory(prefix='veranda-sshd-option-', dir='/tmp') as temporary:
                state = Path(temporary)
                rc = 0 if not stderr else 255
                with patch.object(short.subprocess, 'run', return_value=SimpleNamespace(returncode=rc, stderr=stderr)) as native:
                    self.assertIs(short.sshd_option_supported('/usr/sbin/sshd', state / 'host-key',
                                                              'PerSourcePenalties no', state, {}), supported)
                self.assertEqual(native.call_args.args[0], ['/usr/sbin/sshd', '-t', '-f', str(state / 'sshd-option-check')])
                self.assertEqual((state / 'sshd-option-check').read_text(),
                                 'HostKey ' + str(state / 'host-key') + '\nPerSourcePenalties no\n')

    def test_short_engine_must_be_a_staged_release_runtime(self):
        spec = importlib.util.spec_from_file_location('gtk_short', ROOT / 'desktop/wayland-short.py')
        short = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(short)
        with tempfile.TemporaryDirectory(prefix='veranda-short-engine-', dir='/tmp') as temporary:
            root = Path(temporary)
            for name in ('gui', 'yard'):
                (root / name).write_bytes(b'host-free input')
            stderr = io.StringIO()
            with patch.object(sys, 'argv', ['short', str(root / 'gui'), str(root / 'yard'), '--x11']), \
                    patch.dict(os.environ, {'GITHUB_ACTIONS': 'true', 'RUNNER_ENVIRONMENT': 'github-hosted'}), \
                    patch.object(short.subprocess, 'run') as native, contextlib.redirect_stderr(stderr):
                with self.assertRaises(SystemExit) as error:
                    short.main()
            self.assertEqual(error.exception.code, 2)
            self.assertIn('extracted release runtime', stderr.getvalue())
            native.assert_not_called()

    def test_fresh_release_uses_installed_owner_and_refuses_a_different_engine(self):
        for same_engine in (False, True):
            with self.subTest(same_engine=same_engine), \
                    tempfile.TemporaryDirectory(prefix='veranda-release-', dir='/tmp') as temporary:
                state = Path(temporary)
                release = state / 'release'
                (release / 'runtime/bin').mkdir(parents=True)
                (release / 'runtime/scripts').mkdir()
                (release / 'runtime/bin/yard').touch()
                engine = release / 'runtime/bin/yard-engine'
                engine.write_bytes(b'candidate')
                bundle = release / 'subyard-0.1.1-linux-amd64.tar.gz'
                bundle.touch()
                installer = release / 'subyard-install-runtime-release.sh'
                env = {'SUBYARD_CONFIG_HOME': str(state / 'config'), 'SUBYARD_HOME': str(state / 'data')}
                commands = []
                def native(argv, current, log, **options):
                    commands.append(argv)
                    self.assertIs(current, env)
                    self.assertIs(options['privileged'], True)
                    if '--bundle' in argv:
                        self.assertEqual(argv[:2], ['bash', str(installer)])
                        self.assertEqual(argv[argv.index('--bundle') + 1], str(bundle))
                        installed = Path(env['YARD_RUNTIME_ROOT']) / 'current/bin/yard-engine'
                        installed.parent.mkdir(parents=True)
                        installed.write_bytes(b'candidate' if same_engine else b'other')
                    elif '--check' in argv:
                        log.write('{"outcome":{"status":"ready"}}\n')
                    return 0
                with patch.object(fixture.subprocess, 'check_output', return_value='yard 0.1.1\n') as version, \
                        patch.object(fixture, 'run_probe', side_effect=native):
                    if same_engine:
                        fixture.prepare_release(state, engine, env)
                    else:
                        with self.assertRaisesRegex(RuntimeError, 'differs from the candidate'):
                            fixture.prepare_release(state, engine, env)
                self.assertEqual(version.call_args.args[0], [str(release / 'runtime/bin/yard'), 'version'])
                self.assertEqual(len(commands), 4 if same_engine else 1)
                if same_engine:
                    launcher = str(state / 'data/runtime/current/bin/yard')
                    self.assertEqual(commands[-2:], [[launcher, 'migrate', '--yes'],
                                                    [launcher, 'migrate', '--check', '--json']])

    def test_release_engine_must_sit_in_a_staged_runtime(self):
        with tempfile.TemporaryDirectory(prefix='veranda-release-', dir='/tmp') as temporary:
            root = Path(temporary)
            bare = root / 'yard'
            bare.touch()
            with self.assertRaisesRegex(RuntimeError, 'extracted release runtime'):
                fixture.runtime_root(bare)
            (root / 'other/bin').mkdir(parents=True)
            (root / 'other/scripts').mkdir()
            (root / 'other/bin/yard').touch()
            (root / 'other/bin/yard-engine').touch()
            self.assertEqual(fixture.runtime_root(root / 'other/bin/yard-engine'), root / 'other')
            with self.assertRaisesRegex(RuntimeError, 'not staged'):
                fixture.release_assets(root / 'other/bin/yard-engine')

    def test_only_documented_singleton_vm1_reaches_artifact_validation(self):
        class ReachedArtifactValidation(Exception):
            pass
        base = {'SUBYARD_E2E_VM': '1', 'SUBYARD_E2E_VM_COUNT': '1',
                'SUBYARD_E2E_PURPOSE': 'veranda-memory-research',
                'SUBYARD_E2E_RUN_ID': '1234abcd', 'SUBYARD_E2E_SLOT': 'slot-001',
                'SUBYARD_E2E_CPU_PER_VM': '4', 'SUBYARD_E2E_MEMORY_PER_VM': '4GiB',
                'SUBYARD_E2E_DISK_PER_VM': '20GiB', 'SUBYARD_E2E_BASE_FINGERPRINT': 'a' * 64}
        for kind in ('subyard-pair', 'android-test'):
            for changes, valid in (({}, True), ({'SUBYARD_E2E_VM_COUNT': '2'}, False),
                                   ({'SUBYARD_E2E_VM_COUNT': None}, False),
                                   ({'SUBYARD_E2E_VM': '2'}, False),
                                   ({'SUBYARD_E2E_CPU_PER_VM': None}, False),
                                   ({'SUBYARD_E2E_MEMORY_PER_VM': 'private-sentinel'}, False),
                                   ({'SUBYARD_E2E_PURPOSE': 'other'}, False)):
                env = dict(base, SUBYARD_E2E_TYPE=kind)
                env.update(changes)
                env = {key: value for key, value in env.items() if value is not None}
                with self.subTest(kind=kind, changes=changes), patch.dict(os.environ, env, clear=True), \
                        patch.object(memory.os, 'getuid', return_value=1000), \
                        patch.object(sys, 'argv', ['memory', 'fixed.deb', 'fixed-engine']), \
                        patch.object(memory.Path, 'lstat', side_effect=ReachedArtifactValidation) as artifact, \
                        patch.object(memory.subprocess, 'run') as native, \
                        patch.object(memory.subprocess, 'Popen') as child:
                    with self.assertRaises(ReachedArtifactValidation if valid else ValueError):
                        memory.main()
                    self.assertEqual(artifact.call_count, 1 if valid else 0)
                    native.assert_not_called()
                    child.assert_not_called()

    @staticmethod
    def staged_engine(root):
        # The layout dev/fetch-engines.py --release stages; nothing here is executed.
        runtime = root / 'release/runtime'
        for directory in (root / 'release', runtime, runtime / 'bin', runtime / 'scripts'):
            fixture.probe.private_dir(directory)
        fixture.probe.private_file(runtime / 'bin/yard', 'not executed')
        fixture.probe.private_file(runtime / 'bin/yard-engine', 'not executed')
        return runtime / 'bin/yard-engine'

    def test_platform_names_with_underscore_suffix_keep_one_owned_lifecycle(self):
        for suffix in ('1_nd72r3', 'trailing_', '________'):
            for fail_body in (False, True):
                with self.subTest(suffix=suffix, fail_body=fail_body), \
                        tempfile.TemporaryDirectory(prefix='veranda-platform-name-', dir='/tmp') as temporary:
                    root = Path(temporary)
                    root.chmod(0o700)
                    home, state = root / 'home', root / ('veranda-wayland-' + suffix)
                    for directory in (home, home / '.cache', state):
                        directory.mkdir(mode=0o700)
                        directory.chmod(0o700)
                    platform = home / '.cache/subyard-e2e-platform'
                    commands, events, pending_markers = [], [], []
                    engine = self.staged_engine(root)
                    original = subprocess.CalledProcessError(17, ['fixed-body'])
                    def host_command(argv, **options):
                        # Simulate only owned install/marker operations; never invoke sudo.
                        self.assertEqual(argv[:2], ['sudo', '-n'])
                        if argv[2:4] == ['install', '-d']:
                            self.assertEqual(Path(argv[-1]), platform)
                            platform.mkdir(mode=0o711)
                            platform.chmod(0o711)
                        elif argv[2] == 'install':
                            self.assertEqual(argv[-4:-2], ['-m', '0600'])
                            pending_markers.append(Path(argv[-1]).name)
                            fixture.probe.private_file(Path(argv[-1]), Path(argv[-2]).read_text())
                        else:
                            self.assertEqual(argv[2:4], ['mv', '-fT'])
                            Path(argv[-2]).replace(argv[-1])
                        return SimpleNamespace(returncode=0)
                    def product(argv, env, log, **options):
                        self.assertEqual(argv[0], str(engine))
                        self.assertEqual(argv[1], '-Y')
                        self.assertEqual(argv[-1], '--yes')
                        self.assertIs(options['privileged'], True)
                        # The actual generated argv must satisfy the reported Incus boundary.
                        self.assertRegex('subyard-' + argv[2], r'^[A-Za-z0-9][A-Za-z0-9-]*[A-Za-z0-9]$')
                        commands.append(argv)
                        if argv[3] == 'init':
                            (platform / 'incus').mkdir(mode=0o700)
                            (platform / 'incus').chmod(0o700)
                        return 0
                    with patch.object(fixture.pwd, 'getpwuid', return_value=SimpleNamespace(pw_dir=str(home))), \
                            patch.object(fixture.subprocess, 'run', side_effect=host_command), \
                            patch.object(fixture, 'run_probe', side_effect=product), \
                            patch.object(fixture, 'product_stop_check'), \
                            patch.object(fixture, 'prepare_release') as release, \
                            patch.object(fixture.probe, 'isolated_defaults'):
                        if fail_body:
                            with self.assertRaises(subprocess.CalledProcessError) as caught:
                                with fixture.prepared_platform(state, engine, lambda *event: events.append(event)):
                                    raise original
                            self.assertIs(caught.exception, original)
                        else:
                            with fixture.prepared_platform(state, engine, lambda *event: events.append(event)):
                                pass
                    release.assert_called_once()
                    self.assertEqual(release.call_args.args[2]['SUBYARD_CONFIG_HOME'], str(state / 'prepare-config'))
                    self.assertEqual(release.call_args.args[2]['SUBYARD_HOME'], str(state / 'prepare-data'))
                    self.assertEqual([argv[3:-1] for argv in commands],
                                     [['init'], ['teardown']])
                    names = {argv[2] for argv in commands}
                    self.assertEqual(len(names), 1)
                    self.assertEqual([path.name for path in (state / 'prepare-config/yards').iterdir()], list(names))
                    self.assertEqual(pending_markers, ['.subyard-e2e-platform-marker.' + next(iter(names))])
                    self.assertEqual((platform / '.subyard-e2e-platform-marker').read_text(),
                                     'subyard-e2e-platform-v1\n')
                    self.assertEqual(events, [('start', 'platform', None, 'started'), ('end', 'platform', 0, 'passed')])

    def test_platform_key_units_are_private_per_state_through_release_and_cleanup(self):
        with tempfile.TemporaryDirectory(prefix='veranda-platform-units-', dir='/tmp') as temporary:
            root = Path(temporary)
            root.chmod(0o700)
            home = root / 'home'
            states = [root / ('veranda-wayland-' + name) for name in ('first', 'second')]
            for directory in (home, home / '.cache', *states):
                fixture.probe.private_dir(directory)
            shared = home / '.config/systemd/user'
            shared.mkdir(parents=True, mode=0o700)
            shared.chmod(0o700)
            canary = shared / 'subyard-keys-sync.service'
            fixture.probe.private_file(canary, 'unrelated fixture unit\n')
            for state in states:
                fixture.probe.private_file(state / 'canary', state.name)
            platform = home / '.cache/subyard-e2e-platform'
            engine = self.staged_engine(root)
            releases, commands = [], []
            original = subprocess.CalledProcessError(17, ['fixed-body'])

            def host_command(argv, **options):
                self.assertEqual(argv[:2], ['sudo', '-n'])
                if argv[2:4] == ['install', '-d']:
                    self.assertEqual(Path(argv[-1]), platform)
                    platform.mkdir(mode=0o711, exist_ok=True)
                    platform.chmod(0o711)
                elif argv[2] == 'install':
                    self.assertEqual(argv[-4:-2], ['-m', '0600'])
                    fixture.probe.private_file(Path(argv[-1]), Path(argv[-2]).read_text())
                else:
                    self.assertEqual(argv[2:4], ['mv', '-fT'])
                    Path(argv[-2]).replace(argv[-1])
                return SimpleNamespace(returncode=0)

            def release(state, candidate, env):
                self.assertEqual(candidate, engine)
                releases.append((state, dict(env)))

            def product(argv, env, log, **options):
                self.assertEqual(argv[0], str(engine))
                self.assertIs(options['privileged'], True)
                commands.append((argv, dict(env)))
                if argv[3] == 'init':
                    (platform / 'incus').mkdir(mode=0o700, exist_ok=True)
                return 0

            with patch.object(fixture.pwd, 'getpwuid', return_value=SimpleNamespace(pw_dir=str(home))), \
                    patch.object(fixture.subprocess, 'run', side_effect=host_command), \
                    patch.object(fixture, 'run_probe', side_effect=product), \
                    patch.object(fixture, 'product_stop_check'), \
                    patch.object(fixture, 'prepare_release', side_effect=release), \
                    patch.object(fixture.probe, 'isolated_defaults'):
                for index, state in enumerate(states):
                    try:
                        with fixture.prepared_platform(state, engine):
                            if index == 1:
                                raise original
                    except subprocess.CalledProcessError as caught:
                        self.assertEqual(index, 1)
                        self.assertIs(caught, original)
            self.assertEqual([state for state, _ in releases], states)
            roots = [Path(env.get('SUBYARD_KEYS_SYSTEMD_DIR', str(shared))) for _, env in releases]
            self.assertNotEqual(roots[0], roots[1], 'two private states share the operator key-unit directory')
            for index, (state, env) in enumerate(releases):
                unit_root = roots[index]
                self.assertEqual(unit_root.parent, state)
                self.assertFalse(unit_root.is_symlink())
                self.assertTrue(unit_root.is_dir())
                self.assertEqual(unit_root.stat().st_uid, os.getuid())
                self.assertEqual(unit_root.stat().st_mode & 0o777, 0o700)
                self.assertEqual(env['HOME'], str(home))
                self.assertEqual(env['SUBYARD_REPOSITORY_ROOT'], str(engine.parent.parent))
                self.assertEqual(env['SUBYARD_OPERATOR_HOME'], str(home))
                self.assertEqual(env['STORAGE_PATH'], str(platform / 'incus/incus/storage'))
                self.assertEqual(env['SUBYARD_KEYS_SYSTEMD_SKIP_ENABLE'], '1')
                lifecycle = commands[index * 2:(index + 1) * 2]
                self.assertEqual([argv[3:-1] for argv, _ in lifecycle],
                                 [['init'], ['teardown']])
                self.assertTrue(all(current == env for _, current in lifecycle))
            self.assertEqual(canary.read_text(), 'unrelated fixture unit\n')
            self.assertEqual(canary.stat().st_mode & 0o777, 0o600)
            for state in states:
                self.assertEqual((state / 'canary').read_text(), state.name)

    def test_installer17_survives_end_phase_reporting_failure(self):
        args = SimpleNamespace(active_case='F', active_repeat=1, phase='case-install', child_exit=None)
        original, frames = subprocess.CalledProcessError(17, ['fixed-installer']), []
        def emit(text, **options):
            frame = json.loads(text.split(' ', 1)[1])
            frames.append(frame)
            if frame['state'] == 'end':
                raise BrokenPipeError('closed evidence stream')
        with patch.object(memory, 'print', side_effect=emit, create=True), \
                patch.object(memory.time, 'monotonic', side_effect=[10, 11]), \
                contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(subprocess.CalledProcessError) as caught:
                with memory.case_phase(args, 'install'):
                    raise original
        self.assertIs(caught.exception, original)
        self.assertEqual(frames, [{'schema_version': 1, 'case': 'F', 'repeat': 1, 'stage': 'install',
                                  'state': 'start', 'duration_seconds': 0, 'exit_code': None, 'status': 'started'},
                                 {'schema_version': 1, 'case': 'F', 'repeat': 1, 'stage': 'install',
                                  'state': 'end', 'duration_seconds': 1, 'exit_code': 17, 'status': 'failed'}])
        self.assertEqual((args.phase, args.child_exit), ('case-install', None))

    def test_successful_native_body_cannot_hide_failed_phase_reporting(self):
        args = SimpleNamespace(active_case='M', active_repeat=2, phase='case-probe', child_exit=None)
        original, calls = BrokenPipeError('closed evidence stream'), []
        def emit(text, **options):
            if json.loads(text.split(' ', 1)[1])['state'] == 'end':
                raise original
        with patch.object(memory, 'print', side_effect=emit, create=True):
            with self.assertRaises(BrokenPipeError) as caught:
                with memory.case_phase(args, 'probe'):
                    calls.append('native completed')
                    args.child_exit = 0
        self.assertIs(caught.exception, original)
        self.assertEqual(calls, ['native completed'])
        self.assertEqual((args.phase, args.child_exit), ('case-probe', 0))

    def test_failed_probe_keeps_actual_child_exit_separate_from_cleanup_failure(self):
        for child_exit in (17, 0):
            with self.subTest(child_exit=child_exit):
                args = SimpleNamespace(active_case='N', active_repeat=3, phase='cgroup-cleanup', child_exit=child_exit)
                original, capture = subprocess.CalledProcessError(124, ['fixed-cleanup']), io.StringIO()
                with contextlib.redirect_stdout(capture):
                    with self.assertRaises(subprocess.CalledProcessError) as caught:
                        with memory.case_phase(args, 'probe'):
                            raise original
                frame = json.loads(capture.getvalue().splitlines()[-1].split(' ', 1)[1])
                self.assertIs(caught.exception, original)
                self.assertEqual((frame['status'], frame['exit_code']), ('failed', child_exit))
                self.assertEqual((args.phase, args.child_exit), ('cgroup-cleanup', child_exit))

    def test_guard_and_unavailable_probe_exit_remain_null(self):
        for stage, child_exit in (('verification', 0), ('probe', None)):
            with self.subTest(stage=stage):
                args = SimpleNamespace(active_case='A', active_repeat=1, phase='case-metrics', child_exit=child_exit)
                original, capture = ValueError('guard failed'), io.StringIO()
                with contextlib.redirect_stdout(capture):
                    with self.assertRaises(ValueError) as caught:
                        with memory.case_phase(args, stage):
                            raise original
                frame = json.loads(capture.getvalue().splitlines()[-1].split(' ', 1)[1])
                self.assertIs(caught.exception, original)
                self.assertEqual((frame['status'], frame['exit_code']), ('failed', None))

    def test_legacy_comparison_cases_keep_successful_timing_frames(self):
        for case in ('A', 'D-image', 'C-on-A'):
            with self.subTest(case=case):
                args = SimpleNamespace(active_case=case, active_repeat=1, phase='case-install', child_exit=None)
                capture = io.StringIO()
                with contextlib.redirect_stdout(capture):
                    with memory.case_phase(args, 'install'):
                        pass
                frames = [json.loads(line.split(' ', 1)[1]) for line in capture.getvalue().splitlines()]
                self.assertEqual([frame['state'] for frame in frames], ['start', 'end'])
                self.assertEqual([(frame['case'], frame['stage']) for frame in frames], [(case, 'install')] * 2)
                self.assertEqual((frames[-1]['status'], frames[-1]['exit_code']), ('passed', 0))
                self.assertGreaterEqual(frames[-1]['duration_seconds'], 0)

    def test_same_deb_content_skips_all_repeated_installs(self):
        with tempfile.TemporaryDirectory(prefix='veranda-install-', dir='/tmp') as directory:
            Path(directory).chmod(0o700)
            a, alias = Path(directory) / 'a.deb', Path(directory) / 'alias.deb'
            for path in (a, alias):
                path.write_bytes(b'candidate A')
                path.chmod(0o600)
            original_read = Path.read_bytes
            executable = b'installed executable A'
            binary_sha = hashlib.sha256(executable).hexdigest()
            cache = hashlib.sha256(a.read_bytes()).hexdigest()
            def read(path):
                return executable if path == Path('/usr/bin/subyard-veranda') else original_read(path)
            with patch.object(memory.Path, 'read_bytes', read), \
                    patch.object(memory, 'installed_binary', return_value=binary_sha) as payload, \
                    patch.object(memory.subprocess, 'run') as installer:
                for index in range(9):
                    cache, actual = memory.install_candidate(a if index % 2 else alias, cache, io.StringIO())
                    self.assertEqual(actual, binary_sha)
                installer.assert_not_called()
                self.assertEqual(payload.call_count, 9)
            self.assertEqual(cache, hashlib.sha256(b'candidate A').hexdigest())

    def test_changed_deb_and_reversal_each_reinstall_once(self):
        with tempfile.TemporaryDirectory(prefix='veranda-install-', dir='/tmp') as directory:
            Path(directory).chmod(0o700)
            a, b = Path(directory) / 'a.deb', Path(directory) / 'b.deb'
            for path, content in ((a, b'candidate A'), (b, b'candidate B')):
                path.write_bytes(content)
                path.chmod(0o600)
            original_read, installed = Path.read_bytes, [b'executable A']
            expected = {a: b'executable A', b: b'executable B'}
            def read(path):
                return installed[0] if path == Path('/usr/bin/subyard-veranda') else original_read(path)
            def payload(path):
                return hashlib.sha256(expected[path]).hexdigest()
            def install(argv, **options):
                installed[0] = expected[Path(argv[-1])]
            log, cache = io.StringIO(), hashlib.sha256(a.read_bytes()).hexdigest()
            with patch.object(memory.Path, 'read_bytes', read), \
                    patch.object(memory, 'installed_binary', side_effect=payload), \
                    patch.object(memory.subprocess, 'run', side_effect=install) as installer:
                for path in (a, b, b, a, a):
                    cache, binary_sha = memory.install_candidate(path, cache, log)
                    self.assertEqual(cache, hashlib.sha256(original_read(path)).hexdigest())
                    self.assertEqual(binary_sha, payload(path))
                self.assertEqual([call.args[0][-1] for call in installer.call_args_list], [str(b), str(a)])
                for call in installer.call_args_list:
                    self.assertEqual(call.args[0][:-1], ['sudo', '-n', 'env', 'DEBIAN_FRONTEND=noninteractive',
                                                       'apt-get', 'install', '--reinstall', '-y', '--no-install-recommends'])
                    self.assertEqual(call.kwargs, {'stdout': log, 'stderr': subprocess.STDOUT, 'check': True, 'timeout': 180})

    def test_failed_installer_preserves_native17_and_cached_identity(self):
        original = subprocess.CalledProcessError(17, ['fixed-installer'])
        cache = ('a' * 64, 'b' * 64)
        with patch.object(memory.Path, 'read_bytes', return_value=b'changed candidate'), \
                patch.object(memory, 'installed_binary', return_value='c' * 64), \
                patch.object(memory.subprocess, 'run', side_effect=original):
            with self.assertRaises(subprocess.CalledProcessError) as caught:
                cache = memory.install_candidate(Path('changed.deb'), cache[0], io.StringIO())
        self.assertIs(caught.exception, original)
        self.assertEqual(caught.exception.returncode, 17)
        self.assertEqual(cache, ('a' * 64, 'b' * 64))

    def test_payload_executable_mismatch_cannot_advance_cache(self):
        content = b'candidate A'
        cache = (hashlib.sha256(content).hexdigest(), 'b' * 64)
        with patch.object(memory.Path, 'read_bytes', return_value=content), \
                patch.object(memory, 'installed_binary', return_value='c' * 64), \
                patch.object(memory.subprocess, 'run') as installer:
            with self.assertRaises(ValueError):
                cache = memory.install_candidate(Path('candidate.deb'), cache[0], io.StringIO())
            installer.assert_not_called()
        self.assertEqual(cache, (hashlib.sha256(content).hexdigest(), 'b' * 64))

    def test_fixture_watchdog_preserves_original_identity_deletion_script(self):
        calls = []
        with patch.object(fixture.subprocess, 'run', side_effect=lambda argv, **options: calls.append((argv, options))):
            fixture.cleanup_state(Path('/var/tmp/veranda-wayland-owned'), (1001, 2, 3))
        argv, options = calls[0]
        self.assertEqual(argv[:6], ['sudo', '-n', 'timeout', '--signal=TERM', '--kill-after=2s', '10s'])
        self.assertEqual(argv[6:8], [sys.executable, '-c'])
        self.assertEqual(hashlib.sha256(argv[8].encode()).hexdigest(),
                         '93182e864656a69a11da6a3f198551d8f83b2a23d780708c24743eb500068d59')
        self.assertEqual(argv[9:], ['/var/tmp/veranda-wayland-owned', '1001', '2', '3'])
        self.assertEqual(options['timeout'], 15)
        self.assertIs(options['check'], True)
        for name in ('stdin', 'stdout', 'stderr'):
            self.assertEqual(options[name], subprocess.DEVNULL)

    def test_original_body_error_survives_cleanup_failure(self):
        original = ValueError('native failure')
        events = []
        def fail():
            raise subprocess.CalledProcessError(124, ['fixed-cleanup'])
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(ValueError) as caught:
                with fixture.cleanup_on_exit(fail, 'fixture', lambda *event: events.append(event)):
                    raise original
        self.assertIs(caught.exception, original)
        self.assertEqual(events, [('start', 'fixture', None, 'started'), ('end', 'fixture', 124, 'failed')])

    def test_failed_reporting_still_cleans_and_preserves_action_error(self):
        calls = []
        def observer(*_):
            raise BrokenPipeError()
        with self.assertRaises(BrokenPipeError):
            with fixture.cleanup_on_exit(lambda: calls.append('cleaned'), 'fixture', observer):
                pass
        self.assertEqual(calls, ['cleaned'])
        original = subprocess.CalledProcessError(17, ['fixed-cleanup'])
        def fail():
            raise original
        with self.assertRaises(subprocess.CalledProcessError) as caught:
            with fixture.cleanup_on_exit(fail, 'fixture', observer):
                pass
        self.assertIs(caught.exception, original)

    def test_faulting_stderr_cannot_replace_original_body_error(self):
        class FaultingStderr(io.StringIO):
            def write(self, _):
                raise BrokenPipeError('diagnostic destination closed')
        original = ValueError('native failure')
        calls = []
        def fail():
            calls.append('cleanup-attempted')
            raise subprocess.CalledProcessError(124, ['fixed-cleanup'])
        with contextlib.redirect_stderr(FaultingStderr()):
            with self.assertRaises(ValueError) as caught:
                with fixture.cleanup_on_exit(fail, 'fixture'):
                    raise original
        self.assertIs(caught.exception, original)
        self.assertEqual(calls, ['cleanup-attempted'])

    def run_main(self, fixture_failure=False, native_failure=False):
        with tempfile.TemporaryDirectory(prefix='veranda-memory-evidence-', dir='/tmp') as directory:
            state = Path(directory)
            state.chmod(0o700)
            deb, engine = state / 'candidate.deb', state / 'engine'
            for path in (deb, engine):
                fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                os.fchmod(fd, 0o600)
                os.close(fd)
            setup = {'screen': {'width': 1920, 'height': 1080, 'refresh_millihertz': 60000, 'scale': 1}}
            case = {'case': 'A', 'repeat': 1, 'deb_sha256': 'a' * 64,
                    'installed_binary_sha256': 'b' * 64, 'allocation_mode': None,
                    'metrics': {'inputs': {'binary_sha256': 'b' * 64, 'engine_sha256': 'c' * 64}}}
            commands, order = [], []
            def command(argv, **options):
                commands.append((argv, options))
                if argv[0] == 'dpkg-query':
                    return SimpleNamespace(returncode=1)
                return SimpleNamespace(returncode=0)
            def output(argv):
                return 'Package: subyard-veranda\nVersion: 0.1.1\nArchitecture: amd64' if argv[0] == 'dpkg-deb' else 'engine 0.1.1'
            def cleanup_state(*_):
                order.append('fixture')
                if fixture_failure:
                    raise subprocess.CalledProcessError(124, ['fixed-fixture'])
            @contextlib.contextmanager
            def platform(state, engine, observer):
                with fixture.cleanup_on_exit(lambda: order.append('platform'), 'platform', observer):
                    yield
            def measure(state, args, cleanup):
                with fixture.cleanup_on_exit(lambda: cleanup.update(compositor='passed'), 'compositor', args.cleanup_observer):
                    with fixture.cleanup_on_exit(lambda: cleanup.update(cgroup='passed'), 'app cgroup', args.cleanup_observer):
                        args.child_exit = 0
                    memory.record_case(args, case, setup)
                    if native_failure:
                        args.child_exit = 9
                        raise ValueError('later native probe failure')
                return setup
            environment = {'SUBYARD_E2E_VM': '1', 'SUBYARD_E2E_TYPE': 'android-test',
                           'SUBYARD_E2E_VM_COUNT': '1', 'SUBYARD_E2E_CPU_PER_VM': '4',
                           'SUBYARD_E2E_MEMORY_PER_VM': '8GiB', 'SUBYARD_E2E_DISK_PER_VM': '40GiB',
                           'SUBYARD_E2E_BASE_FINGERPRINT': 'a' * 64,
                           'SUBYARD_E2E_PURPOSE': 'veranda-memory-research',
                           'SUBYARD_E2E_RUN_ID': '1234abcd', 'SUBYARD_E2E_SLOT': 'slot-001'}
            capture = io.StringIO()
            with patch.dict(os.environ, environment), patch.object(sys, 'argv', ['memory', str(deb), str(engine)]), \
                    patch.object(memory.os, 'getuid', return_value=1001), \
                    patch.object(memory.subprocess, 'run', side_effect=command), \
                    patch.object(memory.probe, 'command_output', side_effect=output), \
                    patch.object(memory.probe, 'resource_witness', return_value={'schema_version': 1}), \
                    patch.object(memory, 'group_command'), patch.object(memory, 'measure', side_effect=measure), \
                    patch.object(fixture, 'create_state', return_value=(state, (1001, 2, 3))), \
                    patch.object(fixture, 'cleanup_state', side_effect=cleanup_state), \
                    patch.object(fixture, 'prepared_platform', platform), \
                    contextlib.redirect_stdout(capture), contextlib.redirect_stderr(io.StringIO()):
                rc = memory.main()
            frames = [(line.split(' ', 1)[0], json.loads(line.split(' ', 1)[1])) for line in capture.getvalue().splitlines()]
            case_index = next(i for i, item in enumerate(frames) if item[0] == 'VERANDA_MEMORY_CASE')
            fixture_start = next(i for i, (prefix, value) in enumerate(frames)
                                 if prefix == 'VERANDA_MEMORY_CLEANUP' and value['label'] == 'fixture' and value['phase'] == 'start')
            self.assertLess(case_index, fixture_start)
            self.assertEqual(frames[case_index][1], {'schema_version': 1, 'case': case, 'setup': setup})
            self.assertEqual(frames[-1][0], 'VERANDA_MEMORY_RESULT')
            receipt = frames[-1][1]
            self.assertEqual(receipt['cases'], [case])
            events = receipt['cleanup_events']
            self.assertEqual({event['label'] for event in events}, {'cgroup', 'compositor', 'platform', 'package', 'fixture'})
            for label in {'cgroup', 'compositor', 'platform', 'package', 'fixture'}:
                self.assertEqual([event['phase'] for event in events if event['label'] == label], ['start', 'end'])
            self.assertEqual(order, ['platform', 'fixture'])
            package = next((argv, options) for argv, options in commands if 'remove' in argv)
            self.assertEqual(package[0], ['sudo', '-n', 'timeout', '--signal=TERM', '--kill-after=2s', '60s',
                                          'apt-get', 'remove', '-y', 'subyard-veranda'])
            self.assertEqual(package[1]['timeout'], 65)
            self.assertIs(package[1]['check'], True)
            return rc, receipt

    def test_case_survives_fixture_failure_without_false_measured_result(self):
        rc, receipt = self.run_main(fixture_failure=True)
        self.assertEqual(rc, 1)
        self.assertEqual(receipt['result'], 'failed')
        self.assertEqual(receipt['cleanup']['fixture'], 'failed')
        self.assertEqual(receipt['phase'], 'fixture-cleanup')
        self.assertEqual(receipt['cleanup_events'][-1],
                         {'phase': 'end', 'label': 'fixture', 'exit_code': 124, 'status': 'failed'})

    def test_original_native_failure_survives_later_failed_fixture(self):
        rc, receipt = self.run_main(fixture_failure=True, native_failure=True)
        self.assertEqual(rc, 1)
        self.assertEqual(receipt['child_exit'], 9)
        self.assertEqual(receipt['cleanup']['fixture'], 'failed')
        self.assertEqual(receipt['result'], 'failed')

    def test_measured_result_only_after_complete_owned_cleanup(self):
        rc, receipt = self.run_main()
        self.assertEqual(rc, 0)
        self.assertEqual(receipt['result'], 'measured')
        self.assertEqual(receipt['phase'], 'complete')
        self.assertTrue(all(value == 'passed' for value in receipt['cleanup'].values()))


if __name__ == '__main__':
    unittest.main()
