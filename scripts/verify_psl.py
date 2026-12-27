#!/usr/bin/env python3
"""Offline immutable PSL data/notice gate; no fetch during a build."""
import sys
sys.dont_write_bytecode=True
import hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def main():
 d=json.loads((R/'build/public-suffix.json').read_text())
 if len(d['revision'])!=40:raise SystemExit('Invalid immutable PSL revision')
 for n,x in d['files'].items():
  p=R/n;data=p.read_bytes()
  if len(data)!=x['bytes'] or hashlib.sha256(data).hexdigest()!=x['sha256']:raise SystemExit('PSL digest mismatch: '+n)
 data=(R/'crates/rook-net/data/public_suffix_list.dat').read_text();rules=[s for s in data.splitlines() if s and not s.startswith('//')]
 if not 9000<=len(rules)<=20000 or '// ===BEGIN ICANN DOMAINS===' not in data or '// ===BEGIN PRIVATE DOMAINS===' not in data:raise SystemExit('Invalid complete PSL source')
 if len(set(rules))!=len(rules):raise SystemExit('Duplicate PSL rule')
 print(f'{len(rules)} immutable ICANN/private PSL rules and MPL2 notice verified')
if __name__=='__main__':main()
