#!/usr/bin/env python3
"""Actual GTK accessibility readiness and natural close inside the package VM fixture."""
import ctypes
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time


HOST = 'This computer'
# The states of this computer that need the user, from desktop/src/status.rs, and the titles of
# the page that must then explain them, from reason() in desktop/src/failure.rs. The page of a
# computer without Subyard offers to connect a server, next to the button below the navigator.
FINAL = {'Can\u2019t be reached': {'Subyard is not on this computer': 2,
                              'The yards on this computer could not be read': 1,
                              'Subyard on this computer does not answer': 1,
                              'Can\u2019t reach this computer': 1},
         'Needs an update': {'Veranda and the Subyard on this computer do not fit together': 1}}


def gtk_ready(items, atspi, *, configured=False, deadline=None, diagnostics=None):
    """A controllable accessibility boundary, never a paint timestamp."""
    visible = []
    for node in items:
        if deadline is not None and time.monotonic() >= deadline:
            raise TimeoutError('gtk_readiness_timeout')
        states = node.get_state_set()
        if states.contains(atspi.StateType.SHOWING):
            role = node.get_role()
            visible.append((role, node.get_name(),
                            states.contains(atspi.StateType.SENSITIVE), states.contains(atspi.StateType.SELECTED),
                            states.contains(atspi.StateType.ENABLED),
                            node.get_description() if role == atspi.Role.LIST_ITEM else None))
    buttons = [name for role, name, sensitive, *_ in visible
               if role == atspi.Role.PUSH_BUTTON and sensitive]
    # GTK4 emits SENSITIVE for non-disabled widgets, independently of raw ENABLED.
    raw_enabled = [name for role, name, _, _, enabled, _ in visible if role == atspi.Role.PUSH_BUTTON and enabled]
    # A row of the navigator tells its state in its description.
    rows = [(name, state, selected) for role, name, _, selected, _, state in visible
            if role == atspi.Role.LIST_ITEM and (name == HOST or (name or '').startswith(HOST + ' / '))]
    hosts = [state for name, state, _ in rows if name == HOST]
    # GTK 4.14 tells assistive tools that a group is a panel, later GTK that it is a grouping.
    pages = [name for role, name, *_ in visible if role in (atspi.Role.PANEL, atspi.Role.GROUPING)]
    said = [name or '' for role, name, *_ in visible if role == atspi.Role.LABEL]
    projects = [name for role, name, *_ in visible
                if role == atspi.Role.LIST_ITEM and name == 'Projects: 10 in this yard']
    if diagnostics is not None:
        diagnostics['last_readiness'] = {'complete': True, 'tree_nodes': len(items), 'visible_nodes': len(visible),
            'enabled_refresh': raw_enabled.count('Refresh'), 'enabled_connect': raw_enabled.count('Connect a server'),
            'sensitive_refresh': buttons.count('Refresh'), 'sensitive_connect': buttons.count('Connect a server'),
            'connected_hosts': hosts.count('Connected'), 'final_hosts': sum(state in FINAL for state in hosts),
            'default_summaries': len(projects)}
    if buttons.count('Refresh') != 1 or len(hosts) != 1:
        return None
    if configured:
        expected = {HOST + ' / default', *(HOST + ' / fleet-' + str(index).zfill(2) for index in range(1, 20))}
        yards = {name: state for name, state, _ in rows if name != HOST}
        if (hosts == ['Connected'] and pages.count('default') == 1 and len(projects) == 1
                and len(rows) == 21 and set(yards) == expected and yards[HOST + ' / default'] == 'Not created'
                and [name for name, _, selected in rows if selected] == [HOST + ' / default']):
            return {'kind': 'gtk-controllable-configured-overview', 'visible_yards': 20,
                    'default_project_summary': 10, 'project_name_widgets_verified': False}
        return None  # A healthy configured owner cannot pass via an error screen.
    connects = buttons.count('Connect a server')
    if hosts == ['Connected']:
        return {'kind': 'gtk-controllable-fleet'} if connects == 1 else None
    # The state in the navigator is not enough: the page says what happened.
    titles = [title for title in FINAL.get(hosts[0], ()) if title in said]
    if len(titles) == 1 and connects == FINAL[hosts[0]][titles[0]] and buttons.count('Try again') == 1:
        return {'kind': 'gtk-controllable-actionable-owner-error'}
    return None


