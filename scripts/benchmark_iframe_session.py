#!/usr/bin/env python3
"""Paired MCP measurement of owned HTTP iframe workflows."""

import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
from urllib.parse import urlsplit

sys.dont_write_bytecode = True

from benchmark_browsers import probe_memory_sampler
from benchmark_document_history import measure
from benchmark_warm_browsers import Browser, Mismatch
from check_iframe_navigation import EXPECTED as NAVIGATION_OUTPUT, fixtures as navigation_fixtures
from check_iframe_open import fixtures
from check_nested_iframes import fixtures as nested_fixtures
from check_parallel_iframes import EXPECTED as SIBLING_OUTPUT, SHARED_OUTPUT, SIBLINGS, STAGGERED_PATHS, fixtures as sibling_fixtures
from check_iframe_parser import EXPECTED as PARSER_OUTPUT, EXPRESSION as PARSER_EXPRESSION, REQUESTS as PARSER_PATHS, fixture as parser_fixture
from check_iframe_execution import OUTPUT as EXECUTION_OUTPUT, EXPRESSION as EXECUTION_EXPRESSION, PATHS as EXECUTION_PATHS, fixtures as execution_fixtures
from check_iframe_stylesheet import OUTPUT as STYLESHEET_OUTPUT, EXPRESSION as STYLESHEET_EXPRESSION, PATHS as STYLESHEET_PATHS, fixtures as stylesheet_fixtures
from check_iframe_messages import MESSAGE_BENCHMARK_PAGES, message_fixture
from check_iframe_window_routing import ROUTING_BENCHMARK_PAGES, window_routing_fixture
import check_nested_frame_prefetch as nested_prefetch
from check_session_open import ref, require
from checkpoint import frozen

ROOT = Path(__file__).resolve().parents[1]
OBSCURA_SHA256 = 'f38b86b84c97e679f20ef814eeb26198bfbd6451fe7a7fcadf4c3049395b012f'
EXPECTED_REQUESTS = [('/reference', ''), ('/docs/child', '')]
EXPECTED = dict(initial=['Frame document', 'Ready'], filled='Rook', result='AI: Rook')
CHILD_SCOPE = 'const child = document.querySelector("#target").contentDocument;'
NAVIGATION_REQUESTS = [dict(method='GET', path=path, cookie='', origin=None, body='')
                       for path in ('/shell', '/home', '/docs/redirect', '/landing')]
NAVIGATION_CONTRACT = dict(initial='Frame Home', output=NAVIGATION_OUTPUT)
FORM_SCOPE = ('Verify child title and initial state, fill the input, click the button and extract its result. '
              'The optional response delay applies to the parent and initial child documents.')
LINK_SCOPE = ('Verify child title, click the same relative link and wait for the destination after an HTTP redirect. '
              'Compare the resulting child path, title, text and unchanged parent path and iframe src attribute. '
              'The optional response delay applies to the redirect and its destination.')
NESTED_REQUESTS = [dict(path=path, cookie='') for path in ('/bench-top', '/bench-middle', '/bench-leaf')]
NESTED_CONTRACT = dict(title_text='Leaf title', hit='yes', paths=['/bench-top', '/bench-middle', '/bench-leaf'])
NESTED_SCOPE = ('Click the grandchild button and verify its new attribute, authored title text and all three paths. '
                'The optional response delay applies to each of the three documents.')
SIBLING_REQUESTS = [dict(path=path, cookie='') for path in sorted(('/siblings', '/left', '/left.js', '/right', '/right.js'))]
SIBLING_SCOPE = ('Read the two sibling documents after their two blocking external scripts execute. '
                 'The optional response delay applies to each script response. '
                 'The contract compares the exact request multiset independently of scheduler order.')
STAGGERED_REQUESTS = [dict(path=path, cookie='') for path in STAGGERED_PATHS]
STAGGERED_SCOPE = ('Read both sibling script results with a 75 ms response delay on the first document '
                   'and on the second document’s script. The profile delay applies to both scripts. '
                   'The exact multiset of five requests must match.')
