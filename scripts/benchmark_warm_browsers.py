#!/usr/bin/env python3
"""Equal semantic workflows via native MCP stdio; independent measurement tracks."""
import base64
import argparse
import html
from urllib.parse import parse_qsl, urlsplit, parse_qs
import datetime
import functools
import hashlib
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import platform
import psutil
import re
import statistics
import subprocess
import sys
import threading
import time
sys.dont_write_bytecode = True
from benchmark_browsers import descendants, percentile, probe_memory_sampler
from mcp_client import McpClient, McpProtocolError, McpToolError

ROOT = Path(__file__).resolve().parents[1]


class Mismatch(RuntimeError):
    def __init__(self, name, actual, expected):
        self.check = {'name': name, 'actual': actual, 'expected': expected, 'correct': False}
        super().__init__(json.dumps(self.check, ensure_ascii=True))


class Browser:
    def __init__(self, engine, binary, origin, contract, additional_origins=()):
        self.engine = engine
        self.contract = contract
        self.command = [str(binary), 'mcp']
        if engine=='rook':
            for allowed in [origin,*additional_origins]:self.command += ['--allow-loopback-origin',allowed]
        else:self.command += ['--allow-private-network']
        self.client = McpClient(self.command)
        self.healthy = True
        try:
            self.info = self.client.initialize()
        except Exception:
            self.client.abort()
            raise
        names = {x['name'] for x in self.info['tools']}
        needed = {'rook_session_create','rook_navigate','rook_snapshot','rook_fill','rook_click','rook_press_key','rook_type_text','rook_select_text','rook_wait','rook_evaluate','rook_session_close'} if engine == 'rook' else {'browser_navigate','browser_snapshot','browser_fill','browser_type','browser_click','browser_press_key','browser_wait_for','browser_evaluate','browser_close'}
        if not needed <= names:
            self.client.abort()
            raise RuntimeError('Required tool capability missing: ' + repr(needed - names))
        try:
            self.session = json.loads(self.client.tool('rook_session_create'))['session'] if engine == 'rook' else None
        except Exception:
            self.client.abort()
            raise

    def rook(self, method, **params):
        return json.loads(self.client.tool('rook_'+method, {'session': self.session, **params}))

    def navigate(self, url):
        if self.engine == 'rook':
            return self.rook('navigate', url=url)
        return self.client.tool('browser_navigate', {'url': url, 'waitUntil': 'load'})

    def snapshot(self):
        if self.engine == 'rook':
            page = self.rook('snapshot')['page']['snapshot']
            controls = []
            for node in page['nodes']:
                if node['tag'] not in ['input', 'button', 'a']:
                    continue
                controls.append({'ref':node['ref'], 'id':node['attributes'].get('id'),
                                 'tag':node['tag'], 'label':node['text'], 'value':node.get('value')})
            return {'title':page['title'], 'body':page['text'], 'controls':controls}
        text = self.client.tool('browser_snapshot', {'max_chars':self.contract['snapshot_max_chars_obscura']})
        title = re.search(r'^Title: (.*)$', text, re.MULTILINE)
        if not title:
            raise RuntimeError('Adapter could not parse Obscura snapshot title: ' + text)
        controls = []
        for line in text.splitlines():
            match = re.match(r'^ref=(\S+) (\S+) ("(?:[^"\\]|\\.)*")', line)
            if match:
                value = re.search(r'\bvalue=("(?:[^"\\]|\\.)*")', line)
                controls.append({'ref':match[1], 'id':None, 'tag':match[2],
                                 'label':json.loads(match[3]), 'value':json.loads(value[1]) if value else None})
        return {'title':title[1], 'body':text, 'controls':controls}

    def target(self, snapshot, name, tag, label):
        found = [x for x in snapshot['controls'] if (x['id'] == name if self.engine == 'rook' else x['tag'] == tag and x['label'] == label)]
        if len(found) != 1:
            raise Mismatch('unique current control '+name, len(found), 1)
        return found[0]

    def fill(self, reference, value):
        if self.engine == 'rook': return self.rook('fill', ref=reference, value=value)
        return self.client.tool('browser_fill', {'ref':reference, 'value':value})

    def click(self, reference):
        if self.engine == 'rook': return self.rook('click', ref=reference)
        return self.client.tool('browser_click', {'ref':reference})

    def press_key(self, reference, selector, key):
        if self.engine == 'rook': return self.rook('press_key', ref=reference, key=key)
        # This pinned Obscura tool has selector only, no ref parameter. The
        # current field's identity/value is checked via snapshot on both sides.
        return self.client.tool('browser_press_key', {'selector':selector,'key':key})

    def select_text(self, reference):
        if self.engine == 'rook':return self.rook('select_text',ref=reference,start=0,end=7)
        return self.client.tool('browser_evaluate',{'expression':'document.getElementById("name").setSelectionRange(0,7)'})

    def type_text(self, reference, text):
        if self.engine == 'rook':return self.rook('type_text',ref=reference,text=text)
        return self.client.tool('browser_type',{'ref':reference,'text':text})

    def wait(self, selector):
        if self.engine == 'rook':
            return self.rook('wait', selector=selector, timeout_ms=self.contract['wait_timeout_ms'])['condition_met']
        self.client.tool('browser_wait_for', {'selector':selector, 'timeout':self.contract['wait_timeout_ms']/1000})
        return True

    def evaluate(self, expression):
        text = self.rook('evaluate', source=expression)['page']['result'] if self.engine == 'rook' else self.client.tool('browser_evaluate', {'expression':expression})
        return json.loads(text)

    def workflow(self, profile, origin):
        checks = []
        def check(name, actual, expected=True):
            if actual != expected: raise Mismatch(name, actual, expected)
            checks.append({'name':name, 'actual':actual, 'expected':expected, 'correct':True})
        self.navigate(origin+'/'+profile['fixture'])
        if profile.get('initial_ready_selector'):check('initial module readiness',self.wait(profile['initial_ready_selector']))
        if profile.get('initial_evaluate'):check('initial decoded image',self.evaluate(profile['initial_evaluate']),profile['initial_expected'])
        snapshot = self.snapshot()
        check('initial title', snapshot['title'], profile['title'])
        kind = profile['kind']
        if kind in ['form','keyboard','editing','native-form']:
            field = self.target(snapshot, 'name', 'input', 'Name')
            check('initial control value', field['value'], 'initial')
            if kind=='editing':
                self.select_text(field['ref'])
                check('selection setup',self.evaluate('JSON.stringify([document.getElementById("name").selectionStart,document.getElementById("name").selectionEnd])'),[0,7])
                snapshot=self.snapshot()
                self.type_text(self.target(snapshot,'name','input','Name')['ref'],profile['input_value'])
            else:self.fill(field['ref'], profile['input_value'])
            snapshot = self.snapshot()
            check('filled control value', self.target(snapshot, 'name', 'input', 'Name')['value'], profile['input_value'])
        if kind == 'keyboard':
            field = self.target(snapshot, 'name', 'input', 'Name')
            self.press_key(field['ref'], '#name', 'Enter')
        else:
            tag, label, id = ('a','Continue','next') if kind == 'link' else ('button','Submit' if kind in ['form','editing','native-form'] else 'Load data','go')
            self.click(self.target(snapshot, id, tag, label)['ref'])
        check('readiness predicate', self.wait(profile['ready_selector']))
        snapshot = self.snapshot()
        check('final title', snapshot['title'], profile['expected']['title'])
        if kind=='fetch-post':
            actual=self.evaluate(profile['evaluate']);check('final extracted JSON',actual,profile['expected'])
            check('final snapshot contains expected text',profile['expected']['text'] in snapshot['body'])
        else:
            check('final snapshot contains expected text', profile['expected']['text'] in snapshot['body'])
            actual = self.evaluate(profile['evaluate'])
            check('final extracted JSON', actual, profile['expected'])
        return {'actual':actual, 'checks':checks}

    def close(self):
        if not self.healthy:
            self.client.abort()
            return
        try:
            if self.engine == 'rook': self.client.tool('rook_session_close', {'session':self.session})
            else: self.client.tool('browser_close')
        finally: self.client.close()


