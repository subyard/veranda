#!/usr/bin/env python3
"""Print the lane matrix of .github/workflows/e2e.yml as the GITHUB_OUTPUT line matrix=JSON.

Usage: plan-e2e.py [LANE...]; without lanes, the scheduled ones. Each lane runs
dev/e2e/veranda-short.sh with its desktop/wayland-short.py options against an engine from
dev/engines.json: "current" is the newest, "previous" the oldest, the previous line's .0.
"""
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
LANES = {
    "x11": ("current", ["--x11"]),
    "wayland": ("current", []),
    "x11-previous": ("previous", ["--x11"]),
    "x11-remote-ui": ("current", ["--x11", "--remote", "--ui"]),
    "wayland-ime": ("current", ["--ime"]),
}
SCHEDULED = ["x11", "wayland", "x11-previous"]


def main(names):
    names = list(dict.fromkeys(names or SCHEDULED))
    unknown = [name for name in names if name not in LANES]
    if unknown:
        raise SystemExit(f"unknown lanes: {' '.join(unknown)}; lanes are {' '.join(LANES)}")
    versions = []
    for entry in json.loads((ROOT / "dev" / "engines.json").read_text())["engines"]:
        if not re.fullmatch(r"\d+\.\d+\.\d+", entry["version"]):
            raise SystemExit(f"engine version is not MAJOR.MINOR.PATCH: {entry['version']}")
        versions.append(entry["version"])
    versions.sort(key=lambda version: tuple(map(int, version.split("."))))
    engines = {"current": versions[-1], "previous": versions[0]}
    include = [{"lane": name, "engine": engines[LANES[name][0]], "options": " ".join(LANES[name][1])}
               for name in names]
    print("matrix=" + json.dumps({"include": include}, separators=(",", ":")))


if __name__ == "__main__":
    main(sys.argv[1:])
