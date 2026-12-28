"""T15 short, silent, external sender. Clear ingress only, not native playback."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import socket
import struct
import subprocess as sp
import time

from ..continuity import detector
from .records import fields, number, require

ROOT = Path(__file__).resolve().parents[2]
LOOPBACK = '127.0.0.1'
FRAME = 64 * 48 * 3 // 2
CAP = 1024 * 1024
FFMPEG = ['ffmpeg', '-nostdin', '-loglevel', 'error', '-threads', '1']
CASES = ('probe', 'disabled', 'pcm', 'silence', 'ack-video', 'video', 'repeat', 'gap')


def pictures(ids):
    # Moving vertical bar and frame-dependent chroma. Compare every decoded byte.
    return b''.join(bytes(220 if x//8 == n else 32 for x in range(64))*48
                    + bytes([80+n])*768 + bytes([170-n])*768 for n in ids)


def audio(marker):
    # Stereo PCM frame counter with a different channel signature per publisher.
    return b''.join(struct.pack('!hh', i + marker*2048, -i - marker*1024) for i in range(1024))


@lru_cache(maxsize=6)
def stimulus(case):
    if case in ('pcm', 'silence'):
        return audio(1) + (bytes(len(audio(2))) if case == 'silence' else audio(2)), 4
    ids = list(range(8))
    if case == 'repeat':
        ids[3] = 2
    if case == 'gap':
        del ids[3]
    return pictures(ids), FRAME


def validate_reports(rows, entry, binary):
    """Recheck archived JSON lines without executing a binary or trusting a pass label."""
    require(type(rows) is list and len(rows) == len(CASES), 'missing smoke cases')
    for row, case in zip(rows, CASES):
        keys = 'entry binary case tier elapsed_us exit_rebind_us rebound exit bytes result'.split()
        if case in ('probe', 'disabled'):
            keys.extend(['denied', 'restarted'] if case == 'probe' else ['denied'])
            fields(row, keys)
            require(row['denied'] is True and row.get('restarted', True) is True
                    and number(row['bytes'], 0, 0), 'unexpected disabled output')
        else:
            fields(row, keys + ['fixture', 'unit', 'count', 'first'])
            source, unit = stimulus(case)
            expected = observe(stimulus('pcm' if unit == 4 else 'video')[0], source, unit)
            require(row['fixture'] == hashlib.sha256(source).hexdigest()
                    and row['unit'] == ('stereo-sample' if unit == 4 else 'picture')
                    and number(row['count']) and row['count'] == expected['count']
                    and row['first'] == expected['first']
                    and (row['first'] is None or number(row['first']))
                    and number(row['bytes'], 1, CAP) and (unit != 4 or row['bytes'] == len(source)),
                    f'invalid smoke observation: {case}')
        require(row['entry'] == entry and row['binary'] == binary and row['case'] == case
                and row['tier'] == 'clear-loopback' and row['result'] == 'pass'
                and row['rebound'] is True and number(row['elapsed_us'])
                and number(row['exit_rebind_us'], 0, row['elapsed_us'])
                and number(row['exit']) and row['exit'] == int(case == 'disabled'), 'invalid smoke identity or exit')


def observe(expected, actual, unit):
    require(expected and len(expected) % unit == 0, 'empty or partial source')
    first = next((i for i in range(max(len(expected), len(actual)) // unit + 1)
                  if expected[i*unit:(i+1)*unit] != actual[i*unit:(i+1)*unit]), None)
    return dict(count=len(actual)//unit, first=first)


def check(found, count, first):
    require(found == dict(count=count, first=first), 'unexpected output or missed control')


def ready(line):
    match = re.fullmatch(rb'openplayd: RTSP on 127\.0\.0\.1:([0-9]{1,5})\n', line)
    require(match and 0 < int(match[1]) <= 65535, 'invalid listener')
    return int(match[1])


@contextmanager
def running(executable, args):
    # Keep the two pipes drained independently. Bound both even on a bad binary.
    with ThreadPoolExecutor(2) as pool, sp.Popen(
            [executable, *args], stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE) as child:
        try:
            output = pool.submit(child.stdout.read, CAP+1)
            port = ready(pool.submit(child.stderr.readline, 128).result(timeout=10))
            errors = pool.submit(child.stderr.read, 4097)
            yield child, port, output, errors
        finally:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=5)


def finish(state, report, failed=False):
    child, port, output, errors = state
    start = time.monotonic_ns()
    code = child.wait(timeout=2)
    payload = output.result(timeout=2)
    diagnostics = errors.result(timeout=2)
    report.update(exit=code, bytes=len(payload), rebound=False)
    with socket.socket() as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind((LOOPBACK, port))
        listener.listen(1)
    report.update(rebound=True, exit_rebind_us=(time.monotonic_ns() - start)//1000)
    require(code == int(failed), 'unexpected exit')
    require(len(payload) <= CAP and len(diagnostics) <= 4096, 'oversized child output')
    require(failed or not diagnostics, 'unexpected diagnostic')
    return payload


def rejected(executable, args):
    # A refusal must not print a readiness line or any media.
    with sp.Popen([executable, *args], stdin=sp.DEVNULL, stdout=sp.PIPE, stderr=sp.PIPE) as child:
        try:
            require(child.wait(timeout=5) == 1 and not child.stdout.read(1)
                    and b'RTSP on' not in child.stderr.read(4097), 'not rejected cleanly')
        finally:
            if child.poll() is None:
                child.kill()


class Publisher:
    """Synthetic interleaved sender. No receiver modules or private hooks."""
    def __init__(self, stream):
        self.stream = stream
        self.seq = 0
        self.session = b''

    def request(self, method, status=200, headers=b'', body=b''):
        self.seq += 1
        cseq = b'CSeq: %04d\r\n' % self.seq
        self.stream.sendall(method + b' / RTSP/1.0\r\n' + cseq + self.session + headers + b'\r\n' + body)
        buf = b''
        while not buf.endswith(b'\r\n\r\n'):
            chunk = self.stream.recv(4096)
            require(chunk and len(buf) + len(chunk) <= 4096, 'invalid response')
            buf += chunk
        require(buf.startswith(b'RTSP/1.0 %d ' % status) and b'\r\n' + cseq in buf
                and b'\r\nContent-Length: 0\r\n' in buf, 'wrong response')
        if self.session:
            require(self.session in buf, 'session changed')
        return buf

    def announce(self, video=False, status=200):
        track = (b'm=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n' if video
                 else b'm=audio 0 RTP/AVP 10\r\n')
        body = b'v=0\r\n' + track
        self.request(b'ANNOUNCE', status,
                     b'Content-Type: application/sdp\r\nContent-Length: %d\r\n' % len(body), body)

    def record(self):
        reply = self.request(b'SETUP', headers=b'Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n')
        name = re.search(rb'\r\n(Session: [0-9a-f]{16}\r\n)', reply)
        require(name and b'interleaved=0-1' in reply, 'missing negotiation')
        self.session = name[1]
        self.request(b'RECORD')

    def video(self, encoded, count):
        # The fixture has AUD-delimited access units and one small slice per picture.
        # Single-NAL packets stay within the 16-bit interleaved TCP framing limit.
        groups = []
        for nal in re.split(rb'\x00\x00\x00?\x01', encoded):
            if not nal:
                continue
            if nal[0] & 31 == 9:
                groups.append([])
            require(groups and len(nal) <= 65535-12, 'unexpected NAL')
            groups[-1].append(nal)
        require(len(groups) == count, 'missing access unit')
        self.announce(video=True)
        self.record()
        seq = 0
        for frame, group in enumerate(groups):
            require(sum(nal[0] & 31 in (1, 5) for nal in group) == 1, 'missing or split slice')
            for index, nal in enumerate(group):
                marker = 128 if index == len(group)-1 else 0
                packet = struct.pack('!BBHII', 128, 96 | marker, seq, frame*9000, 42) + nal
                self.stream.sendall(b'$\0' + struct.pack('!H', len(packet)) + packet)
                seq += 1
        self.request(b'TEARDOWN')
        require(not self.stream.recv(1), 'extra media reply')

    def send(self, payload):
        self.record()
        for index in range(8):
            if index == 4:
                for method in (b'PAUSE', b'FLUSH', b'RECORD'):
                    self.request(method)
            seq = index % 4
            packet = struct.pack('!BBHII', 128, 10, (65534+seq) % 65536, seq*128, 42)
            packet += payload[index*512:(index+1)*512]
            self.stream.sendall(b'$\0' + struct.pack('!H', len(packet)) + packet)
        self.request(b'TEARDOWN')


def connect(port):
    link = socket.create_connection((LOOPBACK, port), timeout=5)
    link.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return link


def probe(executable, entry, report):
    rejected(executable, ['--port', '65536'])
    requested = 0
    for _ in range(2):
        with running(executable, ['--port', str(requested)]) as state:
            child, port, *_ = state
            require(not requested or port == requested, 'wrong restart port')
            requested = port
            rejected(executable, ['--port', str(port)])
            with connect(port) as link:
                sender = Publisher(link)
                for method, status in [(b'OPTIONS', 200), (b'PLAY', 501), (b'OPTIONS', 200)]:
                    reply = sender.request(method, status)
                    require(b'\r\nPublic: OPTIONS\r\n' in reply, 'unexpected advertised route')
                link.shutdown(socket.SHUT_WR)
                require(not link.recv(1), 'extra reply')
            if entry == 'cli':
                child.send_signal(signal.SIGINT)
            else:
                child.stdin.write(b'\n')
                child.stdin.flush()
            require(not finish(state, report), 'unexpected probe output')
    report.update(restarted=True, denied=True)


def pcm(executable, case, report):
    denied = case == 'disabled'
    args = ['--receive', 'l16', '0'] + ([] if denied else ['--sessions', '2'])
    with running(executable, args) as state:
        for marker in range(1, 2 if denied else 3):
            with connect(state[1]) as link:
                sender = Publisher(link)
                sender.announce(video=denied, status=415 if denied else 200)
                if not denied:
                    data = audio(marker)
                    if case == 'silence' and marker == 2:
                        data = bytes(len(data))
                    sender.send(data)
                require(not link.recv(1), 'extra media reply')
        actual = finish(state, report, denied)
    if denied:
        require(not actual, 'disabled output')
        report.update(denied=True)
        return
    expected = audio(1) + audio(2)
    found = observe(expected, actual, 4)
    source, _ = stimulus(case)
    report.update(found, unit='stereo-sample', fixture=hashlib.sha256(source).hexdigest())
    check(found, 2048, 1024 if case == 'silence' else None)
    require(actual == source, 'unexpected samples beyond control')


def video(executable, case, report):
    source, _ = stimulus(case)
    encoder = [*FFMPEG, '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-s', '64x48', '-r', '10',
               '-i', 'pipe:0', '-c:v', 'libx264', '-threads', '1', '-qp', '0', '-preset', 'ultrafast',
               '-tune', 'zerolatency', '-x264-params']
    if case == 'ack-video':
        encoded = sp.run([*encoder, 'aud=1:repeat-headers=1', '-f', 'h264', 'pipe:1'], input=source,
                         timeout=15, stdout=sp.PIPE, stderr=sp.DEVNULL, check=True).stdout
    with running(executable, ['--receive', 'h264', '0']) as state:
        if case == 'ack-video':
            with connect(state[1]) as link:
                Publisher(link).video(encoded, len(source)//FRAME)
        else:
            # Keep the independent FFmpeg sender. It owns its own teardown behavior.
            sp.run([*encoder, 'repeat-headers=1', '-f', 'rtsp', '-rtsp_transport', 'tcp',
                    f'rtsp://{LOOPBACK}:{state[1]}/stream'], input=source, timeout=15,
                   stdout=sp.DEVNULL, stderr=sp.DEVNULL, check=True)
        stream = finish(state, report)
    frames = sp.run([*FFMPEG, '-xerror', '-f', 'h264', '-i', 'pipe:0', '-frames:v', '9',
                     '-threads', '1', '-f', 'rawvideo', '-pix_fmt', 'yuv420p', 'pipe:1'],
                    input=stream, timeout=15, stdout=sp.PIPE, stderr=sp.DEVNULL, check=True).stdout
    found = observe(pictures(range(8)), frames, FRAME)
    report.update(found, unit='picture', fixture=hashlib.sha256(source).hexdigest())
    check(found, 7 if case == 'gap' else 8, 3 if case in ('gap', 'repeat') else None)
    require(frames == source, 'unexpected decoded data beyond control')


def binary_digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1024*1024), b''):
            sha.update(block)
    return sha.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', type=Path, default=ROOT / 'target/debug/openplayd')
    parser.add_argument('--library', type=Path, default=ROOT / 'target/m15/debug/openplayd-consumer')
    parser.add_argument('--entry', choices=['cli', 'library', 'both'], default='both')
    args = parser.parse_args()
    if os.name != 'posix' or not __debug__:
        parser.error('needs POSIX process signals and Python assertions enabled')
    entries = {} if args.entry == 'library' else {'cli': args.cli}
    if args.entry != 'cli':
        entries['library'] = args.library
    try:
        hashes = {k: binary_digest(path) for k, path in entries.items()}
        require(len(set(hashes.values())) == len(entries), 'same binary')
        detector.self_test()
    except (OSError, AssertionError, detector.Failure, ValueError):
        parser.error('missing or identical binaries, or failed synthetic detector controls')
    failed = False
    for entry, executable in entries.items():
        for case in CASES:
            row = dict(entry=entry, binary=hashes[entry], case=case, tier='clear-loopback')
            start = time.monotonic_ns()
            try:
                if case == 'probe':
                    probe(executable, entry, row)
                elif case in ('disabled', 'pcm', 'silence'):
                    pcm(executable, case, row)
                else:
                    video(executable, case, row)
                row.update(result='pass')
            except (OSError, sp.SubprocessError, ValueError) as error:
                failed = True
                row.update(result='fail', reason=str(error) if type(error) is ValueError else type(error).__name__)
            row.update(elapsed_us=(time.monotonic_ns() - start)//1000)
            print(json.dumps(row), flush=True)
    return int(failed)


if __name__ == '__main__':
    raise SystemExit(main())
