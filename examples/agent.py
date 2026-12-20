#!/usr/bin/env python3
"""A complete same-page AI workflow using Rook's local stdio protocol."""
import json
from pathlib import Path
import subprocess
import sys

binary=Path(sys.argv[1] if len(sys.argv)>1 else 'artifacts/rook').resolve()
process=subprocess.Popen([str(binary),'agent'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
sequence=0


def call(method,**params):
    global sequence
    sequence+=1
    process.stdin.write(json.dumps({'id':sequence,'method':method,'params':params})+'\n');process.stdin.flush()
    response=json.loads(process.stdout.readline(512*1024))
    if not response['ok']:raise RuntimeError(response)
    return response['result']


def reference(result,element_id):
    return next(node['ref'] for node in result['page']['snapshot']['nodes'] if node['attributes'].get('id')==element_id)


try:
    session=call('session.create')['session']
    html='''<input id=name><button id=go onclick="document.getElementById('out').textContent='Hello '+document.getElementById('name').value">Go</button><p id=out>Waiting</p>'''
    loaded=call('load',session=session,html=html)
    filled=call('fill',session=session,ref=reference(loaded,'name'),value='Rook')
    call('click',session=session,ref=reference(filled,'go'))
    result=call('extract',session=session,selector='#out')
    print(json.loads(result['page']['result'])[0])
    call('session.close',session=session)
finally:
    process.stdin.close()
    try:process.wait(timeout=5)
    except subprocess.TimeoutExpired:process.kill();process.wait()
