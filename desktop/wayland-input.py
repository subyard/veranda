#!/usr/bin/env python3
"""Read GTK accessibility, send actual Wayland/XTEST keys, then close naturally."""
import hashlib
import contextlib
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time


spec = importlib.util.spec_from_file_location('ssh_fixture', Path(__file__).with_name('ssh-fixture.py'))
ssh_fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ssh_fixture)


class IncompleteTree(Exception):
    pass


class InconsistentNavigation(IncompleteTree):
    pass


def process_identity(pid):
    process = Path('/proc') / str(pid)
    fields = (process / 'stat').read_text().rsplit(')', 1)[1].split()
    assert fields[0] not in ('Z', 'X'), 'owned_process_terminated'
    exe = (process / 'exe').stat()
    return process.stat().st_uid, int(fields[19]), exe.st_dev, exe.st_ino


def input_progress(result, stage, phase, site, key, snapshot, tree, state):
    """Bounded cached diagnostics only; never read accessibility or typed text."""
    label = lambda value, size: value if isinstance(value, str) and re.fullmatch(r'[a-z0-9:-]{1,' + str(size) + '}', value) else 'other'
    number = lambda value: value if type(value) is int and 0 <= value <= 1_000_000_000 else None
    navigation = result.get('selection_trace', [{}])[-1] if result.get('selection_trace') else {}
    reads = result.get('navigation_read', {})
    data = {'stage': label(stage, 80), 'phase': phase if phase in ('read-start', 'read-end', 'key-start', 'key-end') else 'other',
            'site': label(site.split(':', 1)[0], 40), 'key': key if key in ('Tab', 'F6', 'other', 'none') else 'other',
            'key_commands': number(result.get('physical_key_commands')), 'cached_selected': number(navigation.get('selected')),
            'cached_navigation_focus': number(navigation.get('focused')), 'cached_heading': navigation.get('heading') is True,
            'cached_tree_nodes': min(len(tree), 2048), 'cached_focused_roles': [number(node.get('role')) for node in tree
                if 'FOCUSED' in node.get('states', ())][:4], 'snapshot_truncated': snapshot.get('truncated') is True,
            'incomplete_reads': number(reads.get('incomplete_tree_retries', 0)), 'read_errors': number(reads.get('read_error_count', 0))}
    signature = json.dumps(data, sort_keys=True)
    previous = state.setdefault('last', {})
    if previous.get(data['phase']) == signature:
        return
    previous[data['phase']] = signature
    state['count'] = state.get('count', 0) + 1
    now = time.monotonic()
    data.update(sequence=state['count'], truncated=state['count'] >= 512,
                elapsed_seconds=round(max(0, now - state.setdefault('started', now)), 3))
    encoded = json.dumps(data, sort_keys=True)
    assert len(encoded.encode()) <= 1024
    try:
        if state.get('checkpoint') is not None:
            ssh_fixture.replace_private_json(state['checkpoint'], data)
    except BaseException as error:
        result['checkpoint_failure_type'] = type(error).__name__
    if state['count'] > 512:
        return
    try:
        print('VERANDA_GTK_PROGRESS ' + encoded, flush=True)
    except BaseException as error:
        result['progress_failure_type'] = type(error).__name__


def read_input_checkpoint(path):
    # Validate an exact, scalar-only schema before including child evidence.
    path = Path(path)
    root = ssh_fixture.private_root(path.parent)
    try:
        fd = os.open(path.name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=root)
        with os.fdopen(fd) as source:
            info = os.fstat(source.fileno())
            assert stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and info.st_nlink == 1
            assert stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= 1024
            value = json.loads(source.read(1025))
    finally:
        os.close(root)
    integers = {'key_commands', 'cached_selected', 'cached_navigation_focus',
                'cached_tree_nodes', 'incomplete_reads', 'read_errors'}
    booleans = {'cached_heading', 'snapshot_truncated', 'truncated'}
    assert type(value) is dict and set(value) == integers | booleans | {
        'stage', 'phase', 'site', 'key', 'cached_focused_roles', 'sequence', 'elapsed_seconds'}
    for key in integers:
        assert value[key] is None or type(value[key]) is int and 0 <= value[key] <= 1_000_000_000
    assert all(type(value[key]) is bool for key in booleans)
    assert type(value['sequence']) is int and 1 <= value['sequence'] <= 1_000_000_000
    assert type(value['elapsed_seconds']) in (float, int) and 0 <= value['elapsed_seconds'] <= 1_000_000_000
    assert isinstance(value['stage'], str) and re.fullmatch(r'[a-z0-9:-]{1,80}', value['stage'])
    assert isinstance(value['site'], str) and re.fullmatch(r'[a-z0-9-]{1,40}', value['site'])
    assert value['phase'] in ('read-start', 'read-end', 'key-start', 'key-end', 'other')
    assert value['key'] in ('Tab', 'F6', 'other', 'none')
    assert type(value['cached_focused_roles']) is list and len(value['cached_focused_roles']) <= 4
    assert all(role is None or type(role) is int and 0 <= role <= 1_000_000_000 for role in value['cached_focused_roles'])
    return value


# A shipped environment that every engine offers for the default yard.
ENVIRONMENT_SWITCH = 'user-skills'


def environments_plan_discard(section, wait, names, focus, press, scope, result):
    """The shared exact physical flow; diagnostic callers claim no acceptance."""
    section('Environments', scope)
    wait(lambda: ENVIRONMENT_SWITCH in names())
    # An unchanged choice has nothing to review; the switch only changes a local draft, which stays.
    focus(ENVIRONMENT_SWITCH)
    press('space')
    focus('Review change')
    press('space')
    wait(lambda: 'Discard' in names())
    focus('Discard')
    press('space')
    wait(lambda: 'Discard' not in names())
    result['typed_environments_exact_plan_discard'] = True


def owned_tree(app, pid, defunct, deadline):
    # A stack of sections lists its open page under two parents, which is still one object.
    queue, items, seen = [(app, 0)], [], [app]
    while queue:
        if time.monotonic() >= deadline:
            raise TimeoutError('accessible_tree_unavailable')
        node, depth = queue.pop()
        if node is None:
            raise IncompleteTree()
        assert node.get_process_id() == pid, 'foreign_accessible_node'
        assert depth <= 32, 'accessible_depth_exceeded'
        assert len(items) < 2048, 'accessible_node_limit_exceeded'
        if node.get_state_set().contains(defunct):
            raise IncompleteTree()
        count = node.get_child_count()
        if count < 0:
            raise IncompleteTree()
        assert count <= 512, 'accessible_child_limit_exceeded'
        items.append(node)
        for index in range(count):
            if time.monotonic() >= deadline:
                raise TimeoutError('accessible_tree_unavailable')
            child = node.get_child_at_index(index)
            if child is None:
                raise IncompleteTree()
            if child not in seen:
                seen.append(child)
                queue.append((child, depth + 1))
    return items


def complete_tree(read, deadline, diagnostics):
    while time.monotonic() < deadline:
        try:
            items = read(deadline)
            if time.monotonic() >= deadline:
                break
            return items
        except IncompleteTree:
            diagnostics['incomplete_tree_retries'] = diagnostics.get('incomplete_tree_retries', 0) + 1
            time.sleep(min(.05, max(0, deadline - time.monotonic())))
    raise TimeoutError('accessible_tree_unavailable')


