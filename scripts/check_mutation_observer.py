#!/usr/bin/env python3
"""Exercise DOM mutation delivery across references and a native MCP action."""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from reference_browser import ReferenceBrowser
from reference_inputs import Fixtures, inputs, require
from mcp_client import McpToolError

FIXTURE = "/mutation-observer.html"
READY = "#approve[data-state=ready]:not([hidden])"
SETUP = """
  globalThis.observation = {};
  (() => {
    const out = observation, byId = name => document.getElementById(name);
    const root = byId('watch'), item = byId('item'), left = byId('left'), right = byId('right');
    const shadow = byId('shadow-host').attachShadow({mode:'open'});
    const log = out.order = [], batches = out.main = [], filtered = out.filtered = [];
    const names = list => Array.from(list, node => node.id || node.data);
    const describe = r => [r.type, r.target.id || r.target.nodeName, r.attributeName,
      r.attributeNamespace, r.oldValue, names(r.addedNodes), names(r.removedNodes),
      r.previousSibling?.id ?? null, r.nextSibling?.id ?? null];
    const selfMove = new MutationObserver(()=>{});
    selfMove.observe(root,{childList:true});
    root.insertBefore(item,item);
    out.selfMove=selfMove.takeRecords().map(describe);
    selfMove.disconnect();
    const one = new MutationObserver(function(records, observer) {
      log.push('batch');
      out.brand = [this === one, observer === one, records[0] instanceof MutationRecord,
        records[0].addedNodes instanceof NodeList, records[0].addedNodes === records[0].addedNodes];
      batches.push(records.map(describe));
      if (batches.length === 1) root.setAttribute('data-after', 'second');
    });
    const two = new MutationObserver(records => { log.push('filtered'); filtered.push(records.map(describe)); });
    one.observe(root, {childList:true, subtree:true, attributeOldValue:true, characterDataOldValue:true});
    one.observe(item, {attributes:true});
    two.observe(item, {attributeFilter:['data-state'], attributeOldValue:true});
    Promise.resolve().then(() => log.push('promise before'));
    item.setAttribute('data-state', 'one');
    item.setAttribute('data-state', 'one');
    item.setAttributeNS('urn:test','test:data-state','namespaced');
    item.firstChild.data = 'After';
    root.removeChild(item);
    item.setAttribute('data-detached','still observed');
    shadow.append(document.createElement('span'));
    root.insertBefore(item,right);
    root.replaceChild(document.createElement('strong'),left);
    root.lastChild.replaceWith('done');
    queueMicrotask(() => log.push('microtask after'));
    log.push('sync');
    Object.assign(out,{one,two,describe});
  })();
  true
"""

FOLLOWUP = """
  (() => {
    const out = observation, root = document.getElementById('watch'), item = document.getElementById('item');
    out.one.disconnect(); out.two.disconnect();
    const taken = new MutationObserver(() => {out.takenCallback = true;});
    taken.observe(root,{childList:true});
    const fragment=document.createDocumentFragment();
    const emptying=new MutationObserver(()=>{});
    emptying.observe(fragment,{childList:true});
    const a=document.createElement('em'), b=document.createElement('b');
    a.id='first'; b.id='last'; fragment.append(a,b);
    emptying.takeRecords();
    root.replaceChildren(fragment);
    out.replaced=taken.takeRecords().map(out.describe);
    out.fragment=emptying.takeRecords().map(out.describe);
    root.innerHTML='<p id="markup">Paragraph</p>';
    out.markup=taken.takeRecords().map(out.describe);
    root.textContent='End';
    out.text=taken.takeRecords().map(out.describe);
    taken.disconnect();
    const direct=new MutationObserver(()=>{});
    direct.observe(item,{attributes:true,attributeOldValue:true});
    item.removeAttribute('absent');
    item.removeAttribute('data-state');
    out.removals=direct.takeRecords().map(out.describe);
    direct.disconnect();
    const subtree = new MutationObserver(records => {out.transients=records.map(out.describe);});
    const holder=document.createElement('div'); holder.append(item);
    subtree.observe(holder,{subtree:true,attributes:true});
    item.remove(); item.setAttribute('data-transient','yes');
    out.subtree=subtree; out.item=item;
    const attempt=fn=>{try{fn();return 'ok';}catch(e){return e.name;}};
    out.errors=[attempt(()=>new MutationObserver(null)), attempt(()=>new MutationRecord()),
        attempt(()=>direct.observe(root)), attempt(()=>direct.observe(root,{attributes:false,attributeFilter:[]})),
        attempt(()=>direct.observe(root,{characterData:false,characterDataOldValue:true})),
        attempt(()=>direct.observe(null,{childList:true})), attempt(()=>MutationObserver.prototype.takeRecords.call({})),
        attempt(()=>direct.observe(root,{attributes:true,attributeFilter:'class'}))];
  })();
  true
"""

