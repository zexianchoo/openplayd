"""Loopback HTTP origin with byte ranges and faults that can start in mid-transfer."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
import threading
import time

TYPES = {'.mp4': 'video/mp4', '.m3u8': 'application/vnd.apple.mpegurl', '.ts': 'video/mp2t',
         '.html': 'text/html'}
CHUNK = 8 * 1024


class Fault:
    """`kind` is delay (seconds before the reply), throttle (bytes per second for all
    transfers together, as on a slow line), drop (bytes sent before the connection closes),
    missing (404), stall (no bytes at all) or trickle (bytes sent before only one more
    follows every 0.2 s, for the rest of that reply). It hits requests whose path matches
    `path`, at most `count` of them if given."""

    def __init__(self, kind, path=r'\.(mp4|ts)$', value=0, count=None):
        self.kind, self.path, self.value, self.left = kind, re.compile(path), value, count
        self.hits = 0


class Origin:
    """`pace` limits each MP4 reply to a burst of `burst` media seconds and then to
    that multiple of real time, as streaming servers do. Otherwise a player would hold
    the whole clip within a moment and no later fault could reach it."""

    def __init__(self, folder, pace=1.5, burst=4, seconds=120):
        self.folder, self.pace, self.burst = Path(folder), pace, burst
        self.seconds = seconds
        self.pages, self.log, self.fault = {}, [], None
        self.lock, self.closing, self.free = threading.Lock(), False, 0
        self.server = ThreadingHTTPServer(('127.0.0.1', 0), self._handler())
        self.server.daemon_threads = True
        self.url = f'http://127.0.0.1:{self.server.server_port}'
        threading.Thread(target=self.server.serve_forever, args=(.05,), daemon=True).start()

    def close(self):
        self.closing = True
        self.server.shutdown()
        self.server.server_close()

    def set(self, fault=None):
        """Replaces the fault, also for transfers already running. Returns the time."""
        self.fault, self.free = fault, 0
        return time.time()

    def _turn(self, rate):
        """When the shared slow line has carried one more chunk."""
        with self.lock:
            self.free = max(self.free, time.time()) + CHUNK / rate
            return self.free

    def _claim(self, path):
        """The fault for a new request, counting it."""
        with self.lock:
            fault = self.fault
            if not fault or not fault.path.search(path) or fault.left == 0:
                return None
            if fault.left:
                fault.left -= 1
            fault.hits += 1
            return fault

    def _handler(origin):
        class Handler(BaseHTTPRequestHandler):
            protocol_version = 'HTTP/1.1'

            def log_message(self, *_):
                pass

            def handle(self):
                """Clients may leave at any moment, also between two requests."""
                try:
                    super().handle()
                except ConnectionError:
                    self.close_connection = True

            def do_GET(self):
                path = self.path.split('?')[0].lstrip('/')
                entry = {'t': time.time(), 'path': path, 'status': 0, 'sent': 0, 'fault': None}
                origin.log.append(entry)
                fault = origin._claim(path)
                entry['fault'] = fault and fault.kind
                self.reply(path, fault, entry)

            def reply(self, path, fault, entry):
                file = origin.folder / path
                page = origin.pages.get(path)
                if fault and fault.kind == 'delay':
                    self.hold(lambda: time.time() < entry['t'] + fault.value)
                if '..' in path or not (page or file.is_file()) or fault and fault.kind == 'missing':
                    entry['status'] = 404
                    self.send_response(404)
                    self.send_header('Content-Length', '0')
                    self.end_headers()
                    return
                data = page or file.read_bytes()
                size, first, last = len(data), 0, len(data) - 1
                span = re.fullmatch(r'bytes=(\d*)-(\d*)', self.headers.get('Range', ''))
                if span and span[1]:
                    first, last = int(span[1]), min(int(span[2] or last), last)
                elif span and span[2]:
                    first = max(0, size - int(span[2]))
                if first > last:
                    entry['status'] = 416
                    self.send_response(416)
                    self.send_header('Content-Range', f'bytes */{size}')
                    self.send_header('Content-Length', '0')
                    self.end_headers()
                    return
                entry['status'] = 206 if span else 200
                self.send_response(entry['status'])
                self.send_header('Content-Type', TYPES.get(Path(path).suffix, 'text/plain'))
                self.send_header('Accept-Ranges', 'bytes')
                self.send_header('Cache-Control', 'no-store')
                self.send_header('Content-Length', str(last + 1 - first))
                if span:
                    self.send_header('Content-Range', f'bytes {first}-{last}/{size}')
                self.end_headers()
                self.send(path, memoryview(data)[first:last + 1], size, fault, entry)

            def send(self, path, data, size, fault, entry):
                start, rate = time.time(), size / origin.seconds
                while entry['sent'] < len(data):
                    # A fault set later also hits a transfer that has already begun.
                    now = origin.fault
                    if fault and fault is not now and fault.kind in ('stall', 'throttle'):
                        fault = None  # It is over, and the next one counts again.
                    if fault is None and now and now.left is None and now.path.search(path):
                        if now.kind in ('stall', 'throttle', 'drop'):
                            fault, entry['fault'] = now, now.kind
                            now.hits += 1
                    live = fault is not None and fault is origin.fault
                    if live and fault.kind == 'stall':
                        self.hold(lambda: origin.fault is fault)
                        continue
                    if fault and fault.kind == 'drop' and entry['sent'] >= fault.value:
                        self.close_connection = True
                        self.connection.close()
                        return
                    if live and fault.kind == 'throttle':
                        due = origin._turn(fault.value)
                        self.hold(lambda: time.time() < due and origin.fault is fault)
                    elif path.endswith('.mp4') and origin.pace:
                        due = (entry['sent'] / rate - origin.burst) / origin.pace
                        self.hold(lambda: time.time() - start < due and origin.fault is now)
                        if time.time() - start < due:
                            continue
                    step = CHUNK
                    if fault and fault.kind == 'trickle':
                        step = min(CHUNK, max(1, fault.value - entry['sent']))
                        if entry['sent'] >= fault.value:
                            due = time.time() + .2
                            self.hold(lambda: time.time() < due)
                    piece = data[entry['sent']:entry['sent'] + step]
                    self.wfile.write(piece)
                    entry['sent'] += len(piece)

            def hold(self, busy):
                while busy():
                    if origin.closing:
                        raise BrokenPipeError
                    time.sleep(.01)
        return Handler
