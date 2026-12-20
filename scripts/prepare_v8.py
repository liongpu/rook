#!/usr/bin/env python3
"""Fetch an upstream V8 archive and verify the pinned digest before building."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
manifest = json.loads((root / "build/v8-artifacts.json").read_text())
target = "aarch64-apple-darwin" if (platform.system(), platform.machine()) == ("Darwin", "arm64") else None
if target not in manifest["artifacts"]:
    raise SystemExit("No verified V8 artifact pinned for this host yet.")
artifact = manifest["artifacts"][target]
directory = root / "target/verified-v8"
directory.mkdir(parents=True, exist_ok=True)
path = directory / artifact["filename"]


def valid(candidate):
    if not candidate.is_file() or candidate.stat().st_size != artifact["bytes"]:
        return False
    with candidate.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest() == artifact["sha256"]


if not valid(path):
    temporary = path.with_suffix(".download")
    try:
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error", "--retry", "2", "--max-time", "120", "--output", str(temporary), artifact["url"]], check=True, timeout=150)
        if not valid(temporary):
            raise SystemExit("V8 archive digest/size mismatch; refusing to build.")
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)
print(path)
print(f"Verified V8 {manifest['crate_version']} / {target}", file=sys.stderr)
