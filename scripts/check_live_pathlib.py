#!/usr/bin/env python3
"""Opt-in HTTPS navigation, layout, local MutationObserver and PNG checks."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import sys
import time

sys.dont_write_bytecode = True

from check_layout_style_sharing import make_client
from png_capture import capture_png, decode_png

URL = "https://docs.python.org/3/library/pathlib.html"
TARGET = r"dt#pathlib\.Path"
READY = "#rook-observed-result:not([hidden])"
ARM = """(() => {
  const target = document.getElementById("pathlib.Path");
  const output = document.createElement("p");
  output.id = "rook-observed-result";
  output.setAttribute("hidden", "");
  target.parentNode.insertBefore(output, target.nextSibling);
  const observer = new MutationObserver(records => {
    if (records.length !== 1 || records[0].oldValue !== null) return;
    output.textContent = target.textContent.trim();
    output.removeAttribute("hidden");
    observer.disconnect();
  });
  observer.observe(target, {attributeFilter:["data-rook-qa"], attributeOldValue:true});
  setTimeout(() => target.setAttribute("data-rook-qa", "observed"), 35);
  return true;
})()"""


def require(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def check(tool, row, paint, output):
    enabled = row["scripting_enabled"]
    sid = tool("session_create", scripting_enabled=enabled, capture_snapshot=False)["session"]
    try:
        start = time.monotonic()
        try:
            page = tool("navigate", sid, url=URL, capture_snapshot=False)["page"]
        finally:
            row["navigate_ms"] = (time.monotonic() - start) * 1000
        row.update({k: page.get(k) for k in ("http_status", "document_complete", "realm_valid",
                                            "execution_us", "warnings", "error")})
        require(page["http_status"] == 200 and page["document_complete"] and page["realm_valid"],
                page.get("error") or "Incomplete page")
        original = json.loads(tool("extract", sid, selector=TARGET)["page"]["result"])
        require(len(original) == 1 and "class pathlib.Path(" in original[0], original)
        row["original"] = original[0].strip()
        if not enabled:
            return
        row["armed"] = tool("evaluate", sid, source=ARM, capture_snapshot=False)["page"]["result"]
        require(row["armed"] == "true", row["armed"])
        row["wait"] = tool("wait", sid, selector=READY, timeout_ms=1200)["condition_met"]
        require(row["wait"], "No observer delivery")
        row["extract"] = json.loads(tool("extract", sid, selector=READY)["page"]["result"])
        require(row["extract"] == [row["original"]], row["extract"])
        row["workflow_ok"] = True
        source = "JSON.stringify([document.body.scrollHeight,document.querySelectorAll('.copybutton').length])"
        row["geometry"] = json.loads(tool("evaluate", sid, source=source, capture_snapshot=False)["page"]["result"])
        require(row["geometry"][0] > 720 and row["geometry"][1] > 0, row["geometry"])
        if paint:
            frame, data = capture_png(tool, sid)
            decoded = decode_png(data, frame, reconstruct=True)
            row["png"] = [decoded["width"], decoded["height"], hashlib.sha256(data).hexdigest()]
            require(row["png"][:2] == [1280, 720], row["png"])
            # Sample the red channel to reject blank white or solid fallback frames.
            row["red_levels"] = len(set(decoded["rgba"][::4]))
            require(row["red_levels"] > 1, "Solid fallback frame")
            image = output.with_suffix(".png")
            image.parent.mkdir(parents=True, exist_ok=True)
            image.write_bytes(data)
    finally:
        tool("session_close", sid)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--paint", action="store_true")
    args = parser.parse_args()
    binary = args.rook.resolve()
    files = (binary, binary.with_name("rook-worker"), Path(__file__))

    def pins():
        return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files}

    report = dict(url=URL, created_utc=datetime.now(timezone.utc).isoformat(),
                  sha256=pins(), rows=[], paint=args.paint)
    client, tool = make_client(binary)
    try:
        client.initialize()
        for enabled in (True, False, True):
            row = dict(scripting_enabled=enabled)
            report["rows"].append(row)
            try:
                check(tool, row, args.paint, args.output)
                row["ok"] = True
            except Exception as error:
                row.update(ok=False, failure=str(error)[:1200])
            print(json.dumps(row, ensure_ascii=False), flush=True)
    finally:
        client.close()
        report.update(exit_code=client.proc.returncode, inputs_unchanged=pins() == report["sha256"])
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n")
    require(report["inputs_unchanged"] and report["exit_code"] == 0 and
            all(row["ok"] for row in report["rows"]), "See live pathlib report")


if __name__ == "__main__":
    main()
