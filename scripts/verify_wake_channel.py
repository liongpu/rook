#!/usr/bin/env python3
"""Offline byte pins for the worker's bounded native wake boundary."""
import sys
sys.dont_write_bytecode=True
import hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def main():
 if sys.argv[1:]!=['--check']:raise SystemExit('Usage: verify_wake_channel.py --check')
 m=json.loads((R/'build/wake-channel.json').read_text());files=m['source_files_sha256']
 if set(files)!={'crates/rook-channel/Cargo.toml','crates/rook-channel/src/lib.rs','crates/rook-channel/src/macos.rs'}:raise SystemExit('Wake source inventory changed')
 for n,h in files.items():
  if hashlib.sha256((R/n).read_bytes()).hexdigest()!=h:raise SystemExit('Wake source pin mismatch '+n)
 print('3 original bounded wake-channel source pins verified; native release/energy audit remains open')
if __name__=='__main__':main()
