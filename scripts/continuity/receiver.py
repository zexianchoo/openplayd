"""The real receiver, driven through its public control path by a simulated sender.

tests/continuity.rs joins both over loopback TCP with PIN pairing and encryption. The
receiver fetches and decodes from the origin itself. Its two outputs hand every picture
and sound over instead of showing them, so a display and speakers are not covered.
"""
import json
import os
import plistlib
import queue
import struct
import subprocess
import threading
import time

from .detector import Trace, fail
from .fixtures import RATE, WINDOW, read_marker, read_sound

FEATURES = 'direct'
ROOT = __file__.rsplit('/scripts/', 1)[0]


def build():
    """Builds the driver and returns its path."""
    lines = subprocess.run(
        ['cargo', 'test', '--locked', '-j2', '--features', FEATURES, '--test', 'continuity',
         '--no-run', '--message-format=json'], cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout
    return next(found for line in lines.splitlines()
                if (message := json.loads(line)).get('target', {}).get('name') == 'continuity'
                and (found := message.get('executable')))


class Speaker:
    """Times sound as a speaker plays it: after everything before it, and never before it
    arrived. If the receiver is late, the speaker runs out and all later sound is late too."""

    def __init__(self):
        self.end, self.start, self.held = 0, 0, b''

    def hear(self, t, payload):
        """Yields (wall time, clip, media seconds) for mono sound that arrived at `t`."""
        if t > self.end:
            self.end, self.start, self.held = t, t, b''
        self.held += payload  # Small writes are joined to fill whole windows.
        self.end += len(payload) / 2 / RATE
        used = 0
        for at, found in read_sound(self.held):
            used += 2 * WINDOW
            if found:
                yield self.start + at, *found
        self.held = self.held[used:]
        self.start += used / 2 / RATE


class Receiver:
    name = 'openplayd with a simulated paired sender'
    limits = {}

    def __init__(self, program, origin):
        self.origin, self.trace, self.version = origin, Trace(), 'loopback only, never advertised'
        self.records, self.replies = queue.SimpleQueue(), queue.Queue()
        self.notices, self.opened, self.closed, self.info = [], 0, [], {}
        self.speaker = Speaker()
        self.child = subprocess.Popen([program, origin.url.removeprefix('http://')],
                                      stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        threading.Thread(target=self._read, daemon=True).start()
        self._reply()
        self.idle = self.workers()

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

    def workers(self):
        """(threads, child processes) of the receiver, counted by the system, not by itself.
        A child that ended but was never waited for counts too."""
        pid = str(self.child.pid)

        def ps(*options):
            return subprocess.run(['ps', *options], stdout=subprocess.PIPE, text=True,
                                  check=True).stdout.split('\n')
        tasks = f'/proc/{pid}/task'
        threads = len(os.listdir(tasks) if os.path.isdir(tasks) else ps('-M', '-p', pid)[1:-1])
        return threads, sum(parent.strip() == pid for parent in ps('-A', '-o', 'ppid='))

    def left_over(self):
        """(threads, child processes) beyond those from before the first film."""
        return tuple(now - idle for now, idle in zip(self.workers(), self.idle))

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
                for heard in self.speaker.hear(t, payload):
                    self.trace.add('audio', *heard)
            elif kind == b'n':
                self.notices.append((t, payload.decode()))
            elif kind == b'o':
                self.opened += 1
            else:
                self.closed.append((t, payload.decode()))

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
