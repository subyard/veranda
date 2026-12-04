#!/usr/bin/env python3
"""Print GUI and remote matrices for .github/workflows/e2e.yml as GITHUB_OUTPUT lines.

Usage: plan-e2e.py [LANE...]; without lanes, the default ones. GUI lanes run
dev/e2e/veranda-short.sh; release-gui runs veranda-release-gui.py --admission; remote runs dev/e2e/veranda-remote.sh on the current and previous engines.
In dev/engines.json, "current" is the newest and "previous" the oldest locked release.
"""
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
LANES = {
    "release-gui": ("current", []),
    "remote": ("current", []),
    "x11": ("current", ["--x11"]),
    "wayland": ("current", []),
    "x11-previous": ("previous", ["--x11"]),
    "x11-remote-ui": ("current", ["--x11", "--remote", "--ui"]),
    "wayland-ime": ("current", ["--ime"]),
}
DEFAULT = ["x11", "wayland", "x11-previous", "remote", "release-gui"]


def main(names):
    names = list(dict.fromkeys(names or DEFAULT))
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
    include = []
    for name in names:
        include.append({"lane": name, "engine": engines[LANES[name][0]], "options": " ".join(LANES[name][1])})
        if name == "remote" and engines["previous"] != engines["current"]:
            include.append({"lane": "remote-previous", "engine": engines["previous"], "options": ""})
    for output, remote in (("matrix", False), ("remote", True)):
        rows = [row for row in include if (row["lane"] in ("remote", "remote-previous")) == remote]
        print(output + "=" + json.dumps({"include": rows}, separators=(",", ":")))


if __name__ == "__main__":
    main(sys.argv[1:])