def cpu_tree(pid):
    from tree_cpu import collect,backend
    snapshot=collect(pid);_,(numer,denom)=backend()
    return {pid:{'created':value['start'],'cpu_s':(value['own_ticks']+value['child_ticks'])*numer/denom/1e9} for pid,value in snapshot['processes'].items()}


class Memory:
    def __init__(self, pid, expected):
        self.pid = pid; self.expected = expected; self.stop = threading.Event()
        self.known = {pid:psutil.Process(pid)}; self.observed = set(); self.errors = []
        self.peak = 0; self.samples = 0; self.scans = 0
        self.thread = threading.Thread(target=self.run, daemon=True)

    def run(self):
        discover_at = 0
        while not self.stop.is_set():
            if len(self.observed) < self.expected or time.monotonic() >= discover_at:
                discover_at = time.monotonic()+.002; self.scans += 1
                try:
                    for p in descendants(self.pid): self.known[p.pid] = p
                except (psutil.Error, OSError, RuntimeError) as error:
                    if len(self.errors) < 16: self.errors.append(str(error))
            rss = 0
            for process in self.known.values():
                try:
                    rss += process.memory_info().rss; self.observed.add(process.pid)
                except psutil.Error: pass
            self.peak = max(self.peak, rss); self.samples += 1
            self.stop.wait(.0005)

    def finish(self):
        self.stop.set(); self.thread.join(timeout=5)
        if self.thread.is_alive(): raise RuntimeError('Memory sampler did not stop')
        return {'sampled_peak_tree_rss_bytes':self.peak, 'rss_samples':self.samples,
                'observed_pids':sorted(self.observed), 'observed_processes':len(self.observed),
                'discovery_scans':self.scans, 'discovery_errors':self.errors,
                'expected_minimum_processes':self.expected,
                'coverage_met':not self.errors and len(self.observed) >= self.expected and self.samples > 0}


