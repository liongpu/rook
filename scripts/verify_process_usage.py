#!/usr/bin/env python3
"""Offline byte pins for the original broker's native usage boundary."""
import sys
sys.dont_write_bytecode=True
import hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def main():
 if sys.argv[1:]!=['--check']:raise SystemExit('Usage: verify_process_usage.py --check')
 m=json.loads((R/'build/process-usage.json').read_text());files=m['source_files_sha256']
 if set(files)!={'crates/rook-process/Cargo.toml','crates/rook-process/src/lib.rs','crates/rook-process/src/macos.rs','crates/rook-process/src/linux.rs','crates/rook-process/src/windows.rs'}:raise SystemExit('Native usage source inventory changed')
 for n,expected in files.items():
  if hashlib.sha256((R/n).read_bytes()).hexdigest()!=expected:raise SystemExit('Native usage source pin mismatch '+n)
 print('5 native process usage source pins verified (macOS, Linux, Windows)')
if __name__=='__main__':main()
