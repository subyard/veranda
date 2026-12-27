"""Collects the latencies that a build with the `measurement` feature writes when it ends."""
import json
import math
import os
from pathlib import Path
import stat

OUTPUT_ENV = 'SUBYARD_VERANDA_TRACE'
LIMIT = 1024 * 1024
KINDS = ('selection', 'local_request', 'owner_event', 'reconnect')
RENDERERS = ('cairo', 'gl', 'vulkan', 'other')
DISPLAYS = ('x11', 'wayland', 'other')


def summary(data):
    """The checked report of one run, per kind. Refuses everything except the known numbers and words."""
    def once(pairs):
        value = dict(pairs)
        assert len(value) == len(pairs)
        return value

    def number(value):
        assert type(value) is int and 0 <= value < 1 << 64
        return value
    report = json.loads(data.decode('utf-8'), object_pairs_hook=once)
    assert type(report) is dict
    assert set(report) == {'schema_version', 'exit_success', 'renderer', 'display', 'latencies', 'unknown'}
    assert number(report['schema_version']) == 1 and report['exit_success'] is True
    assert report['renderer'] in RENDERERS and report['display'] in DISPLAYS
    assert type(report['latencies']) is list and report['latencies'], 'nothing was measured'
    assert type(report['unknown']) is dict and set(report['unknown']) == set(KINDS)
    samples = {kind: [] for kind in KINDS}
    for row in report['latencies']:
        assert type(row) is dict and set(row) == {'kind', 'micros'} and row['kind'] in KINDS
        samples[row['kind']].append(number(row['micros']))
    kinds = {}
    for kind, values in samples.items():
        values.sort()
        kinds[kind] = {'measured': len(values), 'unknown': number(report['unknown'][kind]),
                       'p95_micros': values[math.ceil(.95 * len(values)) - 1] if values else None,
                       'max_micros': values[-1] if values else None}
    return {'renderer': report['renderer'], 'display': report['display'], 'kinds': kinds}


def private(path, limit):
    """Reads one file that only this user can have written."""
    parent = path.parent.lstat()
    assert stat.S_ISDIR(parent.st_mode) and parent.st_uid == os.getuid() and stat.S_IMODE(parent.st_mode) == 0o700
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as source:
        info = os.fstat(source.fileno())
        assert stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and info.st_nlink == 1
        assert stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= limit
        return source.read(limit)


class Latencies:
    """One new report for each run of the application."""
    def __init__(self, state):
        self.directory = Path(state) / 'latencies'
        self.directory.mkdir(mode=0o700)
        self.directory.chmod(0o700)

    def app_env(self, env, scenario):
        path = self.directory / (scenario + '.json')
        assert not path.exists() and not path.is_symlink()
        return dict(env, **{OUTPUT_ENV: str(path)})

    def collect(self, scenario, app, app_log):
        """Call it after the application has ended by itself."""
        if app.returncode != 0:
            return {'status': 'UNKNOWN', 'reason': 'not_successfully_closed'}
        try:
            if b'Veranda trace: UNKNOWN' in private(app_log, 2 * 1024 * 1024).splitlines():
                return {'status': 'UNKNOWN', 'reason': 'not_written'}
            data = private(self.directory / (scenario + '.json'), LIMIT)
        except (OSError, AssertionError):
            return {'status': 'UNKNOWN', 'reason': 'missing_or_unsafe'}
        try:
            return dict(status='passed', **summary(data))
        except (AssertionError, ValueError, TypeError, RecursionError):
            return {'status': 'UNKNOWN', 'reason': 'malformed_or_empty'}
