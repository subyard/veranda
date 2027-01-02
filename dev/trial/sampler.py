#!/usr/bin/env python3
"""sampler.py ACCOUNT FILE: notes each program of Herdr and Orca that an account starts, until /var/tmp/stop exists."""
import os
import pwd
import sys
import time

uid, seen, start = pwd.getpwnam(sys.argv[1]).pw_uid, set(), time.monotonic()
with open(sys.argv[2], 'w', buffering=1) as out:
    while not os.path.exists('/var/tmp/stop') and time.monotonic() - start < 900:
        for pid in filter(str.isdigit, os.listdir('/proc')):
            try:
                if os.stat('/proc/' + pid).st_uid != uid:
                    continue
                with open(f'/proc/{pid}/cmdline', 'rb') as source:
                    line = source.read().replace(b'\0', b' ').decode(errors='replace')
            except OSError:
                continue
            if (pid, line) in seen:
                continue
            seen.add((pid, line))
            if any(word in line.lower() for word in ('herdr', 'orca', '/hc ')) and 'ui.py' not in line:
                out.write(f'{time.monotonic() - start:6.1f} {line[:180]}\n')
        time.sleep(0.1)