class X11:
    """Read-only Xlib queries. X errors (a window that is gone) read as absent; a lost
    connection raises x11_connection_lost instead of letting Xlib exit the process."""
    errors = 0
    handler = None
    io_handler = None

    def __init__(self, display, library=None):
        x = library or ctypes.CDLL('libX11.so.6')
        x.XOpenDisplay.argtypes = [ctypes.c_char_p]; x.XOpenDisplay.restype = ctypes.c_void_p
        x.XDefaultRootWindow.argtypes = [ctypes.c_void_p]; x.XDefaultRootWindow.restype = ctypes.c_ulong
        x.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]; x.XInternAtom.restype = ctypes.c_ulong
        x.XGetSelectionOwner.argtypes = [ctypes.c_void_p, ctypes.c_ulong]; x.XGetSelectionOwner.restype = ctypes.c_ulong
        x.XGetWindowProperty.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_long, ctypes.c_long,
            ctypes.c_int, ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong))]
        x.XGetWindowProperty.restype = ctypes.c_int
        x.XFree.argtypes = [ctypes.c_void_p]; x.XFree.restype = ctypes.c_int
        x.XCloseDisplay.argtypes = [ctypes.c_void_p]; x.XCloseDisplay.restype = ctypes.c_int
        if X11.handler is None:
            # Xlib's error handler is process-wide; one counter serves every connection.
            handler_type = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)
            def on_error(_display, _event):
                X11.errors += 1
                return 0
            X11.handler = handler_type(on_error)  # Xlib keeps only the pointer; keep the callback alive.
            x.XSetErrorHandler.argtypes = [handler_type]; x.XSetErrorHandler.restype = ctypes.c_void_p
            x.XSetErrorHandler(X11.handler)
            io_type = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p)
            X11.io_handler = io_type(lambda _display: 0)  # Report through the exit handler below.
            x.XSetIOErrorHandler.argtypes = [io_type]; x.XSetIOErrorHandler.restype = ctypes.c_void_p
            x.XSetIOErrorHandler(X11.io_handler)
        self.x = x
        self.lost = False
        self.display = x.XOpenDisplay(display.encode('ascii'))
        if not self.display: raise RuntimeError('x11_display_unavailable')
        # libX11 1.7+ returns to the caller when this exit handler returns, instead of exit().
        exit_type = ctypes.CFUNCTYPE(None, ctypes.c_void_p, ctypes.c_void_p)
        def on_io_error(_display, _data):
            self.lost = True
        self._io_exit = exit_type(on_io_error)
        x.XSetIOErrorExitHandler.argtypes = [ctypes.c_void_p, exit_type, ctypes.c_void_p]
        x.XSetIOErrorExitHandler.restype = None
        x.XSetIOErrorExitHandler(self.display, self._io_exit, None)
        self.root = self.connected(x.XDefaultRootWindow(self.display))

    def connected(self, value):
        if self.lost or not self.display: raise RuntimeError('x11_connection_lost')
        return value

    def atom(self, name):
        return self.connected(self.x.XInternAtom(self.connected(self.display), name.encode('ascii'), False))

    def selection_owner(self, name):
        return self.connected(self.x.XGetSelectionOwner(self.display, self.atom(name)))

    def cardinals(self, window, name):
        """A format-32 property as a list, or None when the window or the property is absent."""
        errors = X11.errors
        kind, size, count, rest = ctypes.c_ulong(), ctypes.c_int(), ctypes.c_ulong(), ctypes.c_ulong()
        data = ctypes.POINTER(ctypes.c_ulong)()
        status = self.x.XGetWindowProperty(self.display, window, self.atom(name), 0, 4096, False, 0,
            ctypes.byref(kind), ctypes.byref(size), ctypes.byref(count), ctypes.byref(rest), ctypes.byref(data))
        try:
            self.connected(None)
            if status != 0 or X11.errors != errors or size.value != 32 or not kind.value: return None
            return [data[index] for index in range(count.value)]
        finally:
            if data: self.x.XFree(data)

    def close(self):
        # A lost connection is already unusable; closing it would only report the loss again.
        if self.display and not self.lost: self.x.XCloseDisplay(self.display)
        self.display = None


