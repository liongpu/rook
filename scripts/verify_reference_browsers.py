#!/usr/bin/env python3
"""Offline browser/benchmark wheel/notice pins. No browser or package execution."""
import sys
sys.dont_write_bytecode=True
import configparser,hashlib,json
from pathlib import Path
R=Path(__file__).resolve().parents[1]
def require(ok,message):
    if not ok:raise RuntimeError(message)
def main():
    require(sys.argv[1:]==['--check'],'Usage: verify_reference_browsers.py --check');m=json.loads((R/'benchmarks/reference-browsers.json').read_text());count=0
    require(set(m)=={'scope','chrome','firefox','viewport','references'} and m['viewport']==dict(width=1280,height=720,dpr=1,color_scheme='light'),'Reference configuration drift')
    for name in ['chrome','firefox']:
        for path,rec in m[name]['files'].items():
            p=Path(path);require(p.is_file() and p.stat().st_size==rec['bytes'] and hashlib.sha256(p.read_bytes()).hexdigest()==rec['sha256'],'Reference component pin drift '+path);count+=1
    ini=configparser.ConfigParser();ini.read('/Applications/Firefox.app/Contents/Resources/application.ini');require(ini['App']['Version']==m['firefox']['version'] and ini['App']['BuildID']==m['firefox']['build_id'] and ini['App']['SourceStamp']==m['firefox']['source_revision'],'Firefox version/build/source drift')
    dep=json.loads((R/'build/benchmark-websocket.json').read_text());require(dep['distribution']=='websockets' and dep['version']=='17.4' and dep['wheel']['filename']=='websockets-17.4-py3-none-any.whl','Benchmark WebSocket distribution drift');license=R/dep['license']['path'];require(license.stat().st_size==dep['license']['bytes'] and hashlib.sha256(license.read_bytes()).hexdigest()==dep['license']['sha256'],'WebSocket notice drift')
    line='websockets @ '+dep['wheel']['url']+'#sha256='+dep['wheel']['sha256'];require((R/'benchmarks/requirements.txt').read_text().splitlines()==['psutil==7.2.2',line],'Benchmark dependency closure drift')
    require(len(dep['wheel']['sha256'])==64 and dep['wheel']['url'].startswith('https://files.pythonhosted.org/') and dep['wheel']['bytes']==212900,'Benchmark wheel archive drift')
    graph=json.loads((R/'benchmarks/reference-task-resources.json').read_text());tasks=json.loads((R/'benchmarks/tasks.json').read_text());require(set(graph['tasks'])=={x['name'] for x in tasks} and len(tasks)==27 and len(graph['files'])==43,'Reference dependency graph closure drift')
    for task in tasks:require(graph['tasks'][task['name']][0]==task['fixture'],'Reference document graph drift')
    canonical=lambda value:hashlib.sha256(json.dumps(value,sort_keys=True,separators=(',',':')).encode()).hexdigest()
    old=graph['preserved_0_53'];require(old['task_count']==23 and canonical(tasks[:23])==old['tasks_semantic_sha256'],'Original23 tasks changed')
    previous={n:r for n,r in graph['files'].items() if n not in ['history-router.html','url-builder.html','dataset.html','cloning.html']};require(len(previous)==old['dependency_files']==39 and canonical(previous)==old['dependency_files_semantic_sha256'],'Original39 HTTP dependency pins changed')
    old=graph['preserved_0_54'];require(old['task_count']==24 and canonical(tasks[:24])==old['tasks_semantic_sha256'],'Previous24 tasks changed')
    previous={n:r for n,r in graph['files'].items() if n not in ['url-builder.html','dataset.html','cloning.html']};require(len(previous)==old['dependency_files']==40 and canonical(previous)==old['dependency_files_semantic_sha256'],'Previous40 HTTP dependency pins changed')
    old=graph['preserved_0_59'];require(len(old['tasks'])==25 and tasks[:25]==old['tasks'] and len(old['files'])==41 and {n:r for n,r in graph['files'].items() if n not in ['dataset.html','cloning.html']}==old['files'],'Previous25 tasks/41 HTTP pins changed')
    old=graph['preserved_0_60'];require(len(old['tasks'])==26 and tasks[:26]==old['tasks'] and len(old['files'])==42 and {n:r for n,r in graph['files'].items() if n!='cloning.html'}==old['files'],'Previous26 tasks/42 HTTP pins changed')
    require(set(graph['files'])=={p for paths in graph['tasks'].values() for p in paths},'Unrecorded reference dependency')
    for path,rec in graph['files'].items():
        p=R/'benchmarks/fixtures'/path;require(p.stat().st_size==rec['bytes'] and hashlib.sha256(p.read_bytes()).hexdigest()==rec['sha256'],'Reference body pin drift '+path)
    print(str(count)+' installed Chrome/Firefox critical code/data pins and pure-Python benchmark wheel/notice verified')
if __name__=='__main__':main()