def trial(browser, profile, origin, track, index, *, memory_minimum=None):
    row = {'engine':browser.engine, 'profile':profile['name'], 'track':track, 'trial':index,
           'correct':False, 'elapsed_ms':None}
    if not browser.healthy:
        row['status'] = 'not_run_after_transport_failure'
        return row
    browser.client.metrics.clear()
    if memory_minimum is None:
        memory_minimum = 2 if browser.engine == 'rook' else 1
    memory = Memory(browser.client.proc.pid, memory_minimum) if track == 'memory' else None
    before = None
    if track == 'timing':
        try: before = cpu_tree(browser.client.proc.pid)
        except (psutil.Error,RuntimeError,OSError) as error: row.update(cpu_tree_coverage_met=False, cpu_error=str(error))
    if memory: memory.thread.start()
    start = time.perf_counter_ns()
    try:
        row.update(browser.workflow(profile, origin)); row['correct'] = True; row['status'] = 'completed'
    except Mismatch as error:
        row.update(status='semantic_mismatch', failed_check=error.check)
    except (McpToolError, McpProtocolError) as error:
        row.update(status=type(error).__name__, error=str(error))
    except Exception as error:
        row.update(status='transport_or_adapter_error', error=repr(error), timeout=isinstance(error,TimeoutError))
        browser.healthy = False
        browser.client.abort()  # Explicit per-call deadline/transport failure; reap before further trials.
    finally:
        row['elapsed_ms'] = (time.perf_counter_ns()-start)/1e6
        row['rpc'] = list(browser.client.metrics)
        row['request_bytes'] = sum(x['request_bytes'] for x in row['rpc'])
        row['response_bytes'] = sum(x['response_bytes'] for x in row['rpc'])
        if memory: row['memory'] = memory.finish()
    if before is not None:
        try:
            after = cpu_tree(browser.client.proc.pid)
            valid = before.keys() == after.keys() and len(before) >= (2 if browser.engine == 'rook' else 1) and all(before[p]['created'] == after[p]['created'] and after[p]['cpu_s'] >= before[p]['cpu_s'] for p in before)
            row.update(cpu_tree_coverage_met=valid, cpu_before=before, cpu_after=after,
                       tree_cpu_ms=1000*sum(after[p]['cpu_s']-before[p]['cpu_s'] for p in before) if valid else None)
        except (psutil.Error,RuntimeError,OSError) as error:
            row.update(cpu_tree_coverage_met=False, cpu_error=str(error), tree_cpu_ms=None)
    return row