def coherent_observation(read, observe, deadline, diagnostics, api_error, site):
    def attempt(end):
        try:
            return observe(read(end))
        except api_error as error:
            point = {'function': 'coherent_observation', 'line': 0}
            traceback = error.__traceback__
            while traceback is not None:
                if traceback.tb_frame.f_code.co_filename == __file__:
                    point = {'function': traceback.tb_frame.f_code.co_name, 'line': traceback.tb_lineno}
                traceback = traceback.tb_next
            # Never retain error messages: libatspi can include private UI text.
            detail = dict(point, site=site, error_type=type(error).__name__,
                          domain='atspi_error' if error.domain == 'atspi_error' else 'other',
                          code=error.code if isinstance(error.code, int) else None)
            diagnostics['read_error_count'] = diagnostics.get('read_error_count', 0) + 1
            diagnostics.setdefault('first_read_error', detail)
            diagnostics['last_read_error'] = detail
            # Same narrow libatspi read policy as veranda-release-gui.py. Discard
            # the entire observation; this callback can never send physical input.
            if error.domain == 'atspi_error' and error.code in (0, 1):
                raise IncompleteTree() from error
            raise

    # A cut read leaves the previous outcome intact. A late coherent result
    # clears it for a generic timeout. A late named error still gets reported.
    outcome = None
    def recorded(end):
        nonlocal outcome
        try:
            value = attempt(end)
        except IncompleteTree as error:
            outcome = error
            raise
        outcome = None
        return value

    try:
        return complete_tree(recorded, deadline, diagnostics)
    except TimeoutError:
        if isinstance(outcome, InconsistentNavigation) and time.monotonic() >= deadline:
            raise outcome from None
        raise


LOCAL = 'This computer'
LOCAL_YARD = LOCAL + ' / default'
ALL = 'Hosts and yards'


def row_state(items, atspi, name):
    """The state that a row of the navigator tells a screen reader."""
    for node in items:
        if (node.get_role() == atspi.Role.LIST_ITEM and node.get_name() == name
                and node.get_state_set().contains(atspi.StateType.SHOWING)):
            return node.get_description()


def read_time(items, atspi):
    """The time of the shown state, from the tooltip of "Refresh"."""
    for node in items:
        if node.get_role() == atspi.Role.PUSH_BUTTON and node.get_name() == 'Refresh':
            match = re.search(r' · read (.+)', node.get_description() or '')
            if match: return match[1]


# The sections of a yard and of a host, by their tabs. Alt and the number of its place opens one.
SECTIONS = ('Overview', 'Apps', 'Settings', 'Environments')
HOST_SECTIONS = ('Overview', 'Settings', 'Repository', 'Keys and secrets')


def page_roles(atspi):
    """The role of the page: GTK 4.14 tells assistive tools that a group is a panel, later GTK a grouping."""
    return atspi.Role.PANEL, atspi.Role.GROUPING


def default_scope(items, atspi):
    # The page has the name of its yard, in every section.
    assert any(node.get_role() in page_roles(atspi) and node.get_name() == 'default'
               and node.get_state_set().contains(atspi.StateType.SHOWING) for node in items), 'local_scope_changed'
    assert any(node.get_role() == atspi.Role.LIST_ITEM and node.get_name() == LOCAL_YARD
               and node.get_state_set().contains(atspi.StateType.SELECTED) for node in items), 'local_scope_changed'


def selected_tab(items, atspi):
    selected = {node.get_name() for node in items if node.get_role() == atspi.Role.PAGE_TAB
                and node.get_state_set().contains(atspi.StateType.SHOWING)
                and node.get_state_set().contains(atspi.StateType.SELECTED)}
    return selected.pop() if len(selected) == 1 else None


def focused_controls(items, atspi):
    return {(node.get_role(), node.get_name()) for node in items
            if node.get_state_set().contains(atspi.StateType.FOCUSED)}


def showing_names(items, atspi):
    return {node.get_name() for node in items if node.get_state_set().contains(atspi.StateType.SHOWING)}


def default_observation(items, atspi):
    # Plain values only: a node may vanish as soon as its observation ends.
    default_scope(items, atspi)
    return {'focused': focused_controls(items, atspi), 'names': showing_names(items, atspi)}


def default_input(read, expected_focus, deadline, send):
    # Only the read may be repeated, inside its coherent observation. The key is sent once.
    observation = read(deadline)
    if expected_focus is not None:
        assert observation['focused'] == {expected_focus}, 'focus_target_unavailable'
    if time.monotonic() >= deadline:
        raise TimeoutError('accessible_tree_unavailable')
    send()


def x11_key(pid, key):
    if not re.fullmatch(r'(?:(?:alt|ctrl|shift)\+)*(?:[a-z1-9]|F4|F5|F6|Tab|ISO_Left_Tab|space|Return|Escape|Down|Up|Home|Left|Right)', key):
        raise ValueError('unsupported X11 key')
    x11_input(pid, ['key', '--clearmodifiers', key])


def x11_input(pid, arguments):
    # An open menu is a window without a title.
    windows = subprocess.check_output(['xdotool', 'search', '--all', '--onlyvisible', '--pid', str(pid),
                                       '--name', '^Subyard Veranda$'], timeout=3).splitlines()
    assert len(windows) == 1 and windows[0].isdigit(), 'owned_x11_window_unavailable'
    window = windows[0].decode()
    assert int(subprocess.check_output(['xdotool', 'getwindowpid', window], timeout=3)) == pid, 'owned_x11_window_changed'
    subprocess.run(['xdotool', 'windowactivate', '--sync', window], check=True, timeout=3)
    assert subprocess.check_output(['xdotool', 'getactivewindow'], timeout=3).strip() == windows[0], 'owned_x11_window_changed'
    assert int(subprocess.check_output(['xdotool', 'getwindowpid', window], timeout=3)) == pid, 'owned_x11_window_changed'
    # Omitting --window asks XTEST to deliver physical input to the focused window.
    subprocess.run(['xdotool', *arguments], check=True, timeout=5)


def x11_keys(pid, arguments, owned):
    # Translate only the wtype grammar used by these scenarios. Validate the
    # whole command before input, and recheck PID/start and window per event.
    modifiers, events, index = [], [], 0
    while index < len(arguments):
        value = arguments[index]
        if value in ('-M', '-m', '-k'):
            index += 1
            if index >= len(arguments):
                raise ValueError('incomplete physical input')
            name = arguments[index]
            if value == '-M':
                if name not in ('alt', 'ctrl', 'shift') or name in modifiers:
                    raise ValueError('unsupported physical modifier')
                modifiers.append(name)
            elif value == '-m':
                modifiers.remove(name)
            else:
                key = '+'.join([*modifiers, name])
                if not re.fullmatch(r'(?:(?:alt|ctrl|shift)\+)*(?:[a-z1-9]|F4|F5|F6|Tab|ISO_Left_Tab|space|Return|Escape|Down|Up|Home|Left|Right)', key):
                    raise ValueError('unsupported X11 key')
                events.append(('key', key))
        else:
            if modifiers or value.startswith('-') or not value or len(value) > 512 or any(ord(char) < 32 for char in value):
                raise ValueError('unsupported physical text')
            events.append(('text', value))
        index += 1
    if modifiers:
        raise ValueError('unreleased physical modifier')
    for kind, value in events:
        if kind == 'key':
            owned()
            x11_key(pid, value)
        else:
            # xdotool temporarily remaps Unicode keycodes. A busy GTK consumer
            # can read queued events after those mappings have been restored.
            # GTK's native Unicode entry uses stable physical ASCII keys.
            for chunk in re.findall(r'[\x20-\x7e]+|[^\x20-\x7e]', value):
                owned()
                if len(chunk) == 1 and not 32 <= ord(chunk) < 127:
                    x11_input(pid, ['key', '--clearmodifiers', '--delay', '25',
                                   'ctrl+shift+u', *format(ord(chunk), 'x'), 'Return'])
                else:
                    x11_input(pid, ['type', '--clearmodifiers', '--delay', '25', '--', chunk])