def window_manager_ready(x):
    """ICCCM WM_S0 is owned and EWMH _NET_SUPPORTING_WM_CHECK names a live window naming itself."""
    if not x.selection_owner('WM_S0'): return False
    check = x.cardinals(x.root, '_NET_SUPPORTING_WM_CHECK')
    return bool(check) and len(check) == 1 and x.cardinals(check[0], '_NET_SUPPORTING_WM_CHECK') == check


def managed_windows(x, pid):
    """Client windows the window manager lists in _NET_CLIENT_LIST for this exact process."""
    return [window for window in x.cardinals(x.root, '_NET_CLIENT_LIST') or ()
            if x.cardinals(window, '_NET_WM_PID') == [pid]]


def active_window(x):
    active = x.cardinals(x.root, '_NET_ACTIVE_WINDOW')
    return active[0] if active and len(active) == 1 else None


def process_progress(pids, proc=Path('/proc')):
    """Work counters of live processes: faults, CPU ticks and storage reads only grow while they work.
    Socket and pipe traffic (rchar) is not counted: an idle peer's chatter is not progress."""
    total = 0
    for pid in pids:
        try:
            fields = proc.joinpath(str(pid), 'stat').read_text().rsplit(')', 1)[1].split()
            total += int(fields[7]) + int(fields[9]) + int(fields[11]) + int(fields[12])  # minflt majflt utime stime
        except (OSError, IndexError, ValueError):
            continue
        try:
            total += sum(int(line.split()[1]) for line in proc.joinpath(str(pid), 'io').read_text().splitlines()
                         if line.startswith('read_bytes:'))
        except (OSError, IndexError, ValueError):
            pass
    return total


def tree_progress(tree, processes):
    """Progress of an owned process tree, always including its unreaped root process.
    The root counts even when it shares the caller's session or process group."""
    tree.sample()
    current = processes()
    pids = {pid for pid, start in tree.known.items() if pid in current and current[pid]['start'] == start}
    if tree.pid in current: pids.add(tree.pid)
    return process_progress(sorted(pids))


def wait_progressing(done, progress, stall, guard, failure, clock=time.monotonic, sleep=time.sleep):
    """Wait for an outcome while the owner keeps working; fail when its work stalls or at the hang guard.
    A cold first start (an image disk not yet read) is slow but progressing; a hang is not."""
    last, changed = progress(), clock()
    while True:
        result = done()
        if result: return result
        now, current = clock(), progress()
        if current != last: last, changed = current, now
        if now - changed >= stall: raise TimeoutError(failure + ': no progress for %g seconds' % stall)
        if now >= guard: raise TimeoutError(failure + ': hang guard reached while progressing')
        sleep(.05)


CLOSING_STATUS = 'Closing connections\u2026'


def close_acknowledged(items, atspi):
    """The window's close-request handler ran: its status label shows that connections are closing."""
    return any(node.get_role() == atspi.Role.LABEL and node.get_name() == CLOSING_STATUS
               and node.get_state_set().contains(atspi.StateType.SHOWING) for node in items)


def request_close(send, acknowledged, deadline, diagnostics=None, clock=time.monotonic, **options):
    """Send the close key, repeated each second, until the app acknowledges it or exits.
    A repeated request is harmless: the app ignores close requests while it is closing."""
    state = {'next': 0.0}
    def done():
        if acknowledged(): return True
        if clock() >= state['next']:
            send()
            state['next'] = clock() + 1
            if diagnostics is not None: diagnostics['close_requests'] = diagnostics.get('close_requests', 0) + 1
        return False
    wait_until(done, deadline, 'x11_close_acknowledgement_timeout', clock=clock, **options)