PARSER_REQUESTS = [dict(path=path, cookie='') for path in PARSER_PATHS]
PARSER_SCOPE = ('Read the parent after its parser-blocking external script and read the eager iframe heading. '
                'The optional response delay applies independently to the script and the iframe document. '
                'The contract compares the exact request multiset independently of scheduler order.')
EXECUTION_REQUESTS = [dict(path=path, cookie='') for path in EXECUTION_PATHS]
EXECUTION_SCOPE = ('Read DOM updates from the parent parser-blocking script and the child external script. '
                   'The optional response delay applies independently to both scripts. '
                   'The contract compares the exact request multiset independently of scheduler order.')
PREPARED_WORKER_SCOPE = ('Read DOM updates from two parser scripts. The delay applies independently to '
                         'the eager child HTML and the two external scripts. The contract compares the '
                         'exact request multiset independently of scheduler order.')
STYLESHEET_REQUESTS = [dict(path=path, cookie='') for path in STYLESHEET_PATHS]
STYLESHEET_SCOPE = ('Read the parent computed color from the external stylesheet and the child heading '
                    'changed by its external script. The delay applies independently to the stylesheet and '
                    'the child script. The contract compares the exact request multiset.')
MESSAGE_OUTPUT = 'Rook ready'
MESSAGE_REQUESTS = [dict(path=path, cookie='') for path in sorted(MESSAGE_BENCHMARK_PAGES)]
MESSAGE_SCOPE = ('Send a structured parent-to-child ping and read the child reply in the parent DOM. '
                 'Both document GETs are delayed equally and the exact request multiset is required.')
ROUTING_OUTPUT = 'Nested reply'
ROUTING_REQUESTS = [dict(path=path, cookie='') for path in sorted(ROUTING_BENCHMARK_PAGES)]
ROUTING_SCOPE = ('A grandchild sends to top, receives a question on its reply endpoint, and updates '
                 'the top DOM. Each of the three document GETs is delayed independently.')
NESTED_PREFETCH_REQUESTS = [dict(path=path, cookie='') for path in nested_prefetch.BENCHMARK_PATHS]
NESTED_PREFETCH_SCOPE = ('Read the middle frame and grandchild headings after both external scripts. '
                         'The middle script response always adds 75 ms. '
                         'The profile delay applies independently to all five responses.')


class IframeBrowser(Browser):
    def __init__(self, engine, binary, origin, requests):
        super().__init__(engine, binary, origin, {})
        self.requests = requests
        self.automatic = engine == 'rook' and any(
            tool['name'] == 'rook_session_create'
            and tool['inputSchema']['properties'].get('automatic_frames', {}).get('default') is True
            for tool in self.info['tools']
        )

    def open_current(self, parent):
        child = self.rook('open_frame', ref=ref(parent, 'target'))
        if self.automatic and not any(item.get('session') == child['session']
                                      for item in parent.get('iframe_loads', [])):
            raise Mismatch('reuse automatically loaded iframe', parent.get('iframe_loads', []), child['session'])
        return child

    def workflow(self, _profile, origin):
        start = len(self.requests)
        if self.engine == 'rook':
            parent = self.navigate(origin + '/reference')
            child = self.open_current(parent)
            session = child['session']

            def call(method, **params):
                return json.loads(self.client.tool('rook_' + method, {'session': session, **params}))

            try:
                snapshot = child['page']['snapshot']
                body = next(n['text'] for n in snapshot['nodes'] if n['attributes'].get('id') == 'result')
                initial = [snapshot['title'], body]
                filled_page = call('fill', ref=ref(child, 'entry'), value='Rook')
                filled = next(n['value'] for n in filled_page['page']['snapshot']['nodes']
                              if n['attributes'].get('id') == 'entry')
                call('click', ref=ref(filled_page, 'submit'))
                extracted = call('extract', selector='#result')
                result, = json.loads(extracted['page']['result'])
            finally:
                call('session_close')
        else:
            self.navigate(origin + '/reference')

            def evaluate(statements):
                return self.evaluate(f'JSON.stringify((() => {{ {CHILD_SCOPE} {statements} }})())')

            initial = evaluate('return [child.title, child.querySelector("#result").textContent];')
            filled = evaluate('''
                const input = child.querySelector("#entry");
                input.value = "Rook";
                input.dispatchEvent(new Event("input", {bubbles:true}));
                input.dispatchEvent(new Event("change", {bubbles:true}));
                return input.value;
            ''')
            evaluate('child.querySelector("#submit").click(); return true;')
            result = evaluate('return child.querySelector("#result").textContent;')
        actual = dict(initial=initial, filled=filled, result=result)
        if actual != EXPECTED:
            raise Mismatch('child form workflow', actual, EXPECTED)
        requests = [row[1:] for row in self.requests[start:]]
        if requests != EXPECTED_REQUESTS:
            raise Mismatch('owned HTTP paths and Cookie header', requests, EXPECTED_REQUESTS)
        return dict(actual=actual, requests=requests)