def retain_failure_diagnostics(result, collect):
    try:
        result['failure_diagnostics'] = collect()
    except BaseException as error:
        result['diagnostic_failure_type'] = type(error).__name__


def capture_view(backend, capture, env=None, deadline=None):
    env = os.environ if env is None else env
    def timeout():
        remaining = 5 if deadline is None else min(5, deadline - time.monotonic())
        assert remaining > 0, 'diagnostic_deadline_expired'
        return remaining
    if deadline is not None: timeout()
    assert capture.parent.resolve() == capture.parent and not capture.exists()
    fd = os.open(capture, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    os.fchmod(fd, 0o600)
    original = os.fstat(fd)
    try:
        with os.fdopen(fd, 'wb') as output:
            if backend == 'wayland':
                subprocess.run(['grim', '-'], check=True, env=env,
                               stdout=output, stderr=subprocess.DEVNULL, timeout=timeout())
        if backend == 'x11':
            code = ('import importlib.util,pathlib,sys\n'
                    'spec=importlib.util.spec_from_file_location("probe",sys.argv[1])\n'
                    'probe=importlib.util.module_from_spec(spec);spec.loader.exec_module(probe)\n'
                    'assert probe.screenshot(sys.argv[2],pathlib.Path(sys.argv[3]))\n')
            subprocess.run([sys.executable, '-c', code,
                str(Path(__file__).resolve().parents[1] / 'dev/measure-veranda.py'),
                env['DISPLAY'], str(capture)], env=env, check=True, timeout=timeout(),
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        info = capture.lstat()
        assert (os.path.samestat(original, info) and stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid()
                and stat.S_IMODE(info.st_mode) == 0o600 and info.st_nlink == 1 and info.st_size <= 2 * 1024 * 1024)
        if deadline is not None: assert time.monotonic() < deadline, 'diagnostic_deadline_expired'
    except BaseException:
        # A partial diagnostic image must not break the parent's evidence retention.
        if capture.exists() and os.path.samestat(original, capture.lstat()):
            capture.unlink()
        raise


def visible_owned(node, pid, atspi):
    states = node.get_state_set()
    return (node.get_process_id() == pid and states.contains(atspi.StateType.SHOWING)
            and not states.contains(atspi.StateType.DEFUNCT))


def focus_matches(items, pid, name, atspi):
    focused = [node for node in items if node.get_state_set().contains(atspi.StateType.FOCUSED)]
    return len(focused) == 1 and visible_owned(focused[0], pid, atspi) and focused[0].get_name() == name


def menu_item_focused(node, pid, atspi):
    return (node.get_state_set().contains(atspi.StateType.FOCUSED) and node.get_role() == atspi.Role.MENU_ITEM
            and visible_owned(node, pid, atspi))


def first_menu_item_focused(items, pid, atspi):
    """Whether the focus is on the key of the server."""
    focused = [node for node in items if node.get_state_set().contains(atspi.StateType.FOCUSED)]
    if len(focused) != 1 or not menu_item_focused(focused[0], pid, atspi):
        return False
    group = focused[0].get_parent()
    entries = [node for node in (group.get_child_at_index(index) for index in range(group.get_child_count()))
               if node is not None and node.get_role() == atspi.Role.MENU_ITEM]
    # `Review server key…` and `Remove server…` are one group, `Advanced` is another.
    return len(entries) == 2 and entries[0] == focused[0]


def navigation_context(items, pid, atspi):
    """The rows of the navigator, the selected and the focused one, and the page that belongs to them."""
    # GTK can replace the rows while AT-SPI is reading them. Discard the entire sample then.
    lists = [node for node in items if node.get_role() == atspi.Role.LIST and node.get_name() == 'Navigator'
             and visible_owned(node, pid, atspi)]
    if len(lists) != 1:
        raise InconsistentNavigation(f'Navigation snapshot has {len(lists)} matching lists, expected 1')
    # `items` has them in no useful order.
    rows = [lists[0].get_child_at_index(index) for index in range(lists[0].get_child_count())]
    if not all(row is not None and row in items and visible_owned(row, pid, atspi) for row in rows):
        raise InconsistentNavigation('Navigation row is not a visible owned one')
    order = [row.get_name() for row in rows]
    if not order or order[0] != ALL or not all(order) or len(set(order)) != len(order):
        raise InconsistentNavigation('Navigation rows have no unique names below "Hosts and yards"')
    selected = [index for index, row in enumerate(rows) if row.get_state_set().contains(atspi.StateType.SELECTED)]
    if len(selected) != 1:
        raise InconsistentNavigation(f'Navigation snapshot has selected row indices {selected}, expected exactly one')
    focused = [index for index, row in enumerate(rows) if row.get_state_set().contains(atspi.StateType.FOCUSED)]
    scope = order[selected[0]]
    # The page has the name of its object, in every section.
    pages = [node for node in items if node.get_role() in page_roles(atspi)
             and node.get_name() == scope.rsplit(' / ', 1)[-1] and visible_owned(node, pid, atspi)]
    if not pages:
        raise InconsistentNavigation(f'Navigation row {selected[0]} has no page of its name')
    return {'order': order, 'selected': selected[0], 'focused': focused[0] if focused else None,
            'scope': scope, 'state': rows[selected[0]].get_description()}


def focused_button(items, pid, name, atspi):
    focused = [node for node in items if node.get_state_set().contains(atspi.StateType.FOCUSED)]
    return focus_matches(items, pid, name, atspi) and focused[0].get_role() == atspi.Role.PUSH_BUTTON


def focused_editable(items, pid, name, atspi):
    focused = [node for node in items if node.get_state_set().contains(atspi.StateType.FOCUSED)]
    return (focused[0] if focus_matches(items, pid, name, atspi) and focused[0].get_role() in (atspi.Role.TEXT, atspi.Role.ENTRY)
            and focused[0].get_state_set().contains(atspi.StateType.EDITABLE) else None)


def record_ime_read(observation, count, text, value, proof):
    """Bounded original read data for the fixture-owned empty Yard name field."""
    assert set(proof) == {'owned', 'unique_editor', 'focused', 'same_editor'} and all(value is True for value in proof.values())
    raw_type = type(text).__name__ if type(text) in (str, type(None), bytes, int, bool, float, list, tuple, dict) else 'other'
    row = {'character_count': count, 'raw_type': raw_type,
           'raw_length': len(text) if isinstance(text, str) else None,
           'normalized_kind': 'none' if value is None else 'empty' if value == '' else 'nonempty',
           'codepoints': [ord(char) for char in text[:16]] if isinstance(text, str) else [],
           'truncated': isinstance(text, str) and len(text) > 16, 'proof': dict(proof)}
    if len(observation['reads']) == 16:
        observation['reads'].pop(0)
        observation['dropped'] += 1
    observation['reads'].append(row)


def interface_text(interface, text_api, observation=None, proof=None):
    # Accessible.get_text() shadows the Text interface's content method in GI.
    count = text_api.get_character_count(interface)
    assert type(count) is int and 0 <= count <= 32768, 'accessible_text_limit_exceeded'
    text = text_api.get_text(interface, 0, count)
    value = text if isinstance(text, str) and len(text) == count else None
    if observation is not None:
        try:
            record_ime_read(observation, count, text, value, proof)
        except BaseException as error:
            with contextlib.suppress(BaseException): observation['failure_type'] = type(error).__name__
    return value


def committed_editor(items, pid, expected, atspi, observation):
    node = focused_editable(items, pid, 'Yard name', atspi)
    assert node is not None, 'focus_target_unavailable'
    value = interface_text(node.get_text_iface(), atspi.Text)
    observation.update(committed_complete=value is not None,
                       committed_length=len(value) if value is not None else None,
                       committed_equal=value == expected)
    return value == expected


def host_scope(record):
    """The saved scope of a remote owner host, from its connections.json record."""
    return {'connection': record['id'], 'host': record['hostId'], 'yard': None}


def persisted_host_draft(root, record, expected, observation):
    path = root / 'desktop.json'
    present = path.exists()
    observation.update(file_present=present, draft_read_complete=False, matching_scope=False,
                       matching_draft_count=0, draft_value_equal=False)
    if not present: return False
    drafts = json.loads(path.read_bytes())['drafts']
    scoped = [draft for draft in drafts if draft['scope'] == host_scope(record)]
    matches = [draft for draft in scoped if draft['field'] == 'create:name']
    equal = len(matches) == 1 and matches[0]['value'] == expected
    observation.update(draft_read_complete=True, matching_scope=bool(scoped),
                       matching_draft_count=min(len(matches), 2), draft_value_equal=equal)
    return equal


def selection_ranges(interface, text_api, length):
    count = text_api.get_n_selections(interface)
    assert type(count) is int and 0 <= count <= 1, 'refresh_reset_selection'
    ranges = []
    for index in range(count):
        selected = text_api.get_selection(interface, index)
        start, end = selected.start_offset, selected.end_offset
        assert type(start) is int and type(end) is int and 0 <= start <= end <= length, 'refresh_reset_selection'
        ranges.append((start, end))
    return ranges


def selection_baseline(interface, text_api, length):
    caret = interface.get_caret_offset()
    ranges = selection_ranges(interface, text_api, length)
    assert (type(caret) is int and 0 <= caret <= length and len(ranges) == 1
            and ranges[0][0] < ranges[0][1] and caret in ranges[0]), 'refresh_reset_selection'
    return caret, ranges


SETTINGS_SEARCH = 'Search settings'


def editor_continuity(items, pid, atspi, original, text, caret, selections):
    node = focused_editable(items, pid, SETTINGS_SEARCH, atspi)
    assert node is not None, 'focus_target_unavailable'
    assert node == original, 'refresh_replaced_editor'
    assert interface_text(node.get_text_iface(), atspi.Text) == text, 'unicode_gtk_text_mismatch'
    assert node.get_text_iface().get_caret_offset() == caret, 'refresh_reset_caret'
    assert selection_ranges(node.get_text_iface(), atspi.Text, len(text)) == selections, 'refresh_reset_selection'
    return True


def focus_control(read, send, step='Tab'):
    """Moves the focus until `read` finds the target. One read answers for one key."""
    for count in range(65):
        if read(): return
        assert count < 64, 'focus_target_unavailable'
        send(step)


def saved_selection(selected, connection_id, scenario):
    """What each lifetime leaves open, and the next one has to restore."""
    connection, yard, section = {'connect': (connection_id, 'default', 'Settings'),
                                 'remote-restore': (None, 'default', 'Settings'),
                                 'local-restore': (connection_id, None, 'Overview')}[scenario]
    return (selected['connectionId'], selected['yardName'], selected['tab']) == (connection, yard, section)


def review_ready(names, destination, fingerprint, known_key=False):
    """The page with the key: what is asked depends on whether this key was confirmed before."""
    text = (f'The key of {destination} is the one you confirmed before.' if known_key else
            f'This is the first connection to {destination}. Only its public key has been requested so far. '
            'Compare its fingerprint before you accept it.')
    return {text, fingerprint, 'Connect' if known_key else 'Accept and connect'} <= names


def repair_ready(names, previous, replacement):
    return {'Key you confirmed', previous, 'Key shown now', replacement, 'Accept and connect'} <= names


def local_ime_draft(root, committed='\uac00'):
    path = root / 'desktop.json'
    if not path.exists(): return committed == ''
    info = path.lstat()
    assert (stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and info.st_nlink == 1
            and stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= 128 * 1024), 'ime_draft_unavailable'
    drafts = [draft for draft in json.loads(path.read_bytes())['drafts']
              if draft['scope'].keys() == {'connection', 'host', 'yard'} and draft['scope']['connection'] is None
              and draft['scope']['yard'] is None and draft['field'] == 'create:name']
    return (not drafts and committed == '') or len(drafts) == 1 and drafts[0]['value'] == committed


# The keys of a US keyboard in the order of their Linux key codes, from 1.
US_KEYS = ('Escape 1 2 3 4 5 6 7 8 9 0 minus equal BackSpace Tab q w e r t y u i o p bracketleft bracketright '
           'Return Control_L a s d f g h j k l').split()


def at_its_place(key):
    """wtype numbers the keys of a command in the order of their first use, so a single letter would come
    from the place of Escape. An input method for Korean goes by the place. The releases of the keys
    before it press nothing and give the letter the code that it has on a real keyboard."""
    return [*(part for name in US_KEYS[:US_KEYS.index(key)] for part in ('-p', name)), '-k', key]


def compose_ime(keys, read, wait, capture, persisted):
    """Only physical ASCII keys enter GTK; preedit pixels need separate inspection."""
    # GTK4.18.6 GtkEntry's AT-SPI GetText reads committed EntryBuffer, not preedit layout.
    assert read() == '', 'ime_initial_editor_not_empty'
    keys('-M', 'shift', '-k', 'space', '-m', 'shift')
    keys('-k', 'r')
    assert read() == '', 'ime_preedit_committed_early'
    capture('consonant', '')
    keys('-k', 'k')
    assert read() == '', 'ime_preedit_committed_early'
    capture('syllable', '')
    keys('-M', 'shift', '-k', 'space', '-m', 'shift')
    wait(lambda: read() == '\uac00')
    wait(persisted)
    capture('committed', '\uac00')


def main():
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi, Gio, GLib
    pid = int(os.environ["VERANDA_GTK_PID"])
    backend = os.environ.get('VERANDA_GTK_BACKEND', 'wayland')
    assert backend in ('x11', 'wayland')
    started = time.monotonic()
    stage = "accessibility"
    result = {"original_exit_code": 1, "physical_key_commands": 0, 'physical_keys': [],
              "accessibility_actions_used": False, "backend": backend}
    def identity():
        return process_identity(pid)
    original_identity = identity()
    assert original_identity[0] == os.getuid()
    last_tree, last_accessibility = [], {}
    ime_observation = None
    snapshot_state = {'next': 0, 'truncated': False}
    progress_state = {'started': started, 'checkpoint': Path(os.environ['VERANDA_GTK_CHECKPOINT']) if os.environ.get('VERANDA_GTK_CHECKPOINT') else None}
    def progress(phase, site='navigation', key='none'):
        input_progress(result, stage, phase, site, key, snapshot_state, last_tree, progress_state)
    try:
        connection = Gio.DBusConnection.new_for_address_sync(os.environ["DBUS_SESSION_BUS_ADDRESS"],
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, None, None)
        connection.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
            GLib.Variant("(ssv)", ("org.a11y.Status", "IsEnabled", GLib.Variant("b", True))),
            None, Gio.DBusCallFlags.NONE, 5000, None)
        if backend == 'x11':
            # A tooltip under the pointer would be a second window of the application.
            subprocess.run(['xdotool', 'mousemove', '0', '0'], check=True, timeout=5)
        Atspi.set_timeout(500, 1000)
        Atspi.init()
        context = GLib.MainContext.default()

        def owned():
            assert identity() == original_identity, 'owned_process_identity_changed'

        read_deadline = None

        def read_tree(deadline):
            owned()
            for _ in range(64):
                if not context.pending(): break
                context.iteration(False)
            desktop = Atspi.get_desktop(0)
            desktop.clear_cache()
            count = desktop.get_child_count()
            if count < 0:
                raise IncompleteTree()
            assert count <= 512, 'accessible_child_limit_exceeded'
            applications = []
            for index in range(count):
                if time.monotonic() >= deadline: raise TimeoutError('accessible_tree_unavailable')
                applications.append(desktop.get_child_at_index(index))
            if any(app is None for app in applications):
                raise IncompleteTree()
            apps = [app for app in applications if app and app.get_process_id() == pid]
            last_accessibility.update(desktop_applications=len(applications), matching_applications=len(apps))
            assert len(apps) <= 1, 'duplicate_owned_accessible_application'
            if not apps:
                raise IncompleteTree()
            app = apps[0]
            app.clear_cache()
            return owned_tree(app, pid, Atspi.StateType.DEFUNCT, deadline)

        def cache_tree(items):
            if time.monotonic() >= snapshot_state['next']:
                # Cache diagnostics during normal reads, at most once per second.
                # The failure path never makes another AT-SPI RPC.
                snapshot_state['next'] = time.monotonic() + 1
                snapshot_state.pop('error', None)
                deadline, snapshot = time.monotonic() + .25, []
                for node in items:
                    if time.monotonic() >= deadline:
                        break
                    try:
                        states = node.get_state_set()
                        snapshot.append({'pid': node.get_process_id(), 'role': int(node.get_role()),
                            'name': (node.get_name() or '').encode()[:128].decode(errors='ignore'),
                            'states': [name for name in ('SHOWING', 'FOCUSED', 'ENABLED', 'SELECTED')
                                       if states.contains(getattr(Atspi.StateType, name))]})
                    except BaseException as diagnostic_error:
                        snapshot_state['error'] = type(diagnostic_error).__name__
                        break
                snapshot_state['truncated'] = len(snapshot) != len(items)
                if not snapshot_state['truncated']:
                    last_tree[:] = snapshot

        def nodes(observe=None, site='navigation', deadline=None):
            progress('read-start', site)
            if observe is not None:
                value = coherent_observation(read_tree, observe, deadline if deadline is not None else read_deadline or time.monotonic() + 20,
                    result.setdefault('navigation_read', {}), GLib.Error, site)
                progress('read-end', site)
                return value
            items = complete_tree(read_tree, read_deadline or time.monotonic() + 20, snapshot_state)
            cache_tree(items)
            progress('read-end', site)
            return items

        def wait(predicate, seconds=20, deadline=None):
            nonlocal read_deadline
            previous = read_deadline
            read_deadline = deadline if deadline is not None else time.monotonic() + seconds
            try:
                while time.monotonic() < read_deadline:
                    value = predicate()
                    if time.monotonic() >= read_deadline: break
                    if value: return value
                    time.sleep(.05)
                raise TimeoutError(stage)
            finally:
                read_deadline = previous

        def keys(*arguments):
            key = arguments[1] if len(arguments) == 2 and arguments[0] == '-k' and arguments[1] in ('Tab', 'F6') else 'other'
            progress('key-start', key=key)
            owned()
            if backend == 'x11':
                x11_keys(pid, arguments, owned)
            else:
                if arguments in (('-k', 'r'), ('-k', 'k')):
                    arguments = at_its_place(arguments[1])
                subprocess.run(["wtype", "-s", "100", *arguments, "-s", "100"], check=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
            result["physical_key_commands"] += 1
            progress('key-end', key=key)

        def local_key(key):
            if backend == 'x11':
                owned()
                x11_key(pid, key)
                result['physical_key_commands'] += 1
            else:
                keys(*{'F5': ('-k', 'F5'), 'F6': ('-k', 'F6'), 'space': ('-k', 'space'),
                       'shift+Tab': ('-M', 'shift', '-k', 'ISO_Left_Tab', '-m', 'shift'),
                       'Left': ('-k', 'Left'), 'Right': ('-k', 'Right'), 'Down': ('-k', 'Down'),
                       'Tab': ('-k', 'Tab'), 'Escape': ('-k', 'Escape'),
                       'ctrl+k': ('-M', 'ctrl', '-k', 'k', '-m', 'ctrl'),
                       **{f'alt+{place}': ('-M', 'alt', '-k', str(place), '-m', 'alt') for place in range(1, 6)},
                       'alt+F4': ('-M', 'alt', '-k', 'F4', '-m', 'alt')}[key])
            result['physical_keys'].append(key)

        def observe_nodes(observe, site, deadline=None):
            def observe_and_cache(items):
                value = observe(items)
                cache_tree(items)
                return value
            return nodes(observe_and_cache, site, deadline)

        def default_view(deadline):
            return observe_nodes(lambda items: default_observation(items, Atspi), 'default-scope', deadline)

        def current_focus():
            return observe_nodes(lambda items: focused_controls(items, Atspi), 'default-focus')

        def default_key(key, deadline, expected_focus=None):
            # Window shortcuts do not depend on the current control.
            assert expected_focus is not None or key in ('F5', 'alt+F4')
            default_input(default_view, expected_focus, deadline, lambda: local_key(key))

        scenario = os.environ.get('VERANDA_GTK_SCENARIO', 'local')
        destination = os.environ.get('VERANDA_GTK_DESTINATION', '')
        root = Path(os.environ.get('XDG_DATA_HOME', '')) / 'subyard/veranda'
        projects = {f"project-00-{index:02}" for index in range(10)}
        def names():
            return observe_nodes(lambda items: showing_names(items, Atspi), 'names')
        def shown_time():
            return observe_nodes(lambda items: read_time(items, Atspi), 'observed')
        def press(key):
            local_key(key)
        def focus(name, step='Tab'):
            focus_control(lambda: nodes(lambda items: focus_matches(items, pid, name, Atspi), 'named-focus'), press, step)
        def activate(name, step='Tab'):
            focus(name, step)
            assert nodes(lambda items: focused_button(items, pid, name, Atspi), 'activate-focus'), 'focus_target_unavailable'
            press('space')
        def scope_snapshot(site):
            snapshot = nodes(lambda items: navigation_context(items, pid, Atspi), site)
            trace = result.setdefault('selection_trace', [])
            trace.append({**{key: snapshot[key] for key in ('focused', 'selected', 'scope')}, 'heading': True, 'site': site})
            del trace[:-128]
            return snapshot
        def wait_scope(expected, state=None):
            """The object is open: its row is selected and its page is shown."""
            def ready():
                snapshot = scope_snapshot('scope')
                return snapshot['scope'] == expected and (state is None or (snapshot['state'] or '').startswith(state))
            return wait(ready)
        def search(text):
            """Opens the first place that the search finds. It leaves no other way to the wrong one."""
            press('ctrl+k')
            field = 'Search hosts, yards, sections and settings'
            wait(lambda: nodes(lambda items: focused_editable(items, pid, field, Atspi) is not None, 'search'))
            keys(text)
            wait(lambda: 'Results' in names())
            keys('-k', 'Return')
            wait(lambda: field not in names())
        def open_host(name):
            search(name)
            wait_scope(name)
        def to_navigator():
            """The focus moves to the row of the open object."""
            # F6 leads to what was last used on the other side, which can be the filter above the rows.
            beside = {'Search', 'Main menu', 'Filter yards', 'Connect a server'}
            focused = observe_nodes(lambda items: [node.get_name() for node in items
                                                   if node.get_state_set().contains(Atspi.StateType.FOCUSED)], 'default-focus')
            row = lambda: scope_snapshot('default-yard')['focused'] is not None
            if not row() and not beside & set(focused): press('F6')
            focus_control(row, press)
        def select_default(owner):
            """From the row of a host one step down to its first yard."""
            assert scope_snapshot('default-yard')['scope'] == owner, 'local_scope_changed'
            to_navigator()
            snapshot = scope_snapshot('default-yard')
            assert snapshot['focused'] == snapshot['selected'], 'focus_target_unavailable'
            assert snapshot['order'][snapshot['selected'] + 1] == owner + ' / default', 'local_scope_changed'
            press('Down')
            wait_scope(owner + ' / default')
        def section(name, scope):
            assert scope_snapshot('section')['scope'] == scope, 'local_scope_changed'
            sections = SECTIONS if ' / ' in scope else HOST_SECTIONS
            press(f'alt+{sections.index(name) + 1}')
            wait(lambda: observe_nodes(lambda items: selected_tab(items, Atspi), 'section') == name)
        def refresh():
            before = wait(shown_time)
            time.sleep(1.1)
            press('F5')
            wait(lambda: (value := shown_time()) and value != before)
        def connect_page(known_key=False):
            """Enters the address and waits for the key of the server."""
            search('Connect a server')
            editor = lambda: nodes(lambda items: focused_editable(items, pid, 'Server address', Atspi) is not None, 'server-address')
            wait(editor)
            keys(destination)
            assert editor(), 'focus_target_unavailable'
            keys('-k', 'Return')
            wait(lambda: review_ready(names(), destination, os.environ['VERANDA_GTK_FINGERPRINT'], known_key))
        def connections():
            return json.loads((root / 'connections.json').read_bytes())['connections']
        def create_dialog():
            # From the navigator it is nearer backwards: the yards are in front of it.
            focus('Create yard\u2026', 'shift+Tab')
            keys('-k', 'Return')
            wait(lambda: nodes(lambda items: focused_editable(items, pid, 'Yard name', Atspi) is not None, 'yard-name'))
        def read_editor(name='Yard name'):
            def observe(items):
                node = focused_editable(items, pid, name, Atspi)
                assert node is not None, 'focus_target_unavailable'
                return node, interface_text(node.get_text_iface(), Atspi.Text)
            return nodes(observe, 'yard-name')
        def close_dialog():
            press('Escape')
            wait(lambda: 'Yard name' not in names())
        ui = os.environ.get('VERANDA_GTK_UI') == '1'
        unicode_draft = '庭院 مرحبا α'
        if scenario == 'connect':
            stage = 'initial-local-fleet'
            wait_scope(LOCAL_YARD)
            stage = 'first-key-decline'
            connect_page()
            # Screenshot records the actual native public-fingerprint review.
            capture_view(backend, Path(os.environ['VERANDA_GTK_CAPTURE']).with_name('trust.png'))
            activate('Cancel')
            wait_scope(LOCAL_YARD)
            assert not (root / 'connections.json').exists(), 'decline_registered_host'
            result['first_key_decline_preserved_empty_store'] = True
            result['first_key_decline_preserved_scope'] = True
            stage = 'first-key-accept'
            connect_page()
            activate('Accept and connect')
            wait(lambda: 'Found 20 yards' in names())
            activate('Open server')
            wait_scope(destination, 'Connected')
            result['authenticated_owner_discovered_and_saved'] = True
            saved = (root / 'connections.json').read_bytes()
            result['saved_store_sha256'] = hashlib.sha256(saved).hexdigest()
            stage = 'cancel-active-connect'
            block = Path(os.environ['VERANDA_GTK_BLOCK'])
            connect_page(known_key=True)
            gui = {'pid': pid, 'start': original_identity[1]}
            baseline = ssh_fixture.owned_ssh(gui)
            arm = {'nonce': os.urandom(16).hex(), 'gui': gui, 'port': int(destination.rsplit(':', 1)[1]),
                   'baseline': [[client['pid'], client['start']] for client in baseline]}
            result['manual_ssh_arm'] = arm
            ssh_fixture.private_json(block, arm)
            stage = 'cancel-authenticated-rpc-blocked'
            activate('Connect')
            marker = block.with_name('blocked-' + arm['nonce'] + '.json')
            wait(marker.exists)
            receipt = ssh_fixture.read_private_json(marker)
            result['attributed_manual_ssh_attempt'] = {'arm': arm, 'receipt': receipt}
            client = ssh_fixture.verify_block(arm, receipt, ssh_fixture.owned_ssh(gui))
            result['authenticated_rpc_block_observed'] = True
            stage = 'cancel-physical-action'
            activate('Cancel')
            stage = 'cancel-connection-completion'
            def cancelled():
                flow_closed = 'Signing in and looking for Subyard\u2026' not in names() and 'Cancelling\u2026' not in names()
                current = ssh_fixture.identity(client['pid'])
                alive = current is not None and current['start'] == client['start']
                unchanged = (root / 'connections.json').read_bytes() == saved
                assert unchanged, 'cancel_changed_store'
                return ssh_fixture.cancel_complete(flow_closed, unchanged, alive)
            wait(cancelled)
            result['attributed_manual_ssh_dead_before_cleanup'] = True
            block.unlink()
            wait_scope(destination)
            result['active_connect_cancel_preserved_store'] = True
            result['active_connect_cancel_preserved_scope'] = True
            stage = 'remote-refresh'
            refresh()
            result['remote_refresh_observation_changed'] = True
            if ui:
                stage = 'host-unicode-editor-visible'
                section('Overview', destination)
                create_dialog()
                stage = 'host-unicode-physical-typing'
                keys('-M', 'ctrl', '-k', 'a', '-m', 'ctrl', unicode_draft)
                deadline = time.monotonic() + 20
                observation = result.setdefault('unicode_observation', {})
                accepted = connections()[0]
                stage = 'host-unicode-committed-entry'
                wait(lambda: nodes(lambda items: committed_editor(items, pid, unicode_draft, Atspi, observation), 'yard-name'),
                     deadline=deadline)
                stage = 'host-unicode-persisted-draft'
                wait(lambda: persisted_host_draft(root, accepted, unicode_draft, observation), deadline=deadline)
                result['unicode_rtl_gtk_draft_saved'] = True
                close_dialog()
                # An open dialog keeps the shortcuts of the window to itself, so this needs an entry of a page.
                stage = 'editor-refresh-continuity'
                section('Settings', destination)
                focus(SETTINGS_SEARCH)
                keys(unicode_draft)
                wait(lambda: read_editor(SETTINGS_SEARCH)[1] == unicode_draft)
                keys('-k', 'Left', '-M', 'shift', '-k', 'Left', '-k', 'Left', '-m', 'shift')
                editor, _ = read_editor(SETTINGS_SEARCH)
                caret, selections = selection_baseline(editor.get_text_iface(), Atspi.Text, len(unicode_draft))
                refresh()
                assert nodes(lambda items: editor_continuity(items, pid, Atspi, editor, unicode_draft, caret, selections), 'yard-name')
                result['refresh_retained_editor_caret_selection'] = True
                stage = 'host-git-and-secrets'
                section('Repository', destination)
                section('Keys and secrets', destination)
                wait(lambda: 'Sync now' in names())
                result['git_and_secrets_sections_visible'] = True
            stage = 'remote-yard-navigation'
            select_default(destination)
            wait(lambda: projects <= names())
            result['visible_remote_project_names'] = 10
            if ui:
                stage = 'yard-environments-exact-plan-discard'
                environments_plan_discard(section, wait, names, focus, press, destination + ' / default', result)
            section('Settings', destination + ' / default')
        elif scenario == 'remote-restore':
            stage = 'restore-remote-selection'
            wait_scope(destination + ' / default')
            wait(lambda: observe_nodes(lambda items: selected_tab(items, Atspi), 'section') == 'Settings')
            result['remote_owner_yard_section_restored'] = True
            section('Overview', destination + ' / default')
            wait(lambda: projects <= names())
            if ui:
                stage = 'host-draft-restored-across-restart'
                scope = host_scope(connections()[0])
                drafts = json.loads((root / 'desktop.json').read_bytes())['drafts']
                assert any(draft['scope'] == scope and draft['field'] == 'create:name'
                           and draft['value'] == unicode_draft for draft in drafts), 'draft_restart_missing'
                result['draft_restart_preserved'] = True
            stage = 'switch-local-owner'
            open_host(LOCAL)
            select_default(LOCAL)
            section('Settings', LOCAL_YARD)
            result['local_owner_selected_and_saved'] = True
        elif scenario == 'local-restore':
            stage = 'restore-local-selection'
            wait_scope(LOCAL_YARD)
            wait(lambda: observe_nodes(lambda items: selected_tab(items, Atspi), 'section') == 'Settings')
            result['local_owner_yard_section_restored'] = True
            stage = 'select-saved-remote-owner'
            open_host(destination)
            wait_scope(destination, 'Connected')
            result['saved_remote_selected_with_fresh_inventory'] = True
            stage = 'repair-host-key'
            block = Path(os.environ['VERANDA_GTK_BLOCK'])
            rotate = block.with_name('rotate')
            rotate.write_text('rotate-v1\n'); rotate.chmod(0o600)
            wait(lambda: block.with_name('rotated').exists())
            previous = connections()[0]
            to_navigator()
            focus('More actions')
            press('space')
            # GTK 4.14 gives a menu item no name. The first one of its group reviews the key, below what updates
            # Subyard; the page that opens proves it.
            wait(lambda: nodes(lambda items: any(menu_item_focused(node, pid, Atspi) for node in items), 'named-focus'))
            focus_control(lambda: nodes(lambda items: first_menu_item_focused(items, pid, Atspi), 'named-focus'), press, 'Down')
            keys('-k', 'Return')
            wait(lambda: repair_ready(names(), os.environ['VERANDA_GTK_FINGERPRINT'], os.environ['VERANDA_GTK_REPLACEMENT']))
            activate('Accept and connect')
            wait_scope(destination, 'Connected')
            current = connections()[0]
            assert current['id'] == previous['id'] and current['hostId'] == previous['hostId'], 'repair_changed_owner'
            assert current['fingerprint'] == os.environ['VERANDA_GTK_REPLACEMENT'], 'repair_missing_replacement'
            result['separate_replacement_repair_preserved_owner'] = True
            section('Overview', destination)
            if ui:
                stage = 'host-draft-rendered-after-owner-reselection'
                create_dialog()
                assert read_editor()[1] == unicode_draft, 'draft_restart_missing'
                result['draft_restart_rendered'] = True
                close_dialog()
        elif scenario in ('ime', 'ime-restore'):
            stage = 'ime-local-owner'
            if scenario == 'ime':
                wait_scope(LOCAL_YARD)
                open_host(LOCAL)
            wait_scope(LOCAL, 'Connected')
            stage = 'ime-yard-name-editor'
            create_dialog()
            original_editor = None
            def read_ime_editor():
                def observe(items):
                    node = focused_editable(items, pid, 'Yard name', Atspi)
                    assert node is not None, 'focus_target_unavailable'
                    assert original_editor is None or node == original_editor, 'ime_editor_replaced'
                    if ime_observation is None:
                        return node, interface_text(node.get_text_iface(), Atspi.Text)
                    proof = dict(owned=True, unique_editor=True, focused=True, same_editor=True)
                    return node, interface_text(node.get_text_iface(), Atspi.Text, ime_observation, proof)
                return nodes(observe, 'yard-name')
            original_editor, initial = read_ime_editor()
            persisted = lambda: local_ime_draft(root)
            if scenario == 'ime':
                stage = 'ime-two-set-composition'
                assert local_ime_draft(root, ''), 'ime_preedit_committed_early'
                if os.environ.get('VERANDA_GTK_IME_OBSERVE') == '1':
                    ime_observation = {'reads': [], 'dropped': 0}
                result['ime_captures'] = {}
                def capture_ime(name, committed):
                    # Settling delay is not a preedit/paint measurement or assertion.
                    time.sleep(.25)
                    assert read_ime_editor()[1] == committed, 'ime_committed_text_mismatch'
                    assert local_ime_draft(root, committed), 'ime_preedit_committed_early'
                    capture = Path(os.environ['VERANDA_GTK_CAPTURE']).with_name('ime-' + ('preedit-' if name != 'committed' else '') + name + '.png')
                    capture_view(backend, capture)
                    assert read_ime_editor()[1] == committed, 'ime_committed_text_mismatch'
                    assert local_ime_draft(root, committed), 'ime_preedit_committed_early'
                    result['ime_captures'][name] = {'sha256': hashlib.sha256(capture.read_bytes()).hexdigest(),
                        'expected_preedit': {'consonant': '\u3131', 'syllable': '\uac00', 'committed': ''}[name],
                        'observed_committed_text': committed, 'scoped_draft_matches_committed_baseline': True, 'visual_observation': 'pending native screenshot inspection'}
                def ime_keys(*arguments):
                    read_ime_editor()  # Re-prove owned exact editor focus/scope before every physical command.
                    keys(*arguments)
                compose_ime(ime_keys, lambda: read_ime_editor()[1], wait, capture_ime, persisted)
                result['ime_physical_sequence'] = ['Shift+space', 'r', 'k', 'Shift+space']
                result['ime_committed_codepoint'] = 'U+AC00'
                result['ime_scoped_draft_saved'] = True
            else:
                stage = 'ime-restarted-committed-draft'
                assert initial == '\uac00' and persisted(), 'ime_draft_restart_missing'
                result['ime_committed_draft_restart_equal'] = True
            close_dialog()
            def saved_ime_context():
                path = root / 'navigation.json'
                if not path.exists(): return False
                selected = json.loads(path.read_bytes())
                return selected['connectionId'] is None and selected['yardName'] is None and selected['tab'] == 'Overview'
            wait(saved_ime_context)
            result['ime_scope'] = {'connection': None, 'yard': None, 'tab': 'Overview'}
            result['ime_visual_observation'] = 'pending native screenshot inspection'
        elif scenario == 'environments-diagnostic':
            result['diagnostic_only'] = True
            stage = 'diagnostic-local-yard-ready'
            wait_scope(LOCAL_YARD)
            stage = 'yard-environments-exact-plan-discard'
            environments_plan_discard(section, wait, names, focus, press, LOCAL_YARD, result)
        else:
            stage = "local-connected"
            wait(lambda: observe_nodes(lambda items: row_state(items, Atspi, 'This computer'), 'local-state') == 'Connected')
            stage = "local-yard-summary"
            wait(lambda: observe_nodes(lambda items: row_state(items, Atspi, LOCAL_YARD), 'local-state') == 'Not created')
            wait(lambda: 'Projects: 10 in this yard' in names())
            stage = "local-observed"
            before = wait(shown_time)
            result["local_default_selected"] = True
            stage = "physical-refresh"
            deadline = time.monotonic() + 20
            time.sleep(1.1)
            default_key('F5', deadline)
            after = wait(lambda: (value if (value := shown_time()) and value != before else None), deadline=deadline)
            result["refresh_observation_changed"] = after != before
            stage = "local-projects"
            deadline = time.monotonic() + 20
            wait(lambda: projects <= default_view(deadline)['names'], deadline=deadline)
            result["visible_real_project_names"] = 10
            stage = "physical-section-tab"
            deadline = time.monotonic() + 20
            overview, following = ((Atspi.Role.PAGE_TAB, name) for name in SECTIONS[:2])
            row = (Atspi.Role.LIST_ITEM, LOCAL_YARD)
            assert default_view(deadline)['focused'] == {row}, 'focus_target_unavailable'
            default_key('F6', deadline, row)
            # The first control of the page of a yard that is not created; it opens a plan and no more.
            create = (Atspi.Role.PUSH_BUTTON, 'Create\u2026')
            assert wait(lambda: current_focus() - {row}, deadline=deadline) == {create}, 'focus_target_unavailable'
            # Back to the sections: GTK 4.14 enters them at the last one, later GTK at the selected one.
            focused = create
            for _ in range(len(SECTIONS)):
                deadline = time.monotonic() + 20
                default_key('shift+Tab', deadline, focused)
                before_key = focused
                focused = next(iter(wait(lambda: current_focus() - {before_key}, deadline=deadline)))
                assert focused[0] == Atspi.Role.PAGE_TAB, 'focus_target_unavailable'
                if focused == overview: break
            assert focused == overview, 'focus_target_unavailable'
            def shown_section():
                return observe_nodes(lambda items: selected_tab(items, Atspi), 'section')
            for key, before_key, target in (('Right', overview, following), ('Left', following, overview)):
                deadline = time.monotonic() + 20
                default_key(key, deadline, before_key)
                wait(lambda: current_focus() == {target}, deadline=deadline)
                default_key('space', deadline, target)
                wait(lambda: shown_section() == target[1], deadline=deadline)
            default_view(deadline)
            result["sections_switched_by_keyboard"] = True

        if scenario in ('connect', 'remote-restore', 'local-restore'):
            stage = 'saved-navigation-context'
            record = connections()[0]
            def saved_context():
                selected = json.loads((root / 'navigation.json').read_bytes())
                return saved_selection(selected, record['id'], scenario)
            wait(saved_context)
            result['saved_owner_yard_section_verified'] = True
        capture = Path(os.environ['VERANDA_GTK_CAPTURE'])
        capture_view(backend, capture)
        result['useful_view_capture_sha256'] = hashlib.sha256(capture.read_bytes()).hexdigest()
        stage = "physical-close"
        if scenario == 'local':
            default_key('alt+F4', time.monotonic() + 20)
        else:
            local_key('alt+F4')
        result["original_exit_code"] = 0
        result["read_only_scope_verified"] = os.environ.get("VERANDA_GTK_UI") != "1" and scenario not in ('ime', 'ime-restore', 'environments-diagnostic')
        result["owner_mutation_executed"] = False
    except BaseException as error:
        result.update(failure_stage=stage, failure_type=type(error).__name__)
        if ime_observation is not None:
            result['ime_observation'] = ime_observation
        reasons = {'owned_process_terminated', 'owned_process_identity_changed',
                   'duplicate_owned_accessible_application', 'accessible_depth_exceeded',
                   'accessible_node_limit_exceeded', 'accessible_children_unavailable', 'foreign_accessible_node', 'local_scope_changed',
                   'accessible_child_limit_exceeded', 'accessible_text_limit_exceeded', 'focus_target_unavailable', 'decline_registered_host', 'cancel_changed_store', 'repair_changed_owner', 'repair_missing_replacement', 'unicode_gtk_text_mismatch', 'draft_restart_missing', 'refresh_replaced_editor', 'refresh_reset_caret', 'refresh_reset_selection', 'owned_x11_window_unavailable', 'owned_x11_window_changed', 'x11_capture_failed', 'ime_initial_editor_not_empty', 'ime_preedit_committed_early', 'ime_editor_replaced', 'ime_committed_text_mismatch', 'ime_draft_restart_missing', 'ime_draft_unavailable'}
        if isinstance(error, InconsistentNavigation):
            result.update(failure_reason='inconsistent_navigation_snapshot', failure_detail=str(error))
        elif isinstance(error, AssertionError) and str(error) in reasons:
            result['failure_reason'] = str(error)
        traceback = error.__traceback__
        while traceback is not None:
            if traceback.tb_frame.f_code.co_filename == __file__:
                result['failure_source_frame'] = {'function': traceback.tb_frame.f_code.co_name,
                                                  'line': traceback.tb_lineno}
            traceback = traceback.tb_next
        def collect():
            diagnostic = {'atspi': dict(last_accessibility), 'tree': list(last_tree),
                          'snapshot': dict(snapshot_state)}
            if 'attributed_manual_ssh_attempt' in result:
                client = result['attributed_manual_ssh_attempt']['receipt']['client']
                diagnostic['attributed_ssh_identity_at_failure'] = ssh_fixture.identity(client['pid'])
            try:
                current = identity()
                assert current == original_identity
                diagnostic['process'] = {'pid': pid, 'uid': current[0], 'start': current[1],
                    'exe_device': current[2], 'exe_inode': current[3], 'same_owned_identity': True}
                if backend == 'x11':
                    windows = subprocess.run(['xdotool', 'search', '--onlyvisible', '--pid', str(pid)],
                        capture_output=True, timeout=3)
                    diagnostic['windows'] = {'search_exit_code': windows.returncode, 'items': []}
                    deadline = time.monotonic() + 3
                    for window in windows.stdout[:4096].splitlines()[:16]:
                        if not window.isdigit() or time.monotonic() >= deadline:
                            break
                        owner = subprocess.check_output(['xdotool', 'getwindowpid', window.decode()], timeout=1)
                        diagnostic['windows']['items'].append({'id': window.decode(), 'pid': int(owner)})
            except BaseException as diagnostic_error:
                diagnostic['process_window_error'] = type(diagnostic_error).__name__
            if backend == 'x11':
                try:
                    capture = Path(os.environ['VERANDA_GTK_CAPTURE']).with_name('failure.png')
                    capture_view(backend, capture)
                    diagnostic['screenshot_sha256'] = hashlib.sha256(capture.read_bytes()).hexdigest()
                except BaseException as diagnostic_error:
                    diagnostic['screenshot_error'] = type(diagnostic_error).__name__
            return diagnostic
        retain_failure_diagnostics(result, collect)
    result['incomplete_tree_retries'] = sum(reads.get('incomplete_tree_retries', 0)
                                            for reads in (snapshot_state, result.get('navigation_read', {})))
    result["duration_seconds"] = time.monotonic() - started
    print("VERANDA_GTK_INPUT " + json.dumps(result), flush=True)
    return result["original_exit_code"]


if __name__ == "__main__":
    raise SystemExit(main())
