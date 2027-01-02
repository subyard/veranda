#!/usr/bin/env python3
"""Check that contract/yard-rpc/v1 equals api/yard-rpc/v1 of Subyard at the ref in dev/engines.json.

The source archive of the pinned ref supplies the published contract tree. Every differing, missing and extra file is reported.
"""
import argparse
import io
import json
from pathlib import Path
import sys
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
MIRROR = ROOT / "contract" / "yard-rpc" / "v1"
SOURCE = "api/yard-rpc/v1/"


def main():
    # Help and unknown arguments end here, before the download.
    argparse.ArgumentParser(description=__doc__).parse_args()
    lock = json.loads((ROOT / "dev" / "engines.json").read_text())
    ref = lock["contract"]["ref"]
    url = f"https://codeload.github.com/{lock['repository']}/tar.gz/{ref}"
    with urllib.request.urlopen(url, timeout=120) as response:
        archive = response.read()
    upstream = {}
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        for member in tar.getmembers():
            _, _, path = member.name.partition("/")
            if member.isfile() and path.startswith(SOURCE):
                upstream[path[len(SOURCE):]] = tar.extractfile(member).read()
    if not upstream:
        raise SystemExit(f"{SOURCE} not found in {lock['repository']}@{ref}")
    local = {str(path.relative_to(MIRROR)): path.read_bytes() for path in MIRROR.rglob("*") if path.is_file()}
    problems = [f"missing {name}" for name in sorted(upstream.keys() - local.keys())]
    problems += [f"extra {name}" for name in sorted(local.keys() - upstream.keys())]
    problems += [f"differs {name}" for name in sorted(upstream.keys() & local.keys()) if upstream[name] != local[name]]
    for problem in problems:
        print(f"contract/yard-rpc/v1: {problem} (Subyard {ref})", file=sys.stderr)
    if problems:
        return 1
    print(f"contract/yard-rpc/v1 matches Subyard {ref} ({len(local)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
