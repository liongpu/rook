#!/usr/bin/env python3
"""Owned regressions for WPT descriptions, namespace/context and scripting dispatch."""
import sys
sys.dont_write_bytecode=True
import json,tempfile
from pathlib import Path
from check_doctype import cases
R=Path(__file__).resolve().parents[1]
def require(ok,n):
 if not ok:raise RuntimeError(n)
def main():
 manifest=json.loads((R/'build/body-tests.json').read_text())
 with tempfile.TemporaryDirectory(prefix='rook-tree-source-') as directory:
  empty=Path(directory)/'empty.json';empty.write_text('[]\n');rows=cases([R/x for x in manifest['files']],empty,True)
  probe=Path(directory)/'probe.dat';probe.write_bytes(b'#description\nFirst\n#data\nA\rB\r\nC\n#errors\n#document-fragment\nsvg foreignObject\n#script-on\n#document\n| "ABC"\n\n#description\nSecond\n#data\nX\n#errors\n#document\n| "X"\n')
  sample=cases([probe],empty,True)
  require(len(sample)==3 and [r['upstream_description'] for r in sample]==['First','Second','Second'],'initial and intervening descriptions')
  require(sample[0]['html']=='A\rB\r\nC','source CR and CRLF must reach the parser unchanged')
  require(sample[0]['fragment_context']=='svg foreignObject' and '"http://www.w3.org/2000/svg","foreignObject"' in sample[0]['expression'],'foreign context namespace and local case retained')
 require(len(rows)==634 and len({r['source_case'] for r in rows})==327,'complete source/mode count')
 require(sum(r['fragment_context'] is not None for r in rows)==46,'fragment mode count')
 raw=[r for r in rows if r['source_case']=='WPT-tests4-3']
 require(len(raw)==2 and {r['scripting_enabled'] for r in raw}=={True,False},'unspecified scripting must run twice')
 require(all(r['upstream_description']=='textarea context puts the tokenizer in RCDATA, so tags are text' for r in raw),'description belongs to next data record')
 require(all('#description' not in r['expected'] for r in rows),'description is not a serialized tree')
 require(all(r['http_html']=='<!doctype html>' and 'holder.innerHTML=' in r['expression'] and 'root.childNodes' in r['expression'] for r in rows if r['fragment_context']),'fragment uses actual context on a base HTTP document')
 require(all(r['http_html']==r['html'] for r in rows if not r['fragment_context']),'document HTML unchanged')
 require(all(not r['scripting_enabled'] for r in rows if r['source_case'].startswith('WPT-noscript01-')),'explicit script-off is never expanded to on')
 require(sum(r['upstream_description'] is not None for r in rows)==6,'all descriptions preserved')
 print('327 complete source cases,634 requested script settings,46 fragment settings and description/context/namespace dump dispatch verified')
if __name__=='__main__':main()
