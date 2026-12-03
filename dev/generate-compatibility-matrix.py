#!/usr/bin/env python3
"""Generate Veranda's supported revision columns from published vocabulary metadata."""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    policy = json.loads((ROOT / 'compatibility.json').read_text())
    manifest = json.loads((ROOT / 'contract/yard-rpc/v1/vocabulary.json').read_text())
    columns = []
    for revision in range(policy['contract']['minimumRevision'], manifest['revision'] + 1):
        column = {'revision': revision}
        for section in ('capabilities', 'methods', 'errorCodes', 'events'):
            entries = manifest[section]
            column[section] = {
                name: {'since': metadata['since'], 'deprecated': metadata.get('deprecated')}
                for name, entry in entries.items()
                for metadata in [manifest['capabilities'][entry['capability']] if section == 'methods' else entry]
                if metadata['since'] <= revision
            }
        columns.append(column)
    result = json.dumps({'productVersion': policy['productVersion'], 'revisions': columns}, indent=2) + '\n'
    output = ROOT / 'contract/matrix.json'
    if args.check:
        if not output.exists() or output.read_text() != result:
            raise SystemExit('Compatibility matrix is stale; run python3 dev/generate-compatibility-matrix.py')
    else:
        output.write_text(result)


if __name__ == '__main__':
    main()