def iframe_fixture(delay, requests):
    return fixtures(requests, {}, benchmark_delay=delay)


class NavigationBrowser(IframeBrowser):
    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + '/shell')
        parent_expression = 'JSON.stringify([location.pathname,document.querySelector("iframe").getAttribute("src")])'
        if self.engine == 'rook':
            child = self.open_current(parent)
            session = child['session']
            try:
                initial = child['page']['snapshot']['title']
                result = json.loads(self.client.tool('rook_click', {'session': session, 'ref': ref(child, 'next')}))
                page = result['page']
                text = next(n['text'] for n in page['snapshot']['nodes'] if n['attributes'].get('id') == 'result')
                output = [urlsplit(page['url']).path, page['snapshot']['title'], text]
                owner = json.loads(self.rook('evaluate', source=parent_expression, capture_snapshot=False)['page']['result'])
            finally:
                self.client.tool('rook_session_close', {'session': session})
        else:
            initial = self.evaluate('JSON.stringify(document.querySelector("iframe").contentDocument.title)')
            output = self.evaluate('''(async () => {
                const frame = document.querySelector('iframe');
                await new Promise((resolve, reject) => {
                    const deadline = setTimeout(() => reject(Error('iframe load deadline')), 3000);
                    frame.addEventListener('load', () => { clearTimeout(deadline); resolve(); }, {once:true});
                    frame.contentDocument.querySelector('#next').click();
                });
                const child = frame.contentDocument;
                return JSON.stringify([child.location.pathname, child.title, child.querySelector('#result').textContent]);
            })()''')
            owner = self.evaluate(parent_expression)
        actual = dict(initial=initial, output=[output, owner])
        if actual != NAVIGATION_CONTRACT:
            raise Mismatch('child link navigation workflow', actual, NAVIGATION_CONTRACT)
        requests = self.requests[start:]
        if requests != NAVIGATION_REQUESTS:
            raise Mismatch('child link HTTP transcript', requests, NAVIGATION_REQUESTS)
        return dict(actual=actual, requests=requests)


def navigation_fixture(delay, requests):
    return navigation_fixtures(requests, {}, delay=delay)