def wait_until(probe, deadline, failure, alive=None, clock=time.monotonic, sleep=time.sleep, detail=None):
    """Poll an observable condition until it holds; bounded, with a named failure."""
    while True:
        result = probe()
        if result: return result
        if alive is not None and not alive():
            raise RuntimeError(failure + ': owner exited' + (detail() if detail else ''))
        if clock() >= deadline:
            raise TimeoutError(failure + (detail() if detail else ''))
        sleep(.05)


def wait_managed_window(x, pid, deadline, diagnostics=None, **options):
    """Exactly one managed client window of the process; a WM that manages it is in its event loop."""
    def single():
        windows = managed_windows(x, pid)
        if diagnostics is not None: diagnostics['managed_windows'] = len(windows)
        return windows[0] if len(windows) == 1 else None
    return wait_until(single, deadline, 'x11_managed_window_timeout',
                      detail=lambda: ' (managed windows: %s)' % len(managed_windows(x, pid)), **options)


def activate_window(x, window, deadline, request, diagnostics=None, clock=time.monotonic, **options):
    """Request activation, repeated each second, until the WM reports the window as active."""
    state = {'next': 0.0}
    def active():
        if active_window(x) == window: return True
        if clock() >= state['next']:
            request()
            state['next'] = clock() + 1
            if diagnostics is not None: diagnostics['activation_requests'] = diagnostics.get('activation_requests', 0) + 1
        return False
    wait_until(active, deadline, 'x11_window_activation_timeout', clock=clock, **options)


class GtkObserver:
    """Read only: exact process identity and fresh, complete owned trees."""
    def __init__(self, pid, *, executable=None):
        self.pid = pid
        self.process = Path('/proc') / str(pid)
        self.identity = self.current_identity()
        assert self.identity[0] == os.getuid(), 'foreign_gui_uid'
        if executable is not None:
            # Popen can return a moment before /proc names the started program.
            deadline = time.monotonic() + 2
            while self.process.joinpath('exe').resolve() != Path(executable).resolve():
                assert time.monotonic() < deadline, 'unexpected_gui_executable'
                time.sleep(.01)
        import gi
        gi.require_version('Atspi', '2.0')
        from gi.repository import Atspi, Gio, GLib
        self.atspi, self.context, self.api_error = Atspi, GLib.MainContext.default(), GLib.Error
        connection = Gio.DBusConnection.new_for_address_sync(os.environ['DBUS_SESSION_BUS_ADDRESS'],
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        connection.call_sync('org.a11y.Bus', '/org/a11y/bus', 'org.freedesktop.DBus.Properties', 'Set',
            GLib.Variant('(ssv)', ('org.a11y.Status', 'IsEnabled', GLib.Variant('b', True))),
            None, Gio.DBusCallFlags.NONE, 5000, None)
        Atspi.set_timeout(250, 500)
        Atspi.init()
        spec = importlib.util.spec_from_file_location('veranda_owned_tree', Path(__file__).resolve().parents[2] / 'desktop/wayland-input.py')
        self.driver = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.driver)
        self.diagnostics = {'incomplete_tree_retries': 0, 'observation_seconds': 0, 'observations': 0}

    def current_identity(self):
        fields = self.process.joinpath('stat').read_text().rsplit(')', 1)[1].split()
        assert fields[0] not in ('Z', 'X'), 'owned_gui_terminated'
        executable = self.process.joinpath('exe').stat()
        return self.process.stat().st_uid, int(fields[19]), executable.st_dev, executable.st_ino

    def owned(self):
        assert self.current_identity() == self.identity, 'owned_gui_identity_changed'

    def read(self, deadline):
        def walk(until):
            self.owned()
            for _ in range(64):
                if not self.context.pending(): break
                self.context.iteration(False)
            desktop = self.atspi.get_desktop(0)
            desktop.clear_cache()
            count = desktop.get_child_count()
            if count < 0: raise self.driver.IncompleteTree()
            assert count <= 512, 'accessible_child_limit_exceeded'
            apps = []
            for index in range(count):
                if time.monotonic() >= until: raise TimeoutError('accessible_tree_unavailable')
                app = desktop.get_child_at_index(index)
                if app is None: raise self.driver.IncompleteTree()
                if app.get_process_id() == self.pid: apps.append(app)
            assert len(apps) <= 1, 'duplicate_owned_accessible_application'
            self.diagnostics.update(desktop_applications=count, owned_applications=len(apps))
            if not apps: raise self.driver.IncompleteTree()
            apps[0].clear_cache()
            return self.driver.owned_tree(apps[0], self.pid, self.atspi.StateType.DEFUNCT, until)
        started = time.monotonic()
        try:
            items = self.driver.complete_tree(walk, deadline, self.diagnostics)
            self.owned()
            return items
        finally:
            self.diagnostics['observation_seconds'] += time.monotonic() - started
            self.diagnostics['observations'] += 1

    def ready(self, deadline, *, configured=False):
        started = time.monotonic()
        try:
            # Getter failures invalidate the complete observation, never its fragments.
            result = self.driver.coherent_observation(self.read,
                lambda items: gtk_ready(items, self.atspi, configured=configured, deadline=deadline, diagnostics=self.diagnostics),
                deadline, self.diagnostics, self.api_error, 'resource-readiness')
            if time.monotonic() >= deadline: raise TimeoutError('gtk_readiness_timeout')
            return result
        finally:
            self.diagnostics['readiness_probe_seconds'] = self.diagnostics.get('readiness_probe_seconds', 0) + time.monotonic() - started


