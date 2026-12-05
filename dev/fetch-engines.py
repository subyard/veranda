#!/usr/bin/env python3
"""Download the Subyard engines locked in dev/engines.json and print VERSION=PATH per engine.

Each engine is the release runtime archive subyard-VERSION-linux-ARCH.tar.gz, verified against
the SHA-256 in the lock file and extracted once into .build/engines/VERSION-linux-ARCH-DIGEST/. PATH is
its bin/yard, which serves `yard rpc --stdio` without setup (docs/decisions.md#testing).

`--release VERSION DIR` stages what a physical lane installs instead: the locked archive of
VERSION (including the separate refusedEngine fixture) with its `.sha256`, `.manifest.json` and `.provenance.json`, the release installer
`subyard-install-runtime-release.sh`, and the archive extracted to DIR/runtime. DIR must not
exist. The installer must equal the archive's scripts/install-runtime-release.sh, so the lock
digest covers it too. Prints DIR/runtime/bin/yard-engine.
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
        download(url, archive)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if digest != expected:
            raise SystemExit(f"{name}: SHA-256 {digest} does not match the lock file")
        found = extract_runtime(archive, Path(temporary) / "engine", name)
        try:
            found.rename(target)
        except OSError:
            # Another run extracted the same verified archive first.
            if not engine.is_file():
                raise
    return engine


def download(url, target):
    with urllib.request.urlopen(url, timeout=120) as response, open(target, "wb") as output:
        shutil.copyfileobj(response, output)


def extract_runtime(archive, extracted, name):
    with tarfile.open(archive) as tar:
        tar.extractall(extracted, filter="data")
    found = [path.parent.parent for path in extracted.rglob("bin/yard") if path.is_file()]
    if len(found) != 1:
        raise SystemExit(f"{name}: expected one bin/yard, found {len(found)}")
    return found[0]


def release(repository, version, arch, expected, directory):
    """Stage the locked release assets of VERSION for the release installer."""
    name = f"subyard-{version}-linux-{arch}.tar.gz"
    installer = "subyard-install-runtime-release.sh"
    base = f"https://github.com/{repository}/releases/download/v{version}/"
    try:
        directory.mkdir(mode=0o700)
    except FileExistsError:
        raise SystemExit(f"{directory} already exists") from None
    for asset in (name, *(name + suffix for suffix in (".sha256", ".manifest.json", ".provenance.json")), installer):
        download(base + asset, directory / asset)
        (directory / asset).chmod(0o600)
    archive = directory / name
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    if digest != expected:
        raise SystemExit(f"{name}: SHA-256 {digest} does not match the lock file")
    if (directory / (name + ".sha256")).read_text().split() != [digest, name]:
        raise SystemExit(f"{name}.sha256 does not name the locked archive")
    with tempfile.TemporaryDirectory(dir=directory) as temporary:
        extract_runtime(archive, Path(temporary), name).rename(directory / "runtime")
    runtime = directory / "runtime"
    if (runtime / "scripts" / "install-runtime-release.sh").read_bytes() != (directory / installer).read_bytes():
        raise SystemExit(f"{installer} differs from the one in {name}")
    engine = runtime / "bin" / "yard-engine"
    if not engine.is_file() or engine.is_symlink():
        raise SystemExit(f"{name}: bin/yard-engine is missing")
    return engine


def main():
    arch = ARCHES.get(platform.machine())
    if sys.platform != "linux" or arch is None:
        raise SystemExit(f"released engines exist for Linux amd64 and arm64, not {sys.platform} {platform.machine()}")
    lock = json.loads((ROOT / "dev" / "engines.json").read_text())
    if sys.argv[1:2] == ["--release"]:
        if len(sys.argv) != 4:
            raise SystemExit("usage: fetch-engines.py [--release VERSION DIR]")
        version, directory = sys.argv[2], Path(sys.argv[3]).absolute()
        entries = [entry for entry in [*lock["engines"], *([lock["refusedEngine"]] if "refusedEngine" in lock else [])]
                   if entry["version"] == version]
        if len(entries) != 1:
            raise SystemExit(f"{version} is not an engine in dev/engines.json")
        print(release(lock["repository"], version, arch, entries[0]["sha256"][f"linux-{arch}"], directory))
        return
    if len(sys.argv) != 1:
        raise SystemExit("usage: fetch-engines.py [--release VERSION DIR]")
    store = ROOT / ".build" / "engines"
    for entry in lock["engines"]:
        engine = fetch(lock["repository"], entry["version"], arch, entry["sha256"][f"linux-{arch}"], store)
        print(f"{entry['version']}={engine}")


if __name__ == "__main__":
    main()
