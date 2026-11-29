#!/usr/bin/env python3
"""Check relative links in tracked and untracked Markdown files: the target exists and, for a
Markdown target, the #anchor names one of its headings. Reports every broken link."""
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
LINK = re.compile(r"\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE = re.compile(r"^\s*(```|~~~)")


def slug(heading):
    return re.sub(r"[^\w\- ]", "", heading.strip().lower()).replace(" ", "-")


def anchors(path):
    found, fenced = set(), False
    for line in path.read_text(encoding="utf-8").splitlines():
        if FENCE.match(line):
            fenced = not fenced
        elif not fenced and line.startswith("#"):
            found.add(slug(line.lstrip("#")))
    return found


def main():
    listed = subprocess.check_output(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "*.md"],
                                     cwd=ROOT, text=True).split("\0")
    broken = 0
    for name in filter(None, listed):
        source = ROOT / name
        if not source.is_file():
            continue
        fenced = False
        for number, line in enumerate(source.read_text(encoding="utf-8").splitlines(), 1):
            if FENCE.match(line):
                fenced = not fenced
                continue
            if fenced:
                continue
            for target in LINK.findall(line):
                if re.match(r"[a-z][a-z0-9+.-]*:", target):
                    continue
                path, _, anchor = target.partition("#")
                resolved = (source.parent / path).resolve() if path else source
                problem = None
                if not resolved.exists() or ROOT not in [resolved, *resolved.parents]:
                    problem = "target does not exist in the repository"
                elif anchor and resolved.suffix == ".md" and anchor not in anchors(resolved):
                    problem = f"no heading for #{anchor}"
                if problem:
                    broken += 1
                    print(f"::error file={name},line={number}::broken link {target}: {problem}")
    return 1 if broken else 0


if __name__ == "__main__":
    sys.exit(main())