def package_diagnostic(phase, observer=None, error=None, x11=None):
    try:
        diagnostics = observer.diagnostics if observer is not None else {}
        result = {'phase': phase, 'failure_type': type(error).__name__ if error is not None else None}
        # Only this driver's fixed X11 failure identifiers; other error text never leaves the fixture.
        message = str(error) if error is not None else ''
        result['failure'] = message if re.fullmatch(
            r'x11_[a-z_]+_timeout(?:: owner exited)?(?: \(managed windows: [0-9]{1,4}\))?', message) else None
        result['x11'] = {key: value for key, value in (x11 or {}).items()
                         if key in ('managed_windows', 'activation_requests', 'close_requests') and type(value) is int and 0 <= value <= 1000}
        for key in ('desktop_applications', 'owned_applications', 'observations', 'incomplete_tree_retries', 'read_error_count'):
            value = diagnostics.get(key)
            result[key] = value if type(value) is int and 0 <= value <= 1_000_000 else None
        cached = diagnostics.get('last_readiness', {})
        result['last_complete_readiness'] = {key: value for key, value in cached.items()
            if key in ('complete', 'tree_nodes', 'visible_nodes', 'enabled_refresh', 'enabled_connect',
                       'connected_hosts', 'final_hosts', 'default_summaries', 'sensitive_refresh', 'sensitive_connect')
            and (type(value) is bool or type(value) is int and 0 <= value <= 2048)}
        print('VERANDA_PACKAGE_UI_DIAGNOSTIC ' + json.dumps(result), file=sys.stderr, flush=True)
    except BaseException:
        pass  # Diagnostics cannot replace the readiness/physical-input failure.


def wayland_close(observer, window):
    """Physical close only after owned-process and singleton state acknowledgement."""
    observer.owned()
    window.set('visible')
    observer.owned()
    acknowledgement = window.check('visible')
    observer.owned()
    subprocess.run(['wtype', '-s', '100', '-M', 'alt', '-k', 'F4', '-m', 'alt', '-s', '100'], check=True, timeout=3)
    return acknowledgement


