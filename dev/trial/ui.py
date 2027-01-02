#!/usr/bin/env python3
"""Drives the real window of Veranda over the accessibility bus, for the trial on a disposable runner.

ui.py text                      every visible text, in order
ui.py wait SECONDS TEXT...      until one of the texts is visible; prints which
ui.py gone SECONDS TEXT         until the text is not visible
ui.py click NAME [SECONDS]      presses the first usable control with this name (^regular expression)
ui.py dialog                    the texts of the open dialog
ui.py last                      presses the last button of the open dialog: the one that accepts
ui.py menu BUTTON '#N ITEM'     opens a menu and chooses the item at place N, counted from 0
ui.py fill FIELD TEXT|-         puts a text (- is the standard input) into a field
ui.py key KEYS...               sends keys to the window
ui.py shot FILE [as-is]         a picture of the display, with the window of Veranda in front
ui.py focus                     what has the focus
"""
import re
import subprocess
import sys
import time

import gi

gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, GLib  # noqa: E402

S, R = Atspi.StateType, Atspi.Role
APP = 'veranda'


def windows():
    desktop = Atspi.get_desktop(0)
    for at in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(at)
        try:
            if app and APP in (app.get_name() or '').lower():
                yield app
        except GLib.Error:
            continue


def nodes(start=None, shown=True):
    """Depth first, only what is on the screen."""
    stack = [start] if start else list(windows())[::-1]
    seen = set()
    while stack:
        node = stack.pop()
        try:
            states = node.get_state_set()
            # The bus offers the content of some lists twice.
            if states.contains(S.DEFUNCT) or node in seen:
                continue
            seen.add(node)
            role = node.get_role()
            if shown and role != R.APPLICATION and not states.contains(S.SHOWING):
                continue
            yield node, role, states
            stack.extend(child for at in reversed(range(node.get_child_count()))
                         if (child := node.get_child_at_index(at)))
        except GLib.Error:
            continue


def words(node):
    """The name, else the content of a text."""
    try:
        name = node.get_name() or ''
        text = node.get_text_iface()
        inside = Atspi.Text.get_text(text, 0, -1) if text else ''
    except GLib.Error:
        return ''
    return name if not inside or inside == name else f'{name} [{inside}]' if name else inside


def lines(start=None):
    last = None
    for node, role, states in nodes(start):
        said = words(node).strip()
        if role == R.PASSWORD_TEXT:
            said = '(password field)'
        if not said or said == last:
            continue
        last = said
        kind = Atspi.role_get_name(role) if hasattr(Atspi, 'role_get_name') else str(role)
        mark = ''
        if role in PRESSED:
            mark = ' *' if states.contains(S.SENSITIVE) else ' (off)'
            if states.contains(S.CHECKED) or states.contains(S.PRESSED):
                mark += ' [on]'
        yield f'{kind}{mark}: {said}'


PRESSED = {R.PUSH_BUTTON, R.TOGGLE_BUTTON, R.CHECK_BOX, R.MENU_ITEM, R.LIST_ITEM, R.RADIO_BUTTON,
           R.PAGE_TAB, R.LINK, R.COMBO_BOX, R.PUSH_BUTTON_MENU, R.TREE_ITEM}
for _name in ('SWITCH',):
    if hasattr(R, _name):
        PRESSED.add(getattr(R, _name))


def fits(wanted, name):
    name = name.strip()
    return bool(re.search(wanted, name)) if wanted.startswith('^') else name == wanted


def until(seconds, look):
    end = time.monotonic() + seconds
    while True:
        found = look()
        if found or time.monotonic() > end:
            return found
        time.sleep(0.4)


def dialog():
    """The last open one: nothing behind it can be pressed."""
    found = [node for node, role, _ in nodes() if role in (R.DIALOG, R.ALERT)]
    return found[-1] if found else None


def usable(wanted, roles=None):
    for node, role, states in nodes(dialog()):
        if roles and role not in roles or not states.contains(S.SENSITIVE):
            continue
        try:
            if fits(wanted, node.get_name() or ''):
                return node
        except GLib.Error:
            continue
    return None


def press(node):
    actions = node.get_action_iface()
    count = actions.get_n_actions() if actions else 0
    if count:
        return Atspi.Action.do_action(actions, 0)
    # Rows, menu buttons and menu items have no action of their own: go there with the keyboard.
    name = node.get_name()
    front()
    return reach(name) and xdo('key', 'space') is None


def focus():
    return [(node.get_name() or '', role) for node, role, states in nodes() if states.contains(S.FOCUSED)]


def reach(name):
    """Tab goes from list to list, the arrows go within one."""
    for turn in range(80):
        now = focus()
        if any(found == name for found, _ in now):
            return True
        if any(role == R.LIST_ITEM for _, role in now):
            for way in ('Down', 'Up'):
                for _ in range(12):
                    before = focus()
                    xdo('key', way)
                    time.sleep(0.08)
                    after = focus()
                    if any(found == name for found, _ in after):
                        return True
                    if after == before or not any(role == R.LIST_ITEM for _, role in after):
                        break
        xdo('key', 'Tab')
        time.sleep(0.08)
    return False


def xdo(*words):
    subprocess.run(['xdotool', *words], check=True, timeout=30)


def front():
    """Herdr and Orca open in front, and keys go to the window in front."""
    subprocess.run(['xdotool', 'search', '--onlyvisible', '--name', '^Subyard Veranda$', 'windowactivate', '--sync'],
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=20)


