"""Run a matched, local receiver admission and scrape workload (POSIX, T19)."""
import concurrent.futures
import json
import math
import resource
import selectors
import signal
import socket
import subprocess
import sys
import time


def address(proc, prefix):
    with selectors.DefaultSelector() as selector:
        selector.register(proc.stderr, selectors.EVENT_READ)
        if not selector.select(5):
            raise TimeoutError('receiver startup')
    line = proc.stderr.readline().decode().strip()
    if not line.startswith(prefix + '127.0.0.1:'):
        raise RuntimeError('missing loopback listener')
    return '127.0.0.1', int(line.rsplit(':', 1)[1])


def exchange(addr, request):
    start = time.monotonic_ns()
    with socket.create_connection(addr, timeout=3) as peer:
        peer.sendall(request)
        with peer.makefile('rb') as f:
            response = f.read(32768)
    return (time.monotonic_ns() - start) / 1e6, response


def scrape(addr):
    elapsed, response = exchange(addr, b'GET /metrics HTTP/1.1\r\nHost: localhost\r\n\r\n')
    assert response.startswith(b'HTTP/1.1 200 ')
    text = response.split(b'\r\n\r\n', 1)[1].decode()
    assert text.endswith('\n') and 'private-probe' not in text
    return elapsed, {name: int(value) for line in text.splitlines()
                     if not line.startswith('#') for name, value in [line.split()]}


def sample(addr, count):
    timings = []
    previous = 0
    for _ in range(count):
        elapsed, snapshot = scrape(addr)
        timings.append(elapsed)
        total = snapshot['openplayd_connections_total']
        assert previous <= total <= count
        previous = total
    return timings


def probe(addr, count):
    replies, timings = [], []
    for _ in range(count):
        start = time.monotonic_ns()
        with socket.create_connection(addr, timeout=3) as peer:
            peer.sendall(b'OPTIONS * RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: private-probe\r\n\r\n')
            peer.shutdown(socket.SHUT_WR)
            with peer.makefile('rb') as f:
                status = f.readline(1024)
                replies.append((time.monotonic_ns() - start) / 1e6)
                response = status + f.read(1024)
        assert response.startswith(b'RTSP/1.0 200 OK') and b'CSeq: 1\r\n' in response
        timings.append((time.monotonic_ns() - start) / 1e6)
    return replies, timings


def latency(values):
    ordered = sorted(values)
    return {f'p{pct}_ms': round(ordered[math.ceil(len(values)*pct/100)-1], 3)
            for pct in (50, 95, 99)}


def run(binary, count=100):
    prev = resource.getrusage(resource.RUSAGE_CHILDREN)
    proc = subprocess.Popen([binary, '--metrics', '127.0.0.1:0', '--port', '0'],
                            bufsize=0, stdin=subprocess.DEVNULL,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    try:
        rtsp = address(proc, 'openplayd: RTSP on ')
        http = address(proc, 'openplayd: metrics on ')
        assert scrape(http)[1]['openplayd_connections_total'] == 0
        with socket.create_connection(http, timeout=3) as stalled:
            stalled.sendall(b'GET /metrics HTTP/1.1\r\n')
            with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
                scrapes = pool.submit(sample, http, count)
                replies, probes = probe(rtsp, count)
                pulls = scrapes.result()
        _, denied = exchange(http, b'GET /other HTTP/1.1\r\nHost: localhost\r\n\r\n')
        assert denied.startswith(b'HTTP/1.1 4') and b'openplayd_' not in denied
        for _ in range(20):
            _, totals = scrape(http)
            if totals['openplayd_active_connections'] == 0:
                break
            time.sleep(.01)
        assert totals['openplayd_connections_total'] == count
        assert totals['openplayd_rejections_total'] == totals['openplayd_active_connections'] == 0
        proc.send_signal(signal.SIGINT)
        assert proc.wait(timeout=3) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        proc.stderr.close()
    now = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {'count_each': count, 'status_line': latency(replies),
            'options': latency(probes), 'metrics': latency(pulls),
            'child_cpu_ms': round(1000 * ((now.ru_utime - prev.ru_utime) +
                                         (now.ru_stime - prev.ru_stime)), 2)}


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError('assertions required')
    for i, path in enumerate(sys.argv[1:] or ['target/debug/openplayd']):
        print(json.dumps({'index': i, **run(path)}), flush=True)
