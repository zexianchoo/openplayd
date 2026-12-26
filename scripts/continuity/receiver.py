"""The real receiver, driven through its public control path by a simulated sender.

tests/continuity.rs joins both over loopback TCP with PIN pairing and encryption. The
receiver fetches and decodes from the origin itself. Its two outputs hand every picture
and sound over instead of showing them, so a display and speakers are not covered.
"""
import json
import plistlib
import queue
import struct
import subprocess
import threading
import time

from .detector import Trace, fail
from .fixtures import read_marker, read_sound

FEATURES = 'discovery,direct'
ROOT = __file__.rsplit('/scripts/', 1)[0]


def build():
    """Builds the driver and returns its path."""
    lines = subprocess.run(
        ['cargo', 'test', '--locked', '-j2', '--features', FEATURES, '--test', 'continuity',
         '--no-run', '--message-format=json'], cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout
    return next(found for line in lines.splitlines()
                if (message := json.loads(line)).get('target', {}).get('name') == 'continuity'
                and (found := message.get('executable')))


class Receiver:
    name = 'openplayd with a simulated paired sender'
    limits = {}

    def __init__(self, program, origin):
        self.origin, self.trace, self.version = origin, Trace(), 'loopback only, never advertised'
        self.records, self.replies = queue.SimpleQueue(), queue.Queue()
        self.notices, self.opened, self.closed, self.info = [], 0, [], {}
        self.child = subprocess.Popen([program, origin.url.removeprefix('http://')],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        threading.Thread(target=self._read, daemon=True).start()
        self._reply()

    def _read(self):
        """Never waits for the case, so a slow check cannot hold up the receiver."""
        while len(head := self.child.stdout.read(13)) == 13:
            kind, t, size = struct.unpack('<cdI', head)
            payload = self.child.stdout.read(size)
            (self.replies if kind == b'r' else self.records).put((kind, t, payload))
        self.replies.put((b'r', time.time(), b'error the driver exited'))

    def _reply(self, limit=20):
        try:
            reply = self.replies.get(timeout=limit)[2]
        except queue.Empty:
            fail('no reply to a command', after=limit)
        if reply.startswith(b'error'):
            fail('command refused', reply=reply.decode(errors='replace')[6:200])
        return reply

    def _do(self, *words):
        now = time.time()
        self.child.stdin.write(' '.join(map(str, words)).encode() + b'\n')
        self.child.stdin.flush()
        return now, self._reply()

    def open(self, path):
        return self._do('play', f'{self.origin.url}/{path}', 0)[0]

    def play(self):
        return self._do('rate', 1)[0]

    def pause(self):
        return self._do('rate', 0)[0]

    def seek(self, seconds):
        return self._do('seek', seconds)[0]

    def stop(self):
        return self._do('stop')[0]

    def open_outputs(self):
        return self.opened - len(self.closed)

    def status(self):
        info = self.info
        if 'error' in info:
            return 'failed'
        if info.get('rate', 0) > 0:
            return 'playing'
        if info.get('duration') and info.get('position', 0) >= info['duration'] - .1:
            return 'ended'
        return 'paused' if info.get('playbackLikelyToKeepUp') else 'buffering'

    def poll(self):
        reply = self._do('info')[1]
        self.info = plistlib.loads(reply) if reply.strip() else {}
        while not self.records.empty():
            kind, t, payload = self.records.get()
            if kind == b'v':
                if found := read_marker(sum((b > 127) << i for i, b in enumerate(payload))):
                    self.trace.add('video', t, *found)
            elif kind == b'a':
                self._hear(t, payload)
            elif kind == b'n':
                self.notices.append((t, payload.decode()))
            elif kind == b'o':
                self.opened += 1
            else:
                self.closed.append((t, payload.decode()))

    def _hear(self, t, payload):
        """Small writes are joined to fill whole windows, unless time passed in between."""
        start, held = getattr(self, 'held', (t, b''))
        if held and abs(start + len(held) / 2 / 44_100 - t) > .15:
            start, held = t, b''
        held = held + payload if held else payload
        start = start if len(held) > len(payload) else t
        used = 0
        for at, found in read_sound(held):
            used += 2 * 1764
            if found:
                self.trace.add('audio', start + at, *found)
        self.held = start + used / 2 / 44_100, held[used:]

    def wait(self, seconds):
        end = time.time() + seconds
        while (left := end - time.time()) > 0:
            time.sleep(min(.2, left))
            self.poll()
        return time.time()

    def close(self):
        self.child.stdin.close()
        try:
            self.child.wait(5)
        except subprocess.TimeoutExpired:
            self.child.kill()
            self.child.wait()
            raise RuntimeError('the receiver did not exit after its sender left')
