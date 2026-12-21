"""Compare the local openplayd process with the synthetic T0 specification."""
import argparse
from concurrent.futures import ThreadPoolExecutor, TimeoutError as ReadTimeout
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / 'tests/fixtures/m0/lifecycle/manifest.json'
DAEMON = ROOT / 'target/debug' / ('openplayd.exe' if os.name == 'nt' else 'openplayd')
TIMEOUT = 5


def check(condition, event):
    # Never echo unexpected child output, request bytes or command arguments.
    if not condition:
        raise SystemExit(f'failed: first mismatch at {event}')


@contextmanager
def step(event):
    try:
        yield
    except (OSError, ReadTimeout, subprocess.TimeoutExpired) as error:
        raise SystemExit(f'failed: {event} ({type(error).__name__})') from None


def rejected(args, expected, event):
    with step(event):
        result = subprocess.run([DAEMON, *args], capture_output=True, timeout=TIMEOUT)
    code, message = expected
    check(result.returncode == code and result.returncode != 0, event + ' exit')
    check(not result.stdout and result.stderr == message.encode(), event + ' diagnostics')


def probe(port, case, phase):
    expected = case['expected']['response'].encode()
    with socket.create_connection(('127.0.0.1', port), timeout=TIMEOUT) as client:
        for segment in case['segments']:
            client.sendall(segment.encode())
        client.shutdown(socket.SHUT_WR)
        with client.makefile('rb') as reply:
            check(reply.read(len(expected) + 1) == expected, phase + ' OPTIONS response')


def cycle(case, default_port, previous=None):
    phase = 'start' if previous is None else 'restart'
    expected = case['expected']
    args = [] if default_port else ['--port', str(previous or 0)]
    with ThreadPoolExecutor(1) as pool, subprocess.Popen(
        [DAEMON, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE
    ) as child:
        try:
            # Wait for this child's bind, never probe a pre-existing service.
            line = pool.submit(child.stderr.readline, 128).result(timeout=TIMEOUT)
            if default_port and previous is None and line == expected['occupied'][1].encode():
                raise SystemExit('blocked: default loopback port 7000 in use')
            match = re.fullmatch(rb'openplayd: RTSP on 127\.0\.0\.1:([0-9]{1,5})\n', line)
            check(match and child.poll() is None, phase + ' loopback bind')
            port = int(match[1])
            check(0 < port <= 65535 and (not default_port or port == 7000), phase + ' port')
            check(line == expected['listening'].format(port=port).encode(), phase + ' diagnostics')
            if previous is None:
                occupied = [] if default_port else ['--port', str(port)]
                rejected(occupied, expected['occupied'], 'occupied')
            else:
                check(previous == port and expected['restart'] == 'same-port', 'restart port')
            with step(phase + ' OPTIONS response'):
                probe(port, case, phase)
            check(child.poll() is None, phase + ' liveness')
            with step(phase + ' shutdown'):
                child.terminate()
                exit_code = child.wait(timeout=TIMEOUT)
            terminated = exit_code == (1 if os.name == 'nt' else -signal.SIGTERM)
            check(terminated and expected['shutdown'] == 'terminated', phase + ' shutdown')
            check(not child.stderr.read(1) and not child.stdout.read(1), phase + ' extra logs')
            return port
        finally:
            if child.poll() is None:
                child.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--default-port', action='store_true', help='require no-argument startup on 7000')
    args = parser.parse_args()
    raw = FIXTURE.read_bytes()
    case = json.loads(raw)
    check(case['baseline'] == 'specification-only', 'baseline')
    check(case['ticks_ms'] == [0] and len(case['segments']) == 1, 'schedule')
    mode = ' --default-port' if args.default_port else ''
    print(f"{case['id']} {case['gate']} specification-only sha256={hashlib.sha256(raw).hexdigest()}")
    print(f'repro: python3 scripts/compare_m0.py{mode}', flush=True)
    if not DAEMON.is_file():
        raise SystemExit('blocked: run cargo build --locked first')
    rejected(case['invalid_args'], case['expected']['invalid'], 'invalid arguments')
    with step('start'):
        port = cycle(case, args.default_port)
    with step('restart'):
        cycle(case, args.default_port, port)
    print('match: invalid arguments, start, occupied port, OPTIONS, shutdown, restart, diagnostics')


if __name__ == '__main__':
    main()
