#!/usr/bin/env python3
"""Download the Subyard engines locked in dev/engines.json and print VERSION=PATH per engine.

Each engine is the release runtime archive subyard-VERSION-linux-ARCH.tar.gz, verified against
the SHA-256 in the lock file and extracted once into .build/engines/VERSION-linux-ARCH-DIGEST/. PATH is
its bin/yard, which serves `yard rpc --stdio` without setup (docs/decisions.md#testing).
"""
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import sys
import tarfile
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
ARCHES = {"x86_64": "amd64", "aarch64": "arm64"}


def fetch(repository, version, arch, expected, store):
    # The digest in the name re-verifies a cached engine when the lock changes.
    target = store / f"{version}-linux-{arch}-{expected[:16]}"
    engine = target / "bin" / "yard"
    if engine.is_file():
        return engine
    name = f"subyard-{version}-linux-{arch}.tar.gz"
    url = f"https://github.com/{repository}/releases/download/v{version}/{name}"
    store.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=store) as temporary:
        archive = Path(temporary) / name
        with urllib.request.urlopen(url, timeout=120) as response, open(archive, "wb") as output:
            shutil.copyfileobj(response, output)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if digest != expected:
            raise SystemExit(f"{name}: SHA-256 {digest} does not match the lock file")
        extracted = Path(temporary) / "engine"
        with tarfile.open(archive) as tar:
            tar.extractall(extracted, filter="data")
        found = [path.parent.parent for path in extracted.rglob("bin/yard") if path.is_file()]
        if len(found) != 1:
            raise SystemExit(f"{name}: expected one bin/yard, found {len(found)}")
        try:
            found[0].rename(target)
        except OSError:
            # Another run extracted the same verified archive first.
            if not engine.is_file():
                raise
    return engine


def main():
    arch = ARCHES.get(platform.machine())
    if sys.platform != "linux" or arch is None:
        raise SystemExit(f"released engines exist for Linux amd64 and arm64, not {sys.platform} {platform.machine()}")
    lock = json.loads((ROOT / "dev" / "engines.json").read_text())
    store = ROOT / ".build" / "engines"
    for entry in lock["engines"]:
        engine = fetch(lock["repository"], entry["version"], arch, entry["sha256"][f"linux-{arch}"], store)
        print(f"{entry['version']}={engine}")


if __name__ == "__main__":
    main()