def driver_end(value, now):
    """The launcher's absolute monotonic driver deadline, so the driver fails first with a named error."""
    try:
        end = float(value)
    except (TypeError, ValueError):
        return now + 28
    if not now < end <= now + 60: raise ValueError('invalid_driver_deadline')
    return end


def main():
    if os.environ.get('SUBYARD_E2E_VM') != '1' or os.getuid() == 0:
        raise SystemExit('requires an allocated unprivileged VM')
    observer = None
    phase = 'arguments'
    x11_state = {}
    try:
        end = driver_end(os.environ.get('VERANDA_PACKAGE_DRIVER_END'), time.monotonic())
        assert len(sys.argv) in (2, 3) and (len(sys.argv) == 2 or sys.argv[2] == '--wayland'), 'unexpected_arguments'
        pid = int(sys.argv[1])
        wayland = len(sys.argv) == 3
        phase = 'observer-init'
        package_diagnostic(phase)
        observer = GtkObserver(pid)
        phase = 'readiness'
        package_diagnostic(phase, observer)
        deadline = min(end, time.monotonic() + 20)
        kind = None
        while time.monotonic() < deadline:
            kind = observer.ready(deadline)
            if kind: break
            time.sleep(.05)
        if not kind: raise RuntimeError('GTK readiness timeout')
        phase = 'window-identity'
        package_diagnostic(phase, observer)
        observer.owned()
        window_state = None
        if wayland:
            spec = importlib.util.spec_from_file_location('veranda_probe', Path(__file__).resolve().parents[2] / 'dev/measure-veranda.py')
            probe = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(probe)
            window = probe.WlrToplevel(os.environ['WAYLAND_DISPLAY'], 'org.subyard.Veranda')
            phase = 'window-activation-and-natural-close'
            package_diagnostic(phase, observer)
            window_state = wayland_close(observer, window)
        else:
            x11 = X11(os.environ['DISPLAY'])
            phase = 'window-managed'
            package_diagnostic(phase, observer, x11=x11_state)
            window = str(wait_managed_window(x11, pid, min(end, time.monotonic() + 4), x11_state))
            assert int(subprocess.check_output(['xdotool','getwindowpid',window],timeout=3))==pid, 'unexpected_window_pid'
            phase = 'window-activation'
            package_diagnostic(phase, observer, x11=x11_state)
            activate_window(x11, int(window), min(end, time.monotonic() + 4),
                lambda: subprocess.run(['xdotool','windowactivate',window],check=True,timeout=3), x11_state)
            observer.owned()
            phase = 'natural-close-request'
            package_diagnostic(phase, observer, x11=x11_state)
            def acknowledged():
                try:
                    observer.owned()
                except (AssertionError, OSError):
                    x11_state['close_acknowledgement'] = 'exited'
                    return True  # The app already exited; the launcher checks its exit code.
                try:
                    if close_acknowledged(observer.read(min(deadline, time.monotonic() + 1)), observer.atspi):
                        x11_state['close_acknowledgement'] = 'closing-status'
                        return True
                    return False
                except (AssertionError, OSError, TimeoutError, observer.driver.IncompleteTree, observer.api_error):
                    return False
            deadline = min(end, time.monotonic() + 6)
            try:
                request_close(lambda: subprocess.run(['xdotool','key','--clearmodifiers','alt+F4'],check=True,timeout=3),
                              acknowledged, deadline, x11_state)
            except TimeoutError:
                # Evidence only: the launcher still decides by the app's own exit.
                x11_state['close_acknowledgement'] = 'unconfirmed'
        print(json.dumps({'gtk_readiness':kind['kind'], 'natural_close_requested':True,
                          'backend':'wayland' if wayland else 'x11', 'gtk_renderer':'cairo',
                          'window_state':window_state, 'close_requests':x11_state.get('close_requests'),
                          'close_acknowledgement':x11_state.get('close_acknowledgement')}),flush=True)
        return 0
    except BaseException as error:
        package_diagnostic(phase, observer, error, x11_state)
        return 1


if __name__=='__main__': sys.exit(main())