class NestedBrowser(IframeBrowser):
    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + '/bench-top')
        if self.engine == 'rook':
            first, = parent['iframe_loads']
            second, = first['iframe_loads']

            def call(method, session, **params):
                return json.loads(self.client.tool('rook_' + method, dict(session=session, **params)))

            try:
                middle = call('snapshot', first['session'])
                leaf = call('open_frame', first['session'], ref=ref(middle, 'inner'))
                if leaf['session'] != second['session']:
                    raise Mismatch('reuse automatically loaded grandchild', leaf['session'], second['session'])
                clicked = call('click', leaf['session'], ref=ref(leaf, 'hit'))
                output = json.loads(call('evaluate', leaf['session'], capture_snapshot=False, source='''JSON.stringify({
                    title_text: document.querySelector('title').textContent,
                    hit: document.querySelector('#hit').getAttribute('data-hit')
                })''')['page']['result'])
                actual = dict(output, paths=[urlsplit(page['page']['url']).path for page in (parent, middle, clicked)])
            finally:
                call('session_close', first['session'])
        else:
            actual = self.evaluate('''JSON.stringify((() => {
                const middle = document.querySelector('#outer').contentDocument;
                const leaf = middle.querySelector('#inner').contentDocument;
                const button = leaf.querySelector('#hit');
                button.click();
                return {title_text:leaf.querySelector('title').textContent, hit:button.getAttribute('data-hit'),
                        paths:[location.pathname,middle.location.pathname,leaf.location.pathname]};
            })())''')
        if actual != NESTED_CONTRACT:
            raise Mismatch('nested child workflow', actual, NESTED_CONTRACT)
        requests = [{k: v for k, v in row.items() if k != 'port'} for row in self.requests[start:]]
        if requests != NESTED_REQUESTS:
            raise Mismatch('nested child HTTP transcript', requests, NESTED_REQUESTS)
        return dict(actual=actual, requests=requests)


def nested_fixture(delay, requests):
    return nested_fixtures(requests, {}, delay=delay)


class SiblingBrowser(IframeBrowser):
    path = '/siblings'
    expected_requests = SIBLING_REQUESTS

    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + self.path)
        if self.engine == 'rook':
            sessions = {item['node']: item['session'] for item in parent['iframe_loads']}
            actual = {}
            try:
                for name in SIBLINGS:
                    node = next(node['id'] for node in parent['page']['snapshot']['nodes']
                                if node['attributes'].get('id') == name)
                    result = self.rook('extract', session=sessions[node], selector='#result')['page']['result']
                    actual[name], = json.loads(result)
            finally:
                for session in sessions.values():
                    self.rook('session_close', session=session)
        else:
            actual = self.evaluate(SHARED_OUTPUT)
        if actual != SIBLING_OUTPUT:
            raise Mismatch('sibling script results', actual, SIBLING_OUTPUT)
        requests = sorted(self.requests[start:], key=lambda row: row['path'])
        if requests != self.expected_requests:
            raise Mismatch('sibling HTTP transcript', requests, self.expected_requests)
        return dict(actual=actual, requests=requests)


def sibling_fixture(delay, requests):
    return sibling_fixtures(requests, {}, delay=delay)


class StaggeredSiblingBrowser(SiblingBrowser):
    path = '/staggered'
    expected_requests = STAGGERED_REQUESTS


def staggered_sibling_fixture(delay, requests):
    return sibling_fixtures(requests, {}, delay=delay, stagger_ms=75)


class ParserOverlapBrowser(IframeBrowser):
    path = '/parser-root'
    expected = PARSER_OUTPUT
    expression = PARSER_EXPRESSION
    expected_requests = PARSER_REQUESTS

    def parent_value(self):
        value, = json.loads(self.rook('extract', selector='#parent')['page']['result'])
        return value

    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + self.path)
        if self.engine == 'rook':
            child = self.open_current(parent)
            try:
                parent_value = self.parent_value()
                child_values = json.loads(self.rook('extract', session=child['session'], selector='h1')['page']['result'])
                actual = dict(parent=parent_value, child=child_values[0])
            finally:
                self.rook('session_close', session=child['session'])
        else:
            actual = self.evaluate(self.expression)
        if actual != self.expected:
            raise Mismatch('parser and iframe workflow', actual, self.expected)
        requests = sorted(self.requests[start:], key=lambda row: row['path'])
        if requests != self.expected_requests:
            raise Mismatch('parser and iframe HTTP transcript', requests, self.expected_requests)
        return dict(actual=actual, requests=requests)


def parser_overlap_fixture(delay, requests):
    return parser_fixture(requests, {}, delay=delay)


