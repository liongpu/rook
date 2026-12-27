#!/usr/bin/env python3
"""Check frozen event paths, slot traversal, and closed-root retargeting."""
import argparse
import json
from pathlib import Path

from check_animation_frames import rook_tool
from check_svg_paint import capture
from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require

FIXTURE = "shadow-events.html"
POINT_TRACE = "point-button|point-button|true|true/point|point|2|false|false"

PROBE = r"""JSON.stringify((() => {
  const body = document.body;
  const label = node => node === null ? null : node === document ? "document"
    : node === window ? "window" : node === body ? "body"
    : node === document.documentElement ? "html"
    : node instanceof ShadowRoot ? node.host.id + "-root" : node.id;
  const trace = event => [label(event.currentTarget), label(event.target), event.eventPhase,
    event.composedPath().map(label)];
  const observe = (type, nodes, fn, capture=false) => {
    for (const node of nodes) node.addEventListener(type, fn, {once:true, capture});
  };

  const openHost = byId("open-host");
  const leaf = openTree.getElementById("open-leaf"), wrapper = openTree.getElementById("open-wrapper");
  const exposed = [];
  const detail = {fixture:true};
  const publicEvent = new CustomEvent("open-public", {composed:true, bubbles:false, detail});
  observe("open-public", [document,openHost,openTree,wrapper,leaf], e => exposed.push(trace(e)), true);
  observe("open-public", [document,openHost,openTree,wrapper,leaf], e => exposed.push(trace(e)));
  leaf.dispatchEvent(publicEvent);
  const open = {steps:exposed, detail:publicEvent.detail===detail,
    after:[label(publicEvent.target),publicEvent.eventPhase,publicEvent.composedPath()]};

  const slotHost = byId("slot-host"), light = byId("light");
  const slot = slots.getElementById("content-slot"), slotWrapper = slots.getElementById("slot-wrapper");
  const assigned = [];
  observe("light-slot", [light,slot,slotWrapper,slots,slotHost,document,window],
    e => assigned.push(trace(e)));
  light.dispatchEvent(new Event("light-slot", {composed:false,bubbles:true}));

  const nestedHost = byId("nested-host");
  const innerHost = nested.getElementById("inner-host"), innerLight = nested.getElementById("inner-light");
  const innerSlot = inner.getElementById("inner-slot");
  const crossed = [];
  observe("nested", [innerLight,innerSlot,inner,innerHost,nested,nestedHost,document],
    e => crossed.push(trace(e)));
  innerLight.dispatchEvent(new Event("nested", {composed:true,bubbles:true}));

  const source = point.getElementById("point-button"), other = point.getElementById("point-other");
  const pointHost = byId("point");
  const related = [];
  const over = new MouseEvent("mouseover", {relatedTarget:other,composed:true,bubbles:true});
  observe("mouseover", [source,point,pointHost,document],
    e => related.push([label(e.currentTarget),label(e.target),label(e.relatedTarget)]));
  source.dispatchEvent(over);
  const relatedResult = {steps:related,
    after:[label(over.target),label(over.relatedTarget),over.composedPath()]};

  const outward = [];
  const outwardEvent = new FocusEvent("focusin", {relatedTarget:other,composed:true,bubbles:true});
  observe("focusin", [openHost,document], e => outward.push(
    [label(e.currentTarget),label(e.target),label(e.relatedTarget)]));
  leaf.dispatchEvent(outwardEvent);
  const outwardResult = {steps:outward,
    after:[label(outwardEvent.target),label(outwardEvent.relatedTarget)]};

  const localEvent = new Event("local",{composed:false,bubbles:true});
  const local = [];
  observe("local", [source,point,pointHost], e => local.push(trace(e)));
  source.dispatchEvent(localEvent);
  const localResult = {steps:local, after:[label(localEvent.target),localEvent.composedPath()]};

  const moving = movement.getElementById("moving"), movementHost=byId("movement-host");
  const frozen = [];
  document.addEventListener("move", e => {body.appendChild(moving);frozen.push(trace(e));},
    {capture:true,once:true});
  observe("move", [movement,movementHost,document], e => frozen.push(trace(e)));
  const moveEvent = new Event("move",{composed:true,bubbles:true});
  moving.dispatchEvent(moveEvent);
  const frozenResult = {steps:frozen, moved:moving.parentNode===body,
    after:[label(moveEvent.target),moveEvent.composedPath()]};

  const prototype = Object.getOwnPropertyDescriptor(Array.prototype, "0");
  let indexedSetterCalls = 0, visibleOutside = false;
  pointHost.addEventListener("prototype", e => {
    visibleOutside = e.target === pointHost && e.composedPath()[0] === pointHost;
  }, {once:true});
  try {
    Object.defineProperty(Array.prototype, "0", {
      configurable:true, set(){indexedSetterCalls++;}
    });
    source.dispatchEvent(new Event("prototype", {bubbles:true,composed:true}));
  } finally {
    if (prototype) Object.defineProperty(Array.prototype, "0", prototype);
    else delete Array.prototype[0];
  }
  return {open,assigned,crossed,related:relatedResult,outward:outwardResult,local:localResult,
    frozen:frozenResult,prototype:{indexedSetterCalls,visibleOutside}};
})())"""