def click(wanted, seconds=20):
    node = until(seconds, lambda: usable(wanted, PRESSED))
    if not node:
        return fail(f'no usable control: {wanted}')
    print(f'press: {node.get_name()}', flush=True)
    if not press(node):
        return fail(f'the control took no press: {wanted}')
    return 0


def fail(why):
    print('UI FAILED: ' + why, flush=True)
    return 1


def menu(button, item):
    place, _, rest = item.partition(' ')
    node = until(20, lambda: usable(button, PRESSED))
    if not node:
        return fail(f'no usable control: {button}')
    # GTK 4.14 offers the actions of the menu on its button, in the order of their names.
    actions = node.get_action_iface()
    names = [Atspi.Action.get_action_name(actions, at) for at in range(actions.get_n_actions())] if actions else []
    print('actions of the button:', names, flush=True)
    for at, name in enumerate(names):
        if name.endswith('do-' + place[1:]):
            return 0 if Atspi.Action.do_action(actions, at) else fail('the action was not done')
    front()
    if click(button):
        return 1
    time.sleep(1)

    def rows():
        # Some versions of GTK give a menu item no name, so its place counts: #0 is the first one.
        found = []
        for node, role, states in nodes():
            if role == R.MENU_ITEM:
                name = next((said for below, _, _ in nodes(node) if (said := words(below).strip())), '')
                found.append((name, states.contains(S.FOCUSED)))
        return found
    found = until(5, rows) or []
    print('items:', [name for name, _ in found], flush=True)
    place, _, item = item.partition(' ')
    at = int(place[1:])
    if at >= len(found) or found[at][0] and not fits(item, found[at][0]):
        xdo('key', 'Escape')
        return fail(f'no menu item: {place} {item}')
    for _ in range(len(found) + 2):
        now = rows()
        if at < len(now) and now[at][1]:
            xdo('key', 'Return')
            return 0
        xdo('key', 'Down')
        time.sleep(0.3)
    print('focus:', rows())
    return fail(f'the menu item took no focus: {item}')


def fill(field, text):
    text = sys.stdin.read().strip() if text == '-' else text
    roles = {R.ENTRY, R.PASSWORD_TEXT, R.TEXT}

    def look():
        for node, role, states in nodes(dialog()):
            if role in roles and states.contains(S.EDITABLE):
                parent = node.get_parent()
                names = [node.get_name() or '', (parent.get_name() or '') if parent else '']
                if field == '*' or any(fits(field, name) for name in names):
                    return node
        return None
    node = until(15, look)
    if not node:
        return fail(f'no field: {field}')

    def inside():
        return '\n'.join(words(one) for one, role, _ in nodes(dialog()) if role in roles)
    try:
        editable = node.get_editable_text_iface()
        if editable and Atspi.EditableText.set_text_contents(editable, text):
            time.sleep(0.5)
            if field == '*' or text in inside():
                print(f'filled: {field}')
                return 0
    except GLib.Error as error:
        print('no direct text:', error)
    front()
    for _ in range(40):
        here = [one for one, role, states in nodes(dialog()) if states.contains(S.FOCUSED) and states.contains(S.EDITABLE)]
        if any(field == '*' or fits(field, name.strip()) for one in here
               for name in (one.get_name() or '', one.get_parent().get_name() or '')):
            break
        xdo('key', 'Tab')
        time.sleep(0.1)
    else:
        return fail(f'the field took no focus: {field}')
    xdo('key', 'ctrl+a')
    subprocess.run(['xdotool', 'type', '--delay', '8', '--file', '-'], input=text.encode(), check=True, timeout=60)
    time.sleep(0.5)
    print(f'filled: {field}')
    return 0


def main():
    what, *rest = sys.argv[1:]
    Atspi.set_timeout(3000, 5000)
    if what == 'text':
        print('\n'.join(lines()))
    elif what == 'wait':
        def look():
            shown = '\n'.join(lines())
            return next((text for text in rest[1:] if text in shown), None)
        found = until(float(rest[0]), look)
        if not found:
            return fail(f'never seen in {rest[0]} s: {rest[1:]}')
        print(f'seen: {found}')
    elif what == 'gone':
        if not until(float(rest[0]), lambda: rest[1] not in '\n'.join(lines())):
            return fail(f'still there: {rest[1]}')
    elif what == 'click':
        return click(rest[0], float(rest[1]) if len(rest) > 1 else 20)
    elif what == 'last':
        shown = dialog()
        found = [node for node, role, states in nodes(shown)
                 if role == R.PUSH_BUTTON and states.contains(S.SENSITIVE)] if shown else []
        if not found:
            return fail('no dialog with a button')
        print(f'press the last one: {found[-1].get_name()}', flush=True)
        return 0 if press(found[-1]) else fail('the control took no press')
    elif what == 'dialog':
        shown = dialog()
        print('\n'.join(lines(shown)) if shown else '(no dialog)')
        return 0 if shown else 1
    elif what == 'menu':
        return menu(*rest)
    elif what == 'fill':
        return fill(*rest)
    elif what == 'key':
        front()
        xdo('key', *rest)
    elif what == 'shot':
        if len(rest) == 1:
            front()
            time.sleep(0.7)
        subprocess.run(['import', '-window', 'root', rest[0]], check=True, timeout=30)
    elif what == 'focus':
        print([words(node) for node, _, states in nodes() if states.contains(S.FOCUSED)])
    return 0


sys.exit(main())
