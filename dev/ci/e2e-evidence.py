#!/usr/bin/env python3
"""Unpack the evidence of one physical lane from its log into a directory for upload.

Usage: e2e-evidence.py LOG DIRECTORY. desktop/wayland-short.py prints its result as one
VERANDA_GTK_SHORT JSON line with base64 logs and screenshots, and the fixture prints its platform
logs as one VERANDA_WAYLAND_LOGS line. This writes result.json without the blobs, logs/ and
screenshots/, and adds a short result to the job summary. Exits 1 when there is no result.
"""
import base64
import json
import os
from pathlib import Path
import re
import sys

NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}")


def write(directory, name, data):
    if not NAME.fullmatch(name):
        return
    directory.mkdir(parents=True, exist_ok=True)
    (directory / name).write_bytes(data)


def main(log, directory):
    result = platform = None
    with open(log, encoding="utf-8", errors="replace") as source:
        for line in source:
            if line.startswith("VERANDA_GTK_SHORT "):
                result = json.loads(line.removeprefix("VERANDA_GTK_SHORT "))
            elif line.startswith("VERANDA_WAYLAND_LOGS "):
                platform = json.loads(line.removeprefix("VERANDA_WAYLAND_LOGS "))
    for name, text in (platform or {}).items():
        write(directory / "logs", name, text.encode())
    if result is None:
        print("e2e-evidence: the lane printed no result", file=sys.stderr)
        return 1
    for key, target in (("private_logs", "logs"), ("screenshots", "screenshots")):
        for name, blob in result.pop(key, {}).items():
            write(directory / target, name, base64.b64decode(blob))
    (directory / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    summary = (f"Result: exit {result.get('original_exit_code')}, stage {result.get('stage')}, "
               f"backend {result.get('backend')}")
    if "failure_type" in result:
        summary += f", failure {result['failure_type']}"
    if "failure_command" in result:
        summary += f": {result['failure_command']}"
    print(summary)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as output:
            output.write(summary + "\n")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("usage: e2e-evidence.py LOG DIRECTORY")
    sys.exit(main(sys.argv[1], Path(sys.argv[2])))
