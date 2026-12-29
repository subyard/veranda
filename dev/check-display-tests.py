#!/usr/bin/env python3
"""Check that native.yml runs every display test. `cargo test` skips these tests, so one that is in no
list never runs; a listed name without a test passes there without running anything."""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parent.parent
TEST = re.compile(r"#\[ignore([^\n]*)\]\s*(?:#\[[^\n]*\]\s*)*fn (\w+)\(")
LISTED = re.compile(r"^ *(?:\w+::)*(\w+)(?: \\|; do)$", re.M)


def display_tests():
    for folder in ("desktop/src", "measurement/src"):
        for path in (ROOT / folder).rglob("*.rs"):
            for reason, name in TEST.findall(path.read_text(encoding="utf-8")):
                if "display" in reason or path.name == "window_tests.rs" or path.parent.name == "window":
                    yield name


def main():
    tests = set(display_tests())
    lines = LISTED.findall((ROOT / ".github/workflows/native.yml").read_text(encoding="utf-8"))
    listed = set(lines)
    errors = [f"{test} is in no list of native.yml" for test in sorted(tests - listed)]
    errors += [f"native.yml lists {test}, which is no display test" for test in sorted(listed - tests)]
    errors += [f"native.yml lists {test} twice" for test in sorted(listed) if lines.count(test) > 1]
    for error in errors:
        print(f"::error::{error}")
    print(f"{len(tests)} display tests")
    return bool(errors) or not tests


if __name__ == "__main__":
    sys.exit(main())
