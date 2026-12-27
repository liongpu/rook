#!/usr/bin/env python3
"""Generate bounded lookup tables from pinned Unicode 17 input files."""
import argparse
import hashlib
import json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]


def require(ok,message):
    if not ok: raise SystemExit(message)


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--check',action='store_true');args=parser.parse_args()
    manifest=json.loads((ROOT/'build/unicode-editing.json').read_text())
    for name,meta in manifest['inputs'].items():
        raw=(ROOT/name).read_bytes()
        require(len(raw)==meta['bytes'] and hashlib.sha256(raw).hexdigest()==meta['sha256'],'Unicode source pin mismatch: '+name)
    props={name:[] for name in ['Emoji','Emoji_Modifier_Base','Mark']}
    for name in ['emoji-data.txt','DerivedGeneralCategory.txt']:
        for line in (ROOT/'crates/rook-dom/data'/name).read_text().splitlines():
            record=line.partition('#')[0].strip()
            if not record: continue
            code,prop=[x.strip() for x in record.split(';')]
            if prop in ['Mn','Mc','Me']: prop='Mark'
            if prop not in props: continue
            parts=code.split('..');start=int(parts[0],16);end=int(parts[-1],16)
            require(0<=start<=end<=0x10ffff,'Invalid Unicode range')
            props[prop].append((start,end))
    output='// Generated from Unicode 17.0.0; do not edit. Unicode License V3.\n// Pins: build/unicode-editing.json; notice: licenses/UNICODE-LICENSE-V3.txt\n'
    for name,ranges in props.items():
        merged=[]
        for start,end in sorted(ranges):
            if merged and start<=merged[-1][1]+1: merged[-1]=(merged[-1][0],max(end,merged[-1][1]))
            else: merged.append((start,end))
        require(bool(merged),'Empty Unicode property: '+name)
        output+='#[rustfmt::skip]\npub(super) const '+name.upper()+': &[(u32,u32)] = &[\n'
        output+=''.join(f'    (0x{start:X},0x{end:X}),\n' for start,end in merged)+'];\n'
    path=ROOT/manifest['generated_path']
    if args.check: require(path.read_text()==output,'Generated Unicode editing table differs')
    else: path.write_text(output)
    print('Pinned Unicode editing properties verified' if args.check else 'Generated Unicode editing properties')


if __name__=='__main__':main()