class ParserExecutionBrowser(ParserOverlapBrowser):
    path = '/execute'
    expected = EXECUTION_OUTPUT
    expression = EXECUTION_EXPRESSION
    expected_requests = EXECUTION_REQUESTS


def parser_execution_fixture(delay, requests):
    return execution_fixtures(requests, {}, delay=delay)


def prepared_worker_fixture(delay, requests):
    return execution_fixtures(requests, {}, delay=delay, document_delay=delay)


class StylesheetBrowser(ParserOverlapBrowser):
    path = '/stylesheet'
    expected = STYLESHEET_OUTPUT
    expression = STYLESHEET_EXPRESSION
    expected_requests = STYLESHEET_REQUESTS

    def parent_value(self):
        return self.evaluate("JSON.stringify(getComputedStyle(document.querySelector('#parent')).color)")


def stylesheet_fixture(delay, requests):
    return stylesheet_fixtures(requests, {}, delay=delay)


class NestedPrefetchBrowser(IframeBrowser):
    def workflow(self, _profile, origin):
        start = len(self.requests)
        top = self.navigate(origin + '/nested')
        if self.engine == 'rook':
            middle, = top['iframe_loads']
            try:
                leaf, = middle['iframe_loads']
                actual = [
                    self.rook('evaluate', session=frame['session'], source=expression,
                              capture_snapshot=False)['page']['result']
                    for frame, expression in ((middle, nested_prefetch.MIDDLE_TEXT),
                                              (leaf, nested_prefetch.LEAF_TEXT))
                ]
            finally:
                self.rook('session_close', session=middle['session'])
        else:
            actual = self.evaluate(nested_prefetch.BENCHMARK_REFERENCE)
        requests = sorted(self.requests[start:], key=lambda row: row['path'])
        if actual != nested_prefetch.BENCHMARK_OUTPUT or requests != NESTED_PREFETCH_REQUESTS:
            raise Mismatch('nested parser-blocking script workflow', [actual, requests],
                           [nested_prefetch.BENCHMARK_OUTPUT, NESTED_PREFETCH_REQUESTS])
        return dict(actual=actual, requests=requests)


def nested_prefetch_fixture(delay, requests):
    return nested_prefetch.fixture(requests, {}, delay=delay)


class WindowRoutingBrowser(IframeBrowser):
    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + '/route-root')
        child = None
        if self.engine == 'rook':
            item, = parent['iframe_loads']
            child = item['session']
        try:
            self.contract['wait_timeout_ms'] = 350
            if not self.wait('#answer[data-routed]'):
                raise Mismatch('nested reply reached the top window', False, True)
            output = self.evaluate("JSON.stringify(document.querySelector('#answer').textContent)")
        finally:
            if child:
                self.rook('session_close', session=child)
        requests = sorted(self.requests[start:], key=lambda row: row['path'])
        if output != ROUTING_OUTPUT or requests != ROUTING_REQUESTS:
            raise Mismatch('nested window routing workflow', [output, requests], [ROUTING_OUTPUT, ROUTING_REQUESTS])
        return dict(output=output, requests=requests)