def handle_form_post(handler):
    if handler.path!='/warm-native-result':handler.send_error(404);return
    length=int(handler.headers.get('Content-Length','0'))
    if not 0<=length<=65536:handler.send_error(413);return
    body=handler.rfile.read(length)
    fields=[list(pair) for pair in parse_qsl(body.decode('utf-8'),keep_blank_values=True)]
    name=next((v for k,v in fields if k=='name'),'')
    result={'method':handler.command,'contentType':handler.headers.get('Content-Type'),'origin':handler.headers.get('Origin')=='http://'+handler.headers.get('Host',''),'fields':fields}
    markup='<title>Warm native result</title><p id=destination>Posted '+html.escape(name)+'</p><script>globalThis.postResult='+json.dumps(result,ensure_ascii=True).replace('<','\\u003c')+';</script>'
    encoded=markup.encode();handler.send_response(200);handler.send_header('Content-Type','text/html;charset=utf-8');handler.send_header('Content-Length',str(len(encoded)));handler.end_headers();handler.wfile.write(encoded)


class WarmFixtures:
    """Two owned origins; all successful POST outputs include server evidence."""
    def __init__(self,contract):
        self.lock=threading.Lock();self.records={};self.module_records={};self.mapped_records={};self.sheet_records={};self.image_records={};self.counter=0;self.threads=[]
        module_files={"warm-module-main.js","warm-module-store.js","warm-module-format.js","warm-module-shared.js"}
        mapped_files={'mapped-main.js','mapped-format.js','mapped-config.json'}
        sheet_files={'external-main.css','external-theme.css'}
        owner=self
        class Secondary(SimpleHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_OPTIONS(self):self.handle_post()
            def do_POST(self):self.handle_post()
            def handle_post(self):
                path=urlsplit(self.path);token=parse_qs(path.query).get('token',[''])[0]
                with owner.lock:valid=token in owner.records
                if path.path!='/warm-post-data' or not valid:self.send_error(404);return
                length=int(self.headers.get('Content-Length','0'))
                if not 0<=length<=65536:self.send_error(413);return
                body=self.rfile.read(length);origin=self.headers.get('Origin')==owner.origin
                record={'method':self.command,'origin':origin,'contentType':self.headers.get('Content-Type','').split(';')[0],'profile':self.headers.get('X-Warm-Profile'),'data':None}
                if self.command=='POST':
                    try:record['data']=json.loads(body)
                    except (UnicodeDecodeError,json.JSONDecodeError):record['data']={'invalid':True}
                else:record['requestMethod']=self.headers.get('Access-Control-Request-Method');record['requestHeaders']=self.headers.get('Access-Control-Request-Headers')
                with owner.lock:owner.records[token].append(record);methods=[r['method'] for r in owner.records[token]]
                status=204 if self.command=='OPTIONS' else 200
                payload=b'' if status==204 else json.dumps({**record,'methods':methods},ensure_ascii=True).encode()
                self.send_response(status);self.send_header('Content-Length',str(len(payload)));self.send_header('Access-Control-Allow-Origin',owner.origin)
                if status==204:
                    self.send_header('Access-Control-Allow-Methods','POST');self.send_header('Access-Control-Allow-Headers','content-type,x-warm-profile');self.send_header('Access-Control-Max-Age','60')
                else:
                    self.send_header('Content-Type','application/json');self.send_header('Access-Control-Expose-Headers','x-post-result');self.send_header('X-Post-Result','verified')
                self.end_headers()
                if payload:self.wfile.write(payload)
        class Primary(SimpleHTTPRequestHandler):
            def log_message(self,*args):pass
            do_POST=handle_form_post
            def do_GET(self):
                no_store=False
                parts=urlsplit(self.path).path.split('/')
                if len(parts)==4 and parts[1] in ['warm-modules','warm-mapped','warm-sheets','warm-images']:
                    token,name=parts[2:]
                    records,files=(owner.module_records,module_files) if parts[1]=='warm-modules' else ((owner.mapped_records,mapped_files) if parts[1]=='warm-mapped' else ((owner.image_records,{'checker.png','portrait.png'}) if parts[1]=='warm-images' else (owner.sheet_records,sheet_files)))
                    with owner.lock:
                        valid=token in records and name in files
                        if valid:records[token].append(name)
                    if not valid:self.send_error(404);return
                    body=(ROOT/'benchmarks/fixtures'/('images/'+name if parts[1]=='warm-images' else name)).read_bytes();content='image/png' if name.endswith('.png') else 'application/json' if name.endswith('.json') else ('text/css;charset=utf-8' if name.endswith('.css') else 'text/javascript;charset=utf-8');no_store=True
                elif self.path=='/warm-images.html':
                    with owner.lock:owner.counter+=1;token=f'{owner.counter:012d}';owner.image_records[token]=[]
                    body=(ROOT/'benchmarks/fixtures/warm-images.html').read_text().replace('__BASE__','/warm-images/'+token+'/').encode();content='text/html;charset=utf-8';no_store=True
                elif self.path=='/warm-external-style.html':
                    with owner.lock:owner.counter+=1;token=f'{owner.counter:012d}';owner.sheet_records[token]=[]
                    body=(ROOT/'benchmarks/fixtures/warm-external-style.html').read_text().replace('__BASE__','/warm-sheets/'+token+'/').encode();content='text/html;charset=utf-8';no_store=True
                elif self.path=='/warm-mapped-json.html':
                    with owner.lock:owner.counter+=1;token=f'{owner.counter:012d}';owner.mapped_records[token]=[]
                    template=(ROOT/'benchmarks/fixtures/warm-mapped-json.html').read_text().replace('__BASE__','/warm-mapped/'+token+'/')
                    for placeholder,name in [('__MAIN_SRI__','mapped-main.js'),('__FORMAT_SRI__','mapped-format.js'),('__CONFIG_SRI__','mapped-config.json')]:
                        raw=(ROOT/'benchmarks/fixtures'/name).read_bytes();template=template.replace(placeholder,'sha256-'+base64.b64encode(hashlib.sha256(raw).digest()).decode())
                    body=template.encode();content='text/html;charset=utf-8';no_store=True
                elif self.path=='/warm-module.html':
                    with owner.lock:owner.counter+=1;token=f'{owner.counter:012d}';owner.module_records[token]=[]
                    body=(ROOT/'benchmarks/fixtures/warm-module.html').read_text().replace('./warm-module-main.js','/warm-modules/'+token+'/warm-module-main.js').encode();content='text/html;charset=utf-8';no_store=True
                elif self.path=='/warm-data.json':
                    time.sleep(contract['warm_data_delay_ms']/1000);body=json.dumps(contract['warm_data']).encode();content='application/json'
                elif self.path=='/warm-fetch-post.html':
                    with owner.lock:owner.counter+=1;token=f'{owner.counter:012d}';owner.records[token]=[]
                    template=(ROOT/'benchmarks/fixtures/warm-fetch-post.html').read_text();url=owner.other+'/warm-post-data?token='+token
                    body=template.replace('__POST_URL_JSON__',json.dumps(url)).encode();content='text/html;charset=utf-8'
                else:return super().do_GET()
                self.send_response(200);self.send_header('Content-Type',content);self.send_header('Content-Length',str(len(body)))
                if no_store:self.send_header('Cache-Control','no-store')
                self.end_headers();self.wfile.write(body)
        self.primary=ThreadingHTTPServer(('127.0.0.1',0),functools.partial(Primary,directory=str(ROOT/'benchmarks/fixtures')))
        try:self.secondary=ThreadingHTTPServer(('127.0.0.1',0),Secondary)
        except BaseException:self.primary.server_close();raise
        self.origin=f'http://127.0.0.1:{self.primary.server_port}';self.other=f'http://127.0.0.1:{self.secondary.server_port}'
        for server in [self.primary,self.secondary]:
            thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start();self.threads.append(thread)
    def close(self):
        for s in [self.primary,self.secondary]:s.shutdown();s.server_close()
        for t in self.threads:t.join()
    def capture(self):
        with self.lock:return {token:list(records) for token,records in self.records.items()}
    def module_capture(self):
        with self.lock:return {token:list(records) for token,records in self.module_records.items()}
    def mapped_capture(self):
        with self.lock:return {token:list(records) for token,records in self.mapped_records.items()}

    def sheet_capture(self):
        with self.lock:return {token:list(records) for token,records in self.sheet_records.items()}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--rook',default='artifacts/rook'); parser.add_argument('--obscura',default='target/obscura-baseline/obscura')
    parser.add_argument('--runs',type=int,default=30); parser.add_argument('--memory-runs',type=int,default=5)
    parser.add_argument('--batches',type=int,default=5); parser.add_argument('--batch-size',type=int,default=10)
    parser.add_argument('--output',default='reports/latest/warm-browser-benchmark.json'); args = parser.parse_args()
    if not (1 <= args.runs <= 100 and 1 <= args.memory_runs <= 20 and 1 <= args.batches <= 20 and 1 <= args.batch_size <= 100): raise SystemExit('Invalid trial/batch limits')
    contract = json.loads((ROOT/'benchmarks/warm-workflows.json').read_text())
    binaries = {'rook':Path(args.rook).resolve(), 'obscura':Path(args.obscura).resolve()}
    def inputs():
        paths = [ROOT/'Cargo.toml',ROOT/'Cargo.lock',Path(__file__),ROOT/'scripts/mcp_client.py',ROOT/'scripts/run_warm_benchmark.sh',ROOT/'scripts/benchmark_browsers.py',ROOT/'scripts/tree_cpu.py',ROOT/'scripts/build.sh',ROOT/'scripts/generate_entities.py',ROOT/'build/v8-artifacts.json',ROOT/'build/html-entities.json',ROOT/'build/unicode-editing.json',ROOT/'scripts/generate_unicode_editing.py',ROOT/'crates/rook-dom/data/emoji-data.txt',ROOT/'crates/rook-dom/data/DerivedGeneralCategory.txt',ROOT/'licenses/UNICODE-LICENSE-V3.txt',ROOT/'licenses/unicode-segmentation-1.13.3-MIT.txt',ROOT/'crates/rook-dom/data/entities.json',ROOT/'benchmarks/warm-workflows.json',ROOT/'benchmarks/obscura-artifact.json',ROOT/'benchmarks/requirements.txt']
        paths += sorted(p for p in (ROOT/'crates').rglob('*') if p.is_file() and p.suffix in ['.rs','.js','.toml','.cc'])
        paths += sorted(p for p in (ROOT/'benchmarks/fixtures').rglob('*') if p.is_file())
        paths+=sorted(p for p in (ROOT/'vendor').rglob('*') if p.is_file())+[ROOT/'build/reqwest-source.json',ROOT/'build/tls-fixtures.json',ROOT/'scripts/verify_reqwest.py']
        return {'executables_sha256':{**{k:hashlib.sha256(p.read_bytes()).hexdigest() for k,p in binaries.items()},'rook-worker':hashlib.sha256(binaries['rook'].with_name('rook-worker').read_bytes()).hexdigest()},
                'source_files_sha256':{str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}}
    before = inputs(); memory_probe = probe_memory_sampler()
    if not memory_probe['verified']: raise SystemExit('Delayed descendant memory probe failed')
    fixtures=WarmFixtures(contract);origin=fixtures.origin
    rows = []; batches = []; metadata = {}; warmups = []; cleanup = []
    try:
        for profile in contract['profiles']:
            browsers = {}
            try:
                for engine,binary in binaries.items():
                    browser = Browser(engine,binary,origin,contract,[fixtures.other]); browsers[engine] = browser
                    metadata[profile['name']+'/'+engine] = {'command':browser.command, **browser.info}
                    warmups.append(trial(browser,profile,origin,'warmup',-1))
                for track,count in [('timing',args.runs),('memory',args.memory_runs)]:
                    for index in range(count):
                        for engine in (['rook','obscura'] if index%2 == 0 else ['obscura','rook']):
                            rows.append(trial(browsers[engine],profile,origin,track,index))
                for index in range(args.batches):
                    for engine in (['rook','obscura'] if index%2 == 0 else ['obscura','rook']):
                        browser = browsers[engine]; start = time.perf_counter_ns(); samples = []
                        for operation in range(args.batch_size): samples.append(trial(browser,profile,origin,'throughput',index*args.batch_size+operation))
                        elapsed = (time.perf_counter_ns()-start)/1e6; correct = sum(s['correct'] for s in samples)
                        batches.append({'engine':engine,'profile':profile['name'],'trial':index,'operations':args.batch_size,'correct_operations':correct,'elapsed_ms':elapsed,'workflows_per_second':args.batch_size*1000/elapsed if correct == args.batch_size else None,'samples':samples})
                print(profile['name'],'warm MCP tracks completed',flush=True)
            finally:
                for browser in browsers.values():
                    try:
                        browser.close()
                        cleanup.append({'profile':profile['name'],'engine':browser.engine,'clean_exit':browser.healthy,'exit_code':browser.client.proc.returncode})
                    except Exception as error:
                        browser.client.abort()
                        cleanup.append({'profile':profile['name'],'engine':browser.engine,'clean_exit':False,'error':repr(error),'exit_code':browser.client.proc.returncode})
    finally:
        fixtures.close()
    after = inputs(); summary = []
    for profile in contract['profiles']:
        for engine in binaries:
            selected = [r for r in rows if r['profile'] == profile['name'] and r['engine'] == engine]
            timing = [r for r in selected if r['track'] == 'timing']; measured = [r for r in timing if r['elapsed_ms'] is not None]
            memory = [r for r in selected if r['track'] == 'memory']; throughput = [b for b in batches if b['profile'] == profile['name'] and b['engine'] == engine]
            all_rows = selected+[s for b in throughput for s in b['samples']]
            cpu = [r['tree_cpu_ms'] for r in timing if r.get('cpu_tree_coverage_met')]
            rss = [r['memory']['sampled_peak_tree_rss_bytes'] for r in memory if r.get('memory',{}).get('coverage_met')]
            rates = [b['workflows_per_second'] for b in throughput if b['workflows_per_second'] is not None]
            summary.append({'engine':engine,'profile':profile['name'],'correct_workflows':sum(r['correct'] for r in all_rows),'planned_workflows':len(all_rows),
                            'output_eligible':all(r['correct'] for r in all_rows),'timing_trials':len(timing),'timing_p50_ms':statistics.median(r['elapsed_ms'] for r in measured) if measured else None,'timing_p95_ms':percentile([r['elapsed_ms'] for r in measured],.95) if measured else None,
                            'median_tree_cpu_ms':statistics.median(cpu) if cpu else None,'cpu_coverage_trials':len(cpu),
                            'memory_trials':len(memory),'memory_coverage_trials':len(rss),'median_sampled_peak_tree_rss_bytes':statistics.median(rss) if rss else None,
                            'throughput_batches':len(throughput),'correct_throughput_batches':len(rates),'median_serial_workflows_per_second':statistics.median(rates) if rates else None,
                            'median_timing_rpc_count':statistics.median(len(r.get('rpc',[])) for r in timing),'median_timing_response_bytes':statistics.median(r.get('response_bytes',0) for r in timing)})
    minimum_counts = args.runs >= 30 and args.memory_runs >= 5 and args.batches >= 5 and args.batch_size >= 10
    eligibility = {}
    for profile in contract['profiles']:
        selected = [s for s in summary if s['profile'] == profile['name']]
        warmup_ok = all(w['correct'] for w in warmups if w['profile'] == profile['name'])
        closed = all(x['clean_exit'] and x['exit_code'] == 0 for x in cleanup if x['profile'] == profile['name'])
        base = minimum_counts and before == after and warmup_ok and closed and all(s['output_eligible'] for s in selected)
        eligibility[profile['name']] = {'timing':base,'CPU':base and all(s['cpu_coverage_trials'] == args.runs for s in selected),'sampled_memory':base and all(s['memory_coverage_trials'] == args.memory_runs for s in selected),'serial_throughput':base and all(s['correct_throughput_batches'] == args.batches for s in selected)}
    module_capture=fixtures.module_capture()
    expected_files=sorted(['warm-module-main.js','warm-module-store.js','warm-module-format.js','warm-module-shared.js'])
    expected_graphs=2*(1+args.runs+args.memory_runs+args.batches*args.batch_size)
    module_evidence={'expected_graphs':expected_graphs,'actual_graphs':len(module_capture),'expected_files':expected_files,'verified':len(module_capture)==expected_graphs and all(sorted(v)==expected_files for v in module_capture.values())}
    for metric in eligibility['module-graph-live-bindings']:
        eligibility['module-graph-live-bindings'][metric] &= module_evidence['verified']
    mapped_capture=fixtures.mapped_capture()
    mapped_files=sorted(['mapped-main.js','mapped-format.js','mapped-config.json'])
    mapped_evidence={'expected_graphs':expected_graphs,'actual_graphs':len(mapped_capture),'expected_files':mapped_files,'verified':len(mapped_capture)==expected_graphs and all(sorted(v)==mapped_files for v in mapped_capture.values())}
    for metric in eligibility['import-map-json-sri']:
        eligibility['import-map-json-sri'][metric] &= mapped_evidence['verified']
    sheet_capture=fixtures.sheet_capture()
    sheet_files=sorted(['external-main.css','external-theme.css'])
    sheet_evidence={'expected_graphs':expected_graphs,'actual_graphs':len(sheet_capture),'expected_files':sheet_files,'verified':len(sheet_capture)==expected_graphs and all(sorted(v)==sheet_files for v in sheet_capture.values())}
    for metric in eligibility['external-css-import']:
        eligibility['external-css-import'][metric] &= sheet_evidence['verified']
    report = {'generated_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'source_git_base':subprocess.check_output(['git','rev-parse','HEAD'],cwd=ROOT,text=True).strip(),'source_worktree_dirty':bool(subprocess.check_output(['git','status','--porcelain'],cwd=ROOT,text=True).strip()),
              'scope':'six existing shared warm MCP workflows plus import-map/JSON/SRI and inline/external CSS cascade candidates, including a real static module diamond graph/live binding, a cross-origin Request/POST/preflight/cache diagnostic and a selection/typing diagnostic; published Obscura browser_type appends irrespective of selection, so that diagnostic is not a cross-engine performance comparison; refs/selectors/focus/wire work differ explicitly; no broad browser/security superiority claim',
              'host':platform.platform(),'psutil':psutil.__version__, **before,'inputs_unchanged':before == after,'memory_sampler_probe':memory_probe,
              'sheet_http_capture':sheet_capture,'image_http_capture':fixtures.image_records,'image_http_evidence':{'expected_page_loads':expected_graphs,'actual_page_loads':len(fixtures.image_records),'complete_graphs':sum(sorted(v)==['checker.png','portrait.png'] for v in fixtures.image_records.values()),'expected_files':['checker.png','portrait.png']},'sheet_http_evidence':sheet_evidence,'mapped_http_capture':mapped_capture,'mapped_http_evidence':mapped_evidence,'module_http_capture':module_capture,'module_http_evidence':module_evidence,'http_post_capture':fixtures.capture(),'fixture_origins':[fixtures.origin,fixtures.other],'obscura_artifact':json.loads((ROOT/'benchmarks/obscura-artifact.json').read_text()),'contract':contract,'settings':vars(args),'metadata':metadata,
              'notes':['Both use MCP stdio protocol 2024-11-05, current snapshots, common selector timeout and fixture. Keyboard uses Rook native ref vs pinned Obscura selector-only tool; focus and code/keyCode differences are outside the shared semantic contract. Commands/capabilities are retained.','Rook tool responses include native snapshots/metadata even on actions/evaluate. Obscura action/evaluate responses are smaller. Wire bytes and RPC counts are reported; output normalization is not identical wire work.','One full warmup workflow per engine/profile excluded. Reused server/worker, fresh document per navigation. Each profile starts fresh servers; no concurrent timing.','Timing includes serial driver IPC/JSON/canonical output validation. CPU uses Darwin own+waited-child inclusive counters, stable bracketing and equal endpoint descendant sets, read outside timers; no RSS sampling during timing.','Reaped transient child/grandchild CPU stays in ancestor counters, independently checked against wait4. Bracketing rejects observed PID/reap/inventory races; it is not atomic and cannot prove escaped/unreaped helpers. Counter resolution, finite collection spans and background work can affect small deltas.','Five separate memory workflows sample full owned engine process trees, continuing discovery beyond expected minimum; shared pages may be double-counted, transient peaks/processes may be missed. Not PSS or hard/exact peak memory.','Serial throughput batches include all native calls and output checks, exclude setup, and have no CPU/RSS polling. No parallel throughput claim.','Fixture delays (25 ms page timer, 30 ms HTTP response) are equal task work, not startup measurements. Local HTTP server and Python driver are common harness services excluded from engine CPU/RSS.','Different isolation architectures: Rook keeps mandatory macOS sandbox worker; Obscura is its published default MCP binary. Neither is made security-equivalent by protocol matching.','Host is not isolated/fixed-governor. Small differences are not statistical significance/causal claims. Only profiles with all correct outputs and full stated trial counts may support a narrow speed/rate claim.'],
              'minimum_measurement_counts_met':minimum_counts,'comparison_eligibility':eligibility,'cleanup':cleanup,
              'warmups':warmups,'summary':summary,'samples':rows,'throughput_batches':batches}
    output = ROOT/args.output; output.write_text(json.dumps(report,indent=2)+'\n'); print(json.dumps(summary,indent=2))
    if before != after: raise SystemExit('Warm benchmark inputs changed; report ineligible')


if __name__ == '__main__': main()
