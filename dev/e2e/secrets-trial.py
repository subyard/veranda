#!/usr/bin/env python3
"""Compares what a disposable Subyard host stored with the files that were sent, without showing either.

Usage, as root: secrets-trial.py HOME stored NAME FILE | count NAME | connection FILE APP INSTALLATION | leaks FILE...
"""
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def same(left, right):
    return hashlib.sha256(left).digest() == hashlib.sha256(right).digest()


def revisions(keys):
    """Every encrypted revision of the ledger, without its value."""
    found = {}
    for path in keys.rglob("*"):
        if ".git" in path.parts or path.is_symlink() or not path.is_file():
            continue
        try:
            value = json.loads(path.read_bytes())
        except ValueError:
            continue
        if isinstance(value, dict) and "credentialId" in value and "revisionId" in value:
            found[value["revisionId"]] = (path, value)
    return found


def of_name(keys, name):
    chosen = [entry for entry in revisions(keys).values() if entry[1]["label"] == name]
    parents = {parent for _, value in chosen for parent in value["parents"] or ()}
    heads = [entry for entry in chosen if entry[1]["revisionId"] not in parents and entry[1]["state"] == "active"]
    print(f"ledger {name}: secrets {len({value['credentialId'] for _, value in chosen})} "
          f"revisions {len(chosen)} active heads {len(heads)}")
    return heads


def decrypt(home, path):
    sops = next(path for path in home.rglob("bin/sops") if path.is_file())
    identities = [file.read_text() for file in (home / ".config/subyard/keys/identity").glob("age*.txt")]
    result = subprocess.run([sops, "decrypt", "--input-type", "json", "--output-type", "json", path],
                            env={"SOPS_AGE_KEY": "\n".join(identities), "PATH": os.environ["PATH"],
                                 "HOME": "/nonexistent"},
                            capture_output=True, check=False)
    if result.returncode != 0:
        sys.exit(f"FAIL the revision cannot be decrypted, {len(identities)} identities")
    return json.loads(result.stdout)["payload"]


def public(key):
    with tempfile.NamedTemporaryFile() as file:
        file.write(key)
        file.flush()
        result = subprocess.run(["openssl", "pkey", "-in", file.name, "-pubout"], capture_output=True, check=False)
    return result.stdout if result.returncode == 0 else None


def report(name, passed):
    print(f"{'PASS' if passed else 'FAIL'} {name}")
    return 0 if passed else 1


def stored(home, keys, name, file):
    sent = Path(file).read_bytes()
    heads = of_name(keys, name)
    if len(heads) != 1:
        return report(f"{name}: one current value", False)
    payload = decrypt(home, heads[0][0]).encode()
    forms = {"as text": payload}
    try:
        forms["as base64"] = base64.b64decode(payload, validate=True)
    except ValueError:
        pass
    fits = [form for form, value in forms.items() if same(value, sent)]
    print("stored", fits or "differently", "sent bytes", len(sent),
          "stored bytes", {form: len(value) for form, value in forms.items()})
    return report(f"{name}: the host has exactly the sent bytes", bool(fits))


def connection(home, sent, *numbers):
    sent = Path(sent).read_bytes()
    file = home / ".config/subyard/generated/github/connection.json"
    if not file.is_file():
        return report("the host has the connection", False)
    value = json.loads(file.read_bytes())
    key = value["private_key"].encode()
    print("mode", oct(file.stat().st_mode & 0o777), "key as sent", same(key, sent),
          "key as sent except for the last line break", same(key.rstrip(b"\n"), sent.rstrip(b"\n")))
    fields = [str(value["settings"][name]) for name in ("app_id", "installation_id")]
    return (report("the host uses the sent key", public(key) is not None and public(key) == public(sent))
            | report("the host has both numbers", fields == list(numbers)))


def leaks(home, *files):
    desk = Path(files[0]).parent.parent
    places = [home, "/tmp", "/var/log", "/root", "/opt/trial", desk / "store", desk / "logs"]
    journal = subprocess.run(["journalctl", "--no-pager", "-o", "cat"], capture_output=True, check=False).stdout
    wrong = 0
    for file in files:
        lines = [line for line in Path(file).read_bytes().split(b"\n") if len(line) > 20 and b"KEY-----" not in line]
        with tempfile.NamedTemporaryFile("wb") as pattern:
            pattern.write(b"\n".join(lines))
            pattern.flush()
            result = subprocess.run(["grep", "-rlFs", "--devices=skip", f"--exclude={Path(pattern.name).name}",
                                     "--exclude-dir=storage", "-f", pattern.name, *places],
                                    capture_output=True, text=True, check=False)
        found = [path for path in result.stdout.splitlines() if not path.endswith(("generated/github/connection.json", "values/local"))]
        for path in found:
            print("found in", path)
        wrong |= report(f"{Path(file).name}: in no other file and no log",
                        not found and not any(line in journal for line in lines))
    return wrong


def main(home, command, *rest):
    home = Path(home)
    keys = home / ".config/subyard/keys"
    if command == "stored":
        return stored(home, keys, *rest)
    if command == "count":
        of_name(keys, *rest)
        return 0
    return {"connection": connection, "leaks": leaks}[command](home, *rest)


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
