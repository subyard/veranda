#!/usr/bin/env python3
"""Short facts from JSON on the standard input. Texts of errors are shown, links and keys never."""
import json
import sys

text = sys.stdin.read()
try:
    value = json.JSONDecoder().raw_decode(text[max(text.find('{'), 0):])[0]
except ValueError:
    print(sys.argv[1] + ': no JSON,', len(text), 'bytes')
    sys.exit(0)
kind = sys.argv[1]
if kind == 'resources':
    print('resource.list: running', value.get('running'),
          [(r['name'], r.get('selected'), r.get('state'), (r.get('client') or {}).get('endpoint'))
           for r in value.get('resources', []) if r['name'] in ('herdr', 'orca')], value.get('ERROR') or '')
elif kind == 'access':
    print('access.list:', [(c.get('label'), c.get('status')) for c in value.get('computers', [])],
          'other keys', value.get('otherKeys'), value.get('ERROR') or '')
elif kind == 'machines':
    for m in value.get('machines', []):
        print('hc:', m['name'], m['state'], (m.get('id') or '-')[:6], '|', m.get('why'))
    print('hc lists', len(value.get('machines', [])))
elif kind == 'orca':
    print('orca:', value.get('ok'), [e.get('name') for e in (value.get('result') or {}).get('environments', [])])
else:
    result, error = value.get('result') or {}, value.get('error') or {}
    print(kind + ': ok', value.get('ok'), '| code', error.get('code'), '| message', error.get('message'),
          '| updatedExisting', result.get('updatedExisting'), '| reachable', (result.get('runtime') or {}).get('reachable'))
