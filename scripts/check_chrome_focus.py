#!/usr/bin/env python3
"""Bounded actual-focus readiness; never skip an inactive input oracle."""
import datetime
import hashlib
import json
from pathlib import Path
import sys
import subprocess
from types import SimpleNamespace
from unittest.mock import patch

sys.dont_write_bytecode = True
from chrome_pipe import ChromePipe, CHROME

ROOT = Path(__file__).resolve().parents[1]


def main():
    rows = []

    def check(name, condition):
        rows.append(dict(name=name, correct=bool(condition)))
        if not condition:
            raise RuntimeError(rows[-1])

    fake = object.__new__(ChromePipe)
    replies = iter([False, False, True])
    calls = []
    fake.evaluate = lambda s, e, timeout: (calls.append((s, e)), next(replies))[1]
    with patch('chrome_pipe.time.sleep') as sleep:
        fake.wait_for_focus('owned')
        check('delayed-focus-is-observed-not-assumed', calls == [('owned', 'document.hasFocus()')]*3 and sleep.call_count == 2)
    fake.evaluate = lambda *_, **kw: False
    with patch('chrome_pipe.time.monotonic', side_effect=[0, 0, 1]), patch('chrome_pipe.time.sleep') as sleep:
        try:
            fake.wait_for_focus('owned')
        except RuntimeError as error:
            check('never-focused-remains-failure', str(error) == 'Chrome input oracle document is inactive' and sleep.call_count == 0)
        else:
            raise RuntimeError('Inactive target accepted')
    calls_before_timeout = []
    def timed_out(*args, **kw):
        calls_before_timeout.append((args,kw))
        raise TimeoutError('owned transport deadline')
    fake.evaluate = timed_out
    try:
        fake.wait_for_focus('owned')
    except TimeoutError:
        check('transport-deadline-does-not-retry-activation-or-input', len(calls_before_timeout)==1 and 0<calls_before_timeout[0][1]['timeout']<=1)
    else:
        raise RuntimeError('Focus transport timeout hidden')
    for timeout in [0, -1, 1.01]:
        try:
            fake.wait_for_focus('owned', timeout)
        except ValueError:
            pass
        else:
            raise RuntimeError('Unbounded focus timeout accepted')
    check('timeout-bounds-preserved', True)
    for mode in ['slow-natural-exit', 'hung-exit']:
        waits, commands, closed, groups, profiles = [], [], [], [], []
        class Process:
            pid = 987654
            returncode = None
            def poll(self): return self.returncode
            def wait(self, timeout=None):
                waits.append(timeout)
                if timeout is not None:
                    if mode == 'hung-exit' or timeout < 8:
                        raise subprocess.TimeoutExpired('owned fake Chrome', timeout)
                    self.returncode = 0
                elif self.returncode is None:
                    self.returncode = -9
                return self.returncode
        owned = object.__new__(ChromePipe)
        owned.proc = Process()
        owned.call = lambda method, **kw: commands.append((method, kw))
        owned.writer, owned.reader = 101, 102
        owned.stderr_reader = SimpleNamespace(join=lambda timeout: None)
        owned.profile = SimpleNamespace(cleanup=lambda: profiles.append(True))
        with patch('chrome_pipe.os.killpg', side_effect=lambda pid,sig: groups.append(pid)), patch('chrome_pipe.os.close', side_effect=closed.append):
            owned.close()
        wanted = 0 if mode == 'slow-natural-exit' else -9
        check(mode+'-bounded-cleanup', waits == [15, None] and commands == [('Browser.close', {'timeout':2})]
              and owned.proc.returncode == wanted and owned.close_status['graceful_wait_timeout'] == (mode == 'hung-exit')
              and groups == [987654] and closed == [101,102] and profiles == [True])
    paths = [Path(__file__), ROOT/'scripts/chrome_pipe.py', CHROME,
             Path('/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/Current/Google Chrome Framework')]
    pins = lambda: {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
    before = pins()
    c = ChromePipe()
    report = dict(generated_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Observed target focus readiness, controlled delayed/never-ready helper states and sixteen actual fresh owned Chrome contexts. No retry of page actions, focus emulation, sandbox/flags change or performance claim.',
                  input_sha256=before, chrome_version=c.version, results=rows, clean_exit=False)
    try:
        contexts = []
        for index in range(16):
            session, context = c.create('<input id=owned>')
            contexts.append(context)
            c.wait_for_focus(session)
            check('actual-fresh-target-focused-'+str(index), c.evaluate(session, 'document.hasFocus()') is True)
            c.call('Target.disposeBrowserContext', dict(browserContextId=context))
        report['fresh_contexts'] = len(contexts)
    finally:
        c.close()
        report['close_status'] = c.close_status
        report['exit_code'] = c.proc.returncode
        report['profile_removed'] = not Path(c.profile.name).exists()
        report['stderr_tail'] = c.stderr_tail.decode(errors='replace')
        report['clean_exit'] = report['exit_code'] == 0 and report['profile_removed']
        report['inputs_unchanged'] = pins() == before
        (ROOT/'reports/latest/chrome-focus.json').write_text(json.dumps(report, indent=2)+'\n')
    check('clean-exit-profile-and-input-pins', report['clean_exit'] and report['inputs_unchanged'])
    # The final check is added after file IO; persist the complete inventory.
    (ROOT/'reports/latest/chrome-focus.json').write_text(json.dumps(report, indent=2)+'\n')
    print(dict(checks=len(rows), clean_exit=report['clean_exit']))


if __name__ == '__main__':
    main()
