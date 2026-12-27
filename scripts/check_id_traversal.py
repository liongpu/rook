#!/usr/bin/env python3
"""Reproducible ID membership and order checks across four separate DOM trees."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from random import Random

from chrome_pipe import CHROME, ChromePipe
from mcp_client import McpClient


IDS = ['', 'a', 'A', 'é', '你', ' ', 'p.q', 'toString', 'x:y']
LEAVES = 30
BRANCHES = 9
STEPS = 48
SOURCE = """JSON.stringify((() => {
    const {names, initial, operations, branches} = DATA;
    const host = document.createElement('div');
    const template = document.createElement('template');
    document.body.append(host, template);
    const shadow = host.attachShadow({mode:'open'});
    const fragment = document.createDocumentFragment();
    const roots = [document, fragment, shadow, template.content];
    const parents = [document.body, ...roots.slice(1)];
    const groups = Array.from({length:branches}, (_,i) => {
        const group = document.createElement('section');
        group.append('before', document.createComment('marker'));
        parents[i % parents.length].append(group);
        return group;
    });
    const items = initial.map((name,i) => {
        const el = i%3 ? document.createElement('i') :
            document.createElementNS('http://www.w3.org/2000/svg','g');
        el.setAttribute('id', names[name]);
        groups[i % groups.length].append(el);
        return el;
    });
    const results = [];
    function check() {
        for (const root of roots) {
            for (const name of names) {
                const found = root.getElementById(name);
                results.push(found === null ? -1 : items.indexOf(found) < 0 ? -2 : items.indexOf(found));
            }
        }
    }
    check();
    for (const [op,i,j] of operations) {
        switch (op) {
            case 0: items[i].setAttribute('id',names[j]); break;
            case 1: items[i].removeAttribute('id'); break;
            case 2: items[i].setAttributeNS('urn:other','p:id',names[j]); break;
            case 3: items[i].remove(); break;
            case 4: groups[j].prepend(items[i]); break;
            case 5: groups[j].append(items[i]); break;
            case 6: parents[j].prepend(groups[i]); break;
            case 7: parents[j].append(groups[i]); break;
        }
        check();
    }
    return results;
})())"""


def generate(seed):
    rng = Random(seed)
    groups = [list(range(n, LEAVES, BRANCHES)) for n in range(BRANCHES)]
    trees = [list(range(n, BRANCHES, 4)) for n in range(4)]
    names = [rng.randrange(len(IDS)) for _ in range(LEAVES)]
    data = dict(names=IDS, initial=names.copy(), operations=[], branches=BRANCHES)
    expected = []

    def capture():
        for tree in trees:
            first = [-1] * len(IDS)
            for group in tree:
                for item in groups[group]:
                    key = names[item]
                    if key and first[key] == -1:
                        first[key] = item
            expected.extend(first)

    capture()
    for _ in range(STEPS):
        op = rng.randrange(8)
        index = rng.randrange(BRANCHES if op >= 6 else LEAVES)
        arg = rng.randrange(4 if op >= 6 else BRANCHES if op >= 4 else len(IDS))
        data['operations'].append([op, index, arg])
        if op == 0:
            names[index] = arg
        elif op == 1:
            names[index] = None
        elif op >= 3:
            containers = trees if op >= 6 else groups
            for container in containers:
                if index in container:
                    container.remove(index)
                    break
            if op in (4, 6):
                containers[arg].insert(0, index)
            elif op in (5, 7):
                containers[arg].append(index)
        capture()
    return SOURCE.replace('DATA', json.dumps(data)), expected


def compare(values, expected):
    if not isinstance(values, list) or len(values) != len(expected):
        return {'bad_length': True}
    bad = [i for i, (a, b) in enumerate(zip(values, expected)) if type(a) is not int or a != b]
    if not bad:
        return {}
    step, offset = divmod(bad[0], 4 * len(IDS))
    tree, key = divmod(offset, len(IDS))
    return dict(errors=len(bad), step=step, tree=tree, key=key, actual=values[bad[0]], expected=expected[bad[0]])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rook', type=Path)
    parser.add_argument('--seed', type=int, default=20261226)
    parser.add_argument('--documents', type=int, default=128)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    if not 1 <= args.documents <= 4096 or args.output.exists():
        parser.error('Choose 1 to 4096 documents and a fresh output file')
    binary = args.rook.resolve(strict=True)
    paths = [binary, binary.with_name('rook-worker'), Path(__file__), CHROME,
             Path(__file__).with_name('chrome_pipe.py'), Path(__file__).with_name('mcp_client.py'),
             CHROME.parents[1]/'Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework']

    def pins():
        return {str(p): sha256(p.read_bytes()).hexdigest() for p in paths}

    rows = []
    before = pins()
    report = dict(pins=before, rows=rows, documents=args.documents, operations_per_document=STEPS,
                  lookups_per_document=4 * len(IDS) * (STEPS + 1), first_seed=args.seed)
    client = McpClient([str(binary), 'mcp'])
    try:
        client.initialize()
        sid = json.loads(client.tool('rook_session_create', {}))['session']
        chrome = ChromePipe()
        try:
            report['chrome'] = chrome.version
            for seed in range(args.seed, args.seed + args.documents):
                source, expected = generate(seed)
                row = dict(seed=seed, source_sha256=sha256(source.encode()).hexdigest(), ok=False)
                rows.append(row)
                client.tool('rook_load', dict(session=sid, html='<!doctype html><body></body>'))
                page = json.loads(client.tool('rook_evaluate', dict(session=sid, source=source)))['page']
                row['rook'] = (compare(json.loads(page['result']), expected) if page['ok']
                               else {'error': page.get('error')})
                session, context = chrome.create('')
                try:
                    row['chrome'] = compare(json.loads(chrome.evaluate(session, source)), expected)
                finally:
                    chrome.call('Target.disposeBrowserContext', dict(browserContextId=context))
                row['ok'] = not row['rook'] and not row['chrome']
        finally:
            chrome.close()
        client.tool('rook_session_close', {'session': sid})
    finally:
        client.close(strict=False)
        report.update(unchanged=pins() == before, passed=sum(row['ok'] for row in rows))
        args.output.write_text(json.dumps(report, indent=2) + '\n')
    print(report['passed'], 'of', args.documents, 'documents passed with', report['lookups_per_document'], 'lookups each')
    if not report['unchanged'] or report['passed'] != args.documents:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