class MessagingBrowser(IframeBrowser):
    def workflow(self, _profile, origin):
        start = len(self.requests)
        parent = self.navigate(origin + '/message-root')
        child = None
        if self.engine == 'rook':
            item, = parent['iframe_loads']
            child = item['session']
        try:
            sent = self.evaluate("""JSON.stringify((()=>{
                const frame=document.querySelector('#target').contentWindow;
                if(typeof frame?.postMessage!=='function')return false;
                frame.postMessage({kind:'ping',items:['Rook','ready']},location.origin);
                return true;
            })())""")
            if not sent:
                raise Mismatch('child window postMessage support', sent, True)
            self.contract['wait_timeout_ms'] = 350
            ready = self.wait('#message[data-reply]')
            if not ready:
                raise Mismatch('child reply reached the parent DOM', ready, True)
            output = self.evaluate("JSON.stringify(document.querySelector('#message').textContent)")
        finally:
            if child:
                self.rook('session_close', session=child)
        requests = sorted(self.requests[start:], key=lambda row: row['path'])
        if output != MESSAGE_OUTPUT or requests != MESSAGE_REQUESTS:
            raise Mismatch('frame message workflow', [output, requests], [MESSAGE_OUTPUT, MESSAGE_REQUESTS])
        return dict(output=output, requests=requests)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--rook', type=Path, required=True)
    parser.add_argument('--obscura', type=Path, default=ROOT/'target/obscura-baseline/obscura')
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--workflow', choices=('form', 'navigation', 'nested', 'siblings', 'staggered-siblings',
                        'parser-overlap', 'parser-execution', 'prepared-worker', 'stylesheet',
                        'messaging', 'window-routing', 'nested-prefetch'), default='form')
    parser.add_argument('--baseline', type=Path, help='Compare against an earlier Rook executable pair')
    parser.add_argument('--reverse', action='store_true')
    parser.add_argument('--rook-only', action='store_true', help='Measure the frame messaging workflow in Rook alone')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    require(1 <= args.runs <= 100, 'Timing trials must be in [1,100]')
    require(not args.rook_only or (args.workflow in ('messaging', 'window-routing') and args.baseline is None),
            'Rook-only measurement requires the messaging workflow')
    comparison = None if args.rook_only else ('baseline' if args.baseline else 'obscura')
    binaries = {'rook': args.rook.resolve()}
    if comparison:
        binaries[comparison] = (args.baseline or args.obscura).resolve()
    if args.workflow == 'navigation':
        profile = 'iframe-link-navigation'
        factory, fixture = NavigationBrowser, navigation_fixture
        contract, requests, scope = NAVIGATION_CONTRACT, NAVIGATION_REQUESTS, LINK_SCOPE
    elif args.workflow == 'nested':
        profile = 'nested-iframe-click-read'
        factory, fixture = NestedBrowser, nested_fixture
        contract, requests, scope = NESTED_CONTRACT, NESTED_REQUESTS, NESTED_SCOPE
    elif args.workflow == 'siblings':
        profile = 'sibling-iframe-script-load'
        factory, fixture = SiblingBrowser, sibling_fixture
        contract, requests, scope = SIBLING_OUTPUT, SIBLING_REQUESTS, SIBLING_SCOPE
    elif args.workflow == 'staggered-siblings':
        profile = 'sibling-iframe-document-and-script-overlap'
        factory, fixture = StaggeredSiblingBrowser, staggered_sibling_fixture
        contract, requests, scope = SIBLING_OUTPUT, STAGGERED_REQUESTS, STAGGERED_SCOPE
    elif args.workflow == 'parser-overlap':
        profile = 'iframe-http-overlap-with-parser'
        factory, fixture = ParserOverlapBrowser, parser_overlap_fixture
        contract, requests, scope = PARSER_OUTPUT, PARSER_REQUESTS, PARSER_SCOPE
    elif args.workflow == 'parser-execution':
        profile = 'iframe-script-overlap-with-parser'
        factory, fixture = ParserExecutionBrowser, parser_execution_fixture
        contract, requests, scope = EXECUTION_OUTPUT, EXECUTION_REQUESTS, EXECUTION_SCOPE
    elif args.workflow == 'prepared-worker':
        profile = 'iframe-worker-preparation-during-document-fetch'
        factory, fixture = ParserExecutionBrowser, prepared_worker_fixture
        contract, requests, scope = EXECUTION_OUTPUT, EXECUTION_REQUESTS, PREPARED_WORKER_SCOPE
    elif args.workflow == 'stylesheet':
        profile = 'iframe-script-overlap-with-stylesheet'
        factory, fixture = StylesheetBrowser, stylesheet_fixture
        contract, requests, scope = STYLESHEET_OUTPUT, STYLESHEET_REQUESTS, STYLESHEET_SCOPE
    elif args.workflow == 'messaging':
        profile = 'iframe-message-round-trip'
        factory, fixture = MessagingBrowser, message_fixture
        contract, requests, scope = MESSAGE_OUTPUT, MESSAGE_REQUESTS, MESSAGE_SCOPE
    elif args.workflow == 'window-routing':
        profile = 'nested-window-round-trip'
        factory, fixture = WindowRoutingBrowser, window_routing_fixture
        contract, requests, scope = ROUTING_OUTPUT, ROUTING_REQUESTS, ROUTING_SCOPE
    elif args.workflow == 'nested-prefetch':
        profile = 'nested-iframe-parser-overlap'
        factory, fixture = NestedPrefetchBrowser, nested_prefetch_fixture
        contract, requests, scope = nested_prefetch.BENCHMARK_OUTPUT, NESTED_PREFETCH_REQUESTS, NESTED_PREFETCH_SCOPE
    else:
        profile = 'iframe-fill-click-read'
        factory, fixture = IframeBrowser, iframe_fixture
        contract, requests, scope = EXPECTED, EXPECTED_REQUESTS, FORM_SCOPE

    def inputs():
        exe = {**binaries, 'rook-worker': binaries['rook'].with_name('rook-worker')}
        if args.baseline:
            exe['baseline-worker'] = binaries['baseline'].with_name('rook-worker')
        return dict(source_files_sha256=frozen(), executables_sha256={
            name: sha256(binary.read_bytes()).hexdigest() for name, binary in exe.items()})

    def browser_factory(engine, binary, origin, hits):
        return factory('rook' if engine == 'baseline' else engine, binary, origin, hits)

    rook_processes = 4 if args.workflow in ('nested', 'siblings', 'staggered-siblings',
                                          'window-routing', 'nested-prefetch') else 3
    before = inputs()
    if comparison == 'obscura':
        require(before['executables_sha256']['obscura'] == OBSCURA_SHA256, 'Obscura v0.2.9 pin mismatch')
    memory = probe_memory_sampler()
    require(memory['verified'], 'Memory sampler failed to identify a delayed descendant')
    load = os.getloadavg()
    results = {}
    for delay in ((25, 0) if args.reverse else (0, 25)):
        results[delay] = measure(
            binaries, delay, args.runs, args.reverse, profile_name=profile,
            browser_factory=browser_factory, fixture_factory=fixture,
            requests_per_workflow=len(requests),
            memory_minimums={'rook': rook_processes, comparison: rook_processes if args.baseline else 1},
            engines=tuple(binaries),
        )
        print(f'Iframe workflow with {delay} ms per HTTP response completed', flush=True)

    unchanged = before == inputs()
    boundary = ('Both Rook versions use the same public AI commands and include child-session retirement.'
                if args.baseline else
                'Obscura uses DOM evaluation through contentDocument. Rook uses its trusted native tools and '
                'includes child-session retirement. Viewport rendering, wire responses and isolation architectures differ.')
    if args.rook_only:
        boundary = 'Rook uses its managed iframe session and includes child-session retirement.'
    report = dict(
        generated_utc=datetime.now(timezone.utc).isoformat(),
        git_commit=subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        host=platform.platform(), load_before=load, load_after=os.getloadavg(),
        workflow=args.workflow, comparison=comparison, contract=contract, expected_requests=requests,
        results=results, reverse=args.reverse,
        timing_runs=args.runs, memory_runs=5, throughput_batches=5, batch_size=10,
        inputs_unchanged=unchanged, memory_probe=memory, **before,
        scope='Parent and child HTML are served over owned HTTP. ' + scope + ' ' + boundary +
              ' CPU is bracketed process-tree'
              f' accounting including waited descendants. RSS is sampled and requires all {rook_processes} Rook processes.'
              ' Measurements exclude the fixture server and driver from engine resource accounting.',
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + '\n')
    require(unchanged, 'Frozen benchmark inputs changed')
    require(all(s['eligible'] for case in results.values() for s in case['summary'].values()),
            'Incomplete or mismatched workflows; see captured samples')


if __name__ == '__main__':
    main()
