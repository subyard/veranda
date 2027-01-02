#!/usr/bin/env python3
"""Passes lines on without links, keys and tokens."""
import re
import sys

RULES = [(re.compile(rb'orca://[^\s"\'<>]*'), b'orca://(masked)'),
         (re.compile(rb'AAAA[A-Za-z0-9+/=]{20,}'), b'(masked)'),
         (re.compile(rb'-----BEGIN[^-]*PRIVATE KEY-----.*'), b'(masked)'),
         (re.compile(rb'("(?:token|pairingCode|deviceToken|secret|publicKey|publicKeyB64|qr|url)"\s*:\s*")[^"]*'),
          rb'\1(masked)'),
         (re.compile(rb'(--pairing-code[= ])\S+'), rb'\1(masked)')]
for line in sys.stdin.buffer:
    for rule, text in RULES:
        line = rule.sub(text, line)
    sys.stdout.buffer.write(line)
    sys.stdout.buffer.flush()
