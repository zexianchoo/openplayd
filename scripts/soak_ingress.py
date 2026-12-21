"""T7 software-only test: 100 publications through a single local L16 daemon."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import re
import socket
import struct
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target/debug' / ('openplayd.exe' if os.name == 'nt' else 'openplayd')
COUNT = 100
LIMIT = 2


def check(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def rss(pid):
    if os.name != 'posix':
        return 'unavailable'
    result = subprocess.run(['ps', '-o', 'rss=', '-p', str(pid)], check=True,
                            timeout=LIMIT, capture_output=True)
    return int(result.stdout)


def publish(port, marker, pid):
    with socket.create_connection(('127.0.0.1', port), timeout=LIMIT) as sock, sock.makefile('rb') as reader:
        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

        def request(seq, method, headers=b'', body=b''):
            hdr = f'{method} / RTSP/1.0\r\nCSeq: {seq}\r\n'.encode()
            sock.sendall(hdr + headers + b'\r\n' + body)
            check(reader.readline(128) == b'RTSP/1.0 200 OK\r\n', method)
            fields = {}
            for _ in range(10):
                line = reader.readline(256)
                if line == b'\r\n':
                    break
                key, value = line.split(b': ', 1)
                fields[key] = value.strip()
            else:
                raise RuntimeError('missing header terminator')
            check(fields[b'CSeq'] == str(seq).encode() and fields[b'Content-Length'] == b'0', method)
            return fields

        sdp = b'v=0\r\nm=audio 0 RTP/AVP 10\r\n'
        request(1, 'ANNOUNCE', b'Content-Type: application/sdp\r\nContent-Length: %d\r\n' % len(sdp), sdp)
        setup = request(2, 'SETUP', b'Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n')
        session = b'Session: ' + setup[b'Session'] + b'\r\n'
        request(3, 'RECORD', session)
        sock.sendall(struct.pack('!BBHBBHIII', 36, 0, 16, 128, 10, 1, 1, marker, marker))
        if marker % 10 == 0:
            print(f'cycle={marker} daemon_rss_kib={rss(pid)}')
        start = time.monotonic()
        request(4, 'TEARDOWN', session)
        check(reader.read(1) == b'', 'session did not close')
        elapsed = time.monotonic() - start
        check(elapsed < LIMIT, 'late session shutdown')
        return elapsed


def main():
    cmd = [BIN, '--receive', 'l16', '0', '--sessions', str(COUNT)]
    with ThreadPoolExecutor(1) as pool, subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
        try:
            line = pool.submit(child.stderr.readline, 128).result(timeout=5)
            match = re.fullmatch(rb'openplayd: RTSP on 127\.0\.0\.1:([0-9]{1,5})\n', line)
            check(match, 'session listener did not start')
            port = int(match[1])
            markers = range(1, COUNT + 1)
            slowest = max(publish(port, n, child.pid) for n in markers)
            out, err = child.communicate(timeout=LIMIT)
            check(child.returncode == 0 and not err, 'daemon exit')
            check(out == b''.join(struct.pack('!I', n) for n in markers), 'sample mismatch')
            print(f'{COUNT} clean sessions, exact markers, max TEARDOWN to EOF {slowest * 1000:.3f} ms')
        finally:
            if child.poll() is None:
                child.kill()


if __name__ == '__main__':
    main()