def item(node, target, phase, path):
    return [node, target, phase, path]


def expected_output():
    outer = ["body", "html", "document", "window"]
    open_path = ["open-leaf", "open-wrapper", "open-host-root", "open-host", *outer]
    light_inside = ["light", "content-slot", "slot-wrapper", "slot-host-root", "slot-host", *outer]
    light_outside = ["light", "slot-host", *outer]
    nested_inside = [
        "inner-light", "inner-slot", "inner-host-root", "inner-host", "nested-host-root",
        "nested-host", *outer,
    ]
    nested_outside = ["nested-host", *outer]
    frozen_path = ["movement-host", *outer]
    frozen_inside = ["moving", "movement-host-root", *frozen_path]
    return dict(
        open=dict(steps=[
            item("document", "open-host", 1, open_path),
            item("open-host", "open-host", 2, open_path),
            item("open-host-root", "open-leaf", 1, open_path),
            item("open-wrapper", "open-leaf", 1, open_path),
            item("open-leaf", "open-leaf", 2, open_path),
            item("open-leaf", "open-leaf", 2, open_path),
            item("open-host", "open-host", 2, open_path),
        ], detail=True, after=["open-host", 0, []]),
        assigned=[
            item("light", "light", 2, light_outside),
            *[item(node, "light", 3, light_inside)
              for node in ("content-slot", "slot-wrapper", "slot-host-root")],
            *[item(node, "light", 3, light_outside) for node in ("slot-host", "document", "window")],
        ],
        crossed=[
            item("inner-light", "inner-light", 2, nested_inside),
            *[item(node, "inner-light", 3, nested_inside)
              for node in ("inner-slot", "inner-host-root", "inner-host", "nested-host-root")],
            item("nested-host", "nested-host", 2, nested_outside),
            item("document", "nested-host", 3, nested_outside),
        ],
        related=dict(steps=[
            ["point-button", "point-button", "point-other"],
            ["point-root", "point-button", "point-other"],
        ], after=[None, None, []]),
        outward=dict(steps=[
            ["open-host", "open-host", "point"], ["document", "open-host", "point"],
        ], after=["open-host", "point"]),
        local=dict(steps=[
            item("point-button", "point-button", 2, ["point-button", "point-root"]),
            item("point-root", "point-button", 3, ["point-button", "point-root"]),
        ], after=[None, []]),
        frozen=dict(steps=[
            item("document", "movement-host", 1, frozen_path),
            item("movement-host-root", "moving", 3, frozen_inside),
            item("movement-host", "movement-host", 2, frozen_path),
            item("document", "movement-host", 3, frozen_path),
        ], moved=True, after=["movement-host", []]),
        prototype=dict(indexedSetterCalls=0, visibleOutside=True),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    pins = inputs(args.rook)
    expected = expected_output()
    fixtures = Fixtures()
    results = {}
    try:
        for engine in ("rook", "chrome", "firefox"):
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            row = results[engine] = {"version": browser.metadata}
            try:
                browser.navigate(f"{fixtures.origin}/{FIXTURE}")
                row["dispatch"] = json.loads(browser.evaluate(PROBE))
                if engine == "rook":
                    _, frame = capture(browser, width=1280, height=720)
                    clicked = rook_tool(browser, "click_at", frame=frame["frame"], x=15, y=15)
                    require(clicked["page"]["ok"], clicked)
                    row["point_event"] = browser.evaluate("document.body.dataset.pointTrace")
                row["transfers"] = fixtures.counts(engine).get(f"/{FIXTURE}", 0)
            finally:
                row["cleanup"] = browser.close()
    finally:
        fixtures.close()
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(dict(pins=pins, expected=expected, engines=results), indent=2) + "\n")
    require(inputs(args.rook) == pins, "Browser inputs changed")
    for engine, row in results.items():
        differences = {key: value for key, value in row["dispatch"].items() if value != expected.get(key)}
        require(row["dispatch"] == expected and row["transfers"] == 1 and row["cleanup"]["clean_exit"],
                (engine, differences))
    require(results["rook"]["point_event"] == POINT_TRACE, results["rook"]["point_event"])
    print("Matched 8 shadow event cases in Rook, Chrome and Firefox, including native Rook point dispatch")


if __name__ == "__main__":
    main()