READ = """
  JSON.stringify((() => {
    const {order,main,filtered,brand,replaced,fragment,markup,text,removals,transients,errors,takenCallback,selfMove}=observation;
    return {order,main,filtered,brand,replaced,fragment,markup,text,removals,transients,errors,
            selfMove, takenCallback:!!takenCallback, parserSawInventory, parserTemplates, afterThrowBeforeNextScript,
            afterDelivery:observation.afterDelivery};
  })())
"""


def run(browser):
    browser.navigate(browser.origin + FIXTURE)
    browser.evaluate("parserObserver.disconnect();true")
    browser.evaluate(SETUP)
    browser.evaluate(FOLLOWUP)
    browser.evaluate("observation.item.setAttribute('data-transient','no'); observation.afterDelivery=observation.subtree.takeRecords().length; true")
    actual = json.loads(browser.evaluate(READ))
    require(actual["parserSawInventory"], (browser.engine, "parser insertion", actual))
    require(actual["parserTemplates"] == ["regular"], (browser.engine, "parser template isolation", actual["parserTemplates"]))
    require(actual["afterThrowBeforeNextScript"], (browser.engine, "checkpoint after exception", actual))
    require(actual["selfMove"] == [
        ["childList", "watch", None, None, None, [], ["item"], "left", "right"],
        ["childList", "watch", None, None, None, ["item"], [], "left", "right"],
    ], actual["selfMove"])
    # The earlier self-move queued a notification before the promise. Draining
    # its records did not cancel that already queued microtask.
    require(actual["order"] == ["sync", "batch", "filtered", "promise before", "microtask after", "batch"], actual["order"])
    require(actual["brand"] == [True] * 5, actual["brand"])
    require(actual["main"] == [[
        ["attributes", "item", "data-state", None, None, [], [], None, None],
        ["attributes", "item", "data-state", None, "one", [], [], None, None],
        ["attributes", "item", "data-state", "urn:test", None, [], [], None, None],
        ["characterData", "#text", None, None, "Before", [], [], None, None],
        ["childList", "watch", None, None, None, [], ["item"], "left", "right"],
        ["attributes", "item", "data-detached", None, None, [], [], None, None],
        ["childList", "watch", None, None, None, ["item"], [], "left", "right"],
        ["childList", "watch", None, None, None, [None], ["left"], None, "item"],
        ["childList", "watch", None, None, None, ["done"], ["right"], "item", None],
    ], [["attributes", "watch", "data-after", None, None, [], [], None, None]]], actual["main"])
    require(actual["filtered"] == [[
        ["attributes", "item", "data-state", None, None, [], [], None, None],
        ["attributes", "item", "data-state", None, "one", [], [], None, None],
    ]], actual["filtered"])
    require(actual["replaced"] == [["childList", "watch", None, None, None, ["first", "last"], [None, "item", "done"], None, None]], actual["replaced"])
    require(actual["fragment"] == [["childList", "#document-fragment", None, None, None, [], ["first", "last"], None, None]], actual["fragment"])
    require(actual["markup"] == [["childList", "watch", None, None, None, ["markup"], ["first", "last"], None, None]], actual["markup"])
    require(actual["text"] == [["childList", "watch", None, None, None, ["End"], ["markup"], None, None]], actual["text"])
    require(actual["removals"] == [["attributes", "item", "data-state", None, "one", [], [], None, None]], actual["removals"])
    require(actual["transients"] == [["attributes", "item", "data-transient", None, None, [], [], None, None]], actual["transients"])
    require(actual["afterDelivery"] == 0 and not actual["takenCallback"], actual)
    require(actual["errors"] == ["TypeError"] * 8, actual["errors"])
    return actual


def action(browser):
    browser.navigate(browser.origin + FIXTURE)
    before = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=0)["condition_met"]
    browser.evaluate("setTimeout(() => document.getElementById('item').setAttribute('data-stock','ready'),35);true")
    ready = browser.rook_page_call("rook_wait", selector=READY, timeout_ms=500)
    ref = next(node["ref"] for node in ready["page"]["snapshot"]["nodes"] if node["attributes"].get("id") == "approve")
    browser.rook_page_call("rook_click", ref=ref)
    result = json.loads(browser.rook_page_call("rook_extract", selector="#receipt")["page"]["result"])
    actual = [before, ready["condition_met"], result]
    require(actual == [False, True, ["Approved stock"]], actual)
    return actual


def isolation(browser):
    client = browser.client
    other = json.loads(client.tool("rook_session_create"))["session"]
    try:
        client.tool("rook_navigate", {"session": other, "url": browser.origin + FIXTURE})
        browser.evaluate("globalThis.privateObserver = new MutationObserver(()=>{});true")
        expr = "typeof privateObserver"
        isolated = json.loads(client.tool("rook_evaluate", {"session": other, "source": expr}))["page"]["result"]
        require(isolated == "undefined", isolated)
        try:
            browser.evaluate("""
              const oversized = document.createTextNode('x'.repeat(45000));
              const cap = new MutationObserver(()=>{});
              cap.observe(oversized,{characterDataOldValue:true});
              for(let i=0;i<20;i++)oversized.data='z'.repeat(45000);
            """)
        except McpToolError as error:
            denied = str(error)
        else:
            raise AssertionError("MutationObserver accepted unbounded undelivered records")
        require("MutationObserver mutation work or queue limit exceeded" in denied, denied)
        intact = json.loads(client.tool("rook_extract", {"session": other, "selector": "#receipt"}))["page"]["result"]
        require(json.loads(intact) == ["Pending"], intact)
        browser.navigate(browser.origin + FIXTURE)
        recovered = browser.evaluate(expr)
        require(recovered == "undefined", recovered)
        return dict(queue_limit=True, separate_session=isolated, separate_content=json.loads(intact), recovered=recovered)
    finally:
        client.tool("rook_session_close", {"session": other})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rook", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    pins = inputs(args.rook)
    rows, errors = {}, {}
    for engine in ("rook", "chrome", "firefox"):
        fixtures = Fixtures()
        browser = None
        row = rows[engine] = {}
        try:
            browser = ReferenceBrowser(engine, args.rook, fixtures.origin)
            row["version"] = browser.metadata
            row["observations"] = run(browser)
            if engine == "rook":
                row["native_action"] = action(browser)
                row["isolation"] = isolation(browser)
            row["requests"] = fixtures.counts(engine)
            require(row["requests"].get(FIXTURE) == (4 if engine == "rook" else 1), row["requests"])
        except Exception as error:
            errors[engine] = repr(error)
        finally:
            try:
                if browser is not None:
                    row["cleanup"] = browser.close()
                    require(row["cleanup"]["clean_exit"], row["cleanup"])
            except Exception as error:
                errors[engine + "-cleanup"] = repr(error)
            finally:
                fixtures.close()
    unchanged = pins == inputs(args.rook)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(dict(pins=pins, results=rows, errors=errors, inputs_unchanged=unchanged), indent=2) + "\n")
    require(not errors and unchanged, errors)
    print("MutationObserver records, delivery order and native AI action verified.")


if __name__ == "__main__":
    main()
