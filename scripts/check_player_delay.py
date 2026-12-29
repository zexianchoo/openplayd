"""Measure how long each ffplay holds mirrored media, unseen and unheard.

Runs ffplay with the arguments in src/output/player.rs and feeds it numbered
frames and samples in real time. SDL's dummy video driver saves every picture it
is given, and its disk audio driver appends every buffer it is given to a file.
So the delays end where ffplay hands media to SDL. They leave out the display,
the audio device and its buffers, and Bluetooth. Manual only, about 7 minutes.
With the receiver's arguments the first numbered PCM frame must be zero.
With --sound-args report the index without enforcing it, for comparisons.
"""
import argparse
import array
import fcntl
import os
from pathlib import Path
import re
import signal
import statistics
import struct
import subprocess
import tempfile
import termios
import threading
import time

PLAYER = Path(__file__).resolve().parents[1] / 'src' / 'output' / 'player.rs'
RATE, CHUNK = 44_100, 480
BITS = 16
STALL_AT = 5
BUFFER = 2048 * 4  # Bytes that ffplay asks SDL to play at a time at this rate.


def player_args(name):
    text = re.search(rf'const {name}: &str = "([^"]*)"', PLAYER.read_text())[1]
    return re.sub(r'\\\n\s*', '', text).split()


def h264(seconds, fps, encoder):
    """One access unit per frame, with the frame number as black and white blocks."""
    count = seconds * fps
    rows = b''.join(bytes(255 * (n >> bit & 1) for bit in range(BITS)) for n in range(count))
    options = {'libx264': ['-preset', 'veryfast', '-tune', 'zerolatency',
                           '-x264-params', 'sliced-threads=0'],
               'h264_videotoolbox': ['-realtime', '1', '-b:v', '8M']}[encoder]
    stream = subprocess.run(
        ['ffmpeg', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'gray', '-s', f'{BITS}x1',
         '-r', str(fps), '-i', '-', '-f', 'lavfi', '-i', f'testsrc2=s=1920x1080:r={fps}',
         '-filter_complex', '[0]scale=1920:270:flags=neighbor[n];[1][n]overlay=shortest=1,'
         'format=yuv420p', '-c:v', encoder, *options, '-bf', '0', '-g', '100000',
         '-f', 'h264', '-'], input=rows, stdout=subprocess.PIPE, check=True).stdout
    units, head = [], b''
    for nal in re.split(b'\0*\0\0\1', stream)[1:]:
        kind = nal[0] & 31
        if kind in (7, 8):
            head += b'\0\0\0\1' + nal
        elif kind in (1, 5):
            if nal[1] & 128:  # first_mb_in_slice is 0
                units.append(b'')
            units[-1] += head + b'\0\0\0\1' + nal
            head = b''
    assert len(units) == count, (len(units), count)
    return units


class Pictures:
    """As h264, but decoded yuv420p pictures, made when they are needed."""
    WIDTH, HEIGHT = 1280, 720

    def __init__(self, count):
        self.count = count

    def __len__(self):
        return self.count

    def __iter__(self):
        block = self.WIDTH // BITS
        rest = bytes([128]) * (self.WIDTH * self.HEIGHT // 2)
        for n in range(self.count):
            row = b''.join(bytes([235 if n >> bit & 1 else 16]) * block for bit in range(BITS))
            yield row * self.HEIGHT + rest


def pcm(seconds):
    """Samples that hold their own index, never zero, so silence is recognizable."""
    count = seconds * RATE // CHUNK
    return [b''.join(struct.pack('<HH', n & 0x7fff, (n >> 15) + 1)
                     for n in range(i * CHUNK, (i + 1) * CHUNK)) for i in range(count)]


def picture_number(path):
    data = path.read_bytes()
    if len(data) < 54:
        return None  # Still being saved.
    start, = struct.unpack_from('<I', data, 10)
    width, height = struct.unpack_from('<ii', data, 18)
    depth, = struct.unpack_from('<H', data, 28)
    stride = (width * depth // 8 + 3) & ~3
    if not start or not stride or len(data) < start + stride * abs(height):
        return None
    row = height * 7 // 8 if height > 0 else -height // 8  # Usually stored bottom up.
    at = start + row * stride
    return sum((data[at + (2 * bit + 1) * width // (2 * BITS) * (depth // 8)] > 127) << bit
               for bit in range(BITS))


def play(args, header, chunks, period, options, folder, watch):
    """Returns when each chunk was written. `watch` runs until ffplay is stopped."""
    env = {k: v for k, v in os.environ.items() if not k.startswith(('SDL_', 'FFREPORT'))}
    env |= {'SDL_VIDEODRIVER': 'dummy', 'SDL_VIDEO_DUMMY_SAVE_FRAMES': '1',
            'SDL_RENDER_DRIVER': 'software', 'SDL_AUDIODRIVER': 'disk',
            'SDL_DISKAUDIOFILE': str(folder / 'sound.raw'), 'SDL_DISKAUDIODELAY': '0'}
    child = subprocess.Popen(['ffplay', *args], stdin=subprocess.PIPE, cwd=folder, env=env,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    done = threading.Event()
    watcher = threading.Thread(target=watch, args=(done,))
    watcher.start()
    written, stall = [], options.stall
    try:
        os.write(child.stdin.fileno(), header) if header else None
        start = time.time() + options.warm
        for i, chunk in enumerate(chunks):
            time.sleep(max(0, start + i * period - time.time()))
            if stall and i * period >= STALL_AT:
                child.send_signal(signal.SIGSTOP)
                threading.Timer(stall, child.send_signal, [signal.SIGCONT]).start()
                stall = 0
            written.append(time.time())
            child.stdin.write(chunk)
            child.stdin.flush()
        time.sleep(1)  # The input stays open, as it does between a sender's frames.
    finally:
        child.kill()
        child.wait()
        done.set()
        watcher.join()
    return written


def video(args, units, options, folder):
    drawn = {}

    def watch(done):
        while True:
            last = done.is_set()
            paths = sorted(folder.glob('*.bmp'))
            for path in paths:
                number = picture_number(path)
                if number is None:
                    break
                stat = path.stat()
                # Creation is when SDL got the picture. Elsewhere, use the end of saving.
                drawn.setdefault(number, getattr(stat, 'st_birthtime', stat.st_mtime))
                path.unlink()
            if last:
                return
            time.sleep(.005)
    written = play(args, b'', units, 1 / options.fps, options, folder, watch)
    return [(t, drawn[i] - t) for i, t in enumerate(written) if i in drawn], len(written)


def sound(args, chunks, options, folder):
    """SDL's own disk timing runs about 1% slow, which looks like a growing delay.
    So the file is a pipe, emptied at exactly the sample rate. It holds one buffer,
    and the next one starts to appear in it once ffplay has filled that buffer."""
    path, growth, gaps, data = folder / 'sound.raw', [], [], bytearray()
    os.mkfifo(path)
    pipe = os.open(path, os.O_RDONLY | os.O_NONBLOCK)

    def watch(done):
        start, seen = None, 0
        while not done.is_set():
            waiting = array.array('i', [0])
            fcntl.ioctl(pipe, termios.FIONREAD, waiting)
            now = time.time()
            if len(data) + waiting[0] > seen:
                seen = len(data) + waiting[0]
                growth.append((now, seen))
                start = start or now
            due = int((now - start) * RATE) * 4 - len(data) if start else 0
            if due > 0 and not waiting[0]:
                start += due / 4 / RATE  # A real device plays silence and moves on.
                gaps.append((now, due / 4 / RATE))
            elif due > 0:
                data.extend(os.read(pipe, min(due, waiting[0])))
            time.sleep(.0005)
        while waiting[0] and (rest := os.read(pipe, min(waiting[0], BUFFER))):
            data.extend(rest)
            waiting[0] -= len(rest)
    header = struct.pack('<4sI8sIHHIIHH4sI', b'RIFF', 2**32 - 1, b'WAVEfmt ', 16, 1, 2, RATE,
                         RATE * 4, 4, 16, b'data', 2**32 - 1)
    try:
        written = play(args, header, chunks, CHUNK / RATE, options, folder, watch)
    finally:
        os.close(pipe)
    heard, at, first = {}, 0, None
    for when, size in growth:
        while at < size:
            block = data[at:at + BUFFER]
            at += BUFFER
            for low, high in struct.iter_unpack('<HH', block[:len(block) // 4 * 4]):
                if not high:  # SDL can supply silence before the first numbered frame.
                    continue
                n = (high - 1 << 15) + low
                if first is None:
                    first = n
                if n % CHUNK == 0:
                    heard.setdefault(n // CHUNK, when)
    print(f'  sound: first PCM frame {first}')
    if first != 0 and not options.sound_args:
        raise SystemExit('sound: expected PCM frame 0 after initial silence')
    early, late = (sum(gap for t, gap in gaps if low <= t - written[0] < high)
                   for low, high in ((0, 2), (2, len(written) * CHUNK / RATE)))
    print(f'  sound: silent gaps {1000 * early:.0f} ms in the first 2 s, '
          f'{1000 * late:.0f} ms after that')
    return [(t, heard[i] - t) for i, t in enumerate(written) if i in heard], len(written)


def report(label, result, stall):
    points, count = result
    if not points:
        raise SystemExit(f'{label}: nothing came out')
    first, last = points[0][0], points[-1][0]
    ms = [1000 * d for _, d in points]
    early = statistics.median(1000 * d for t, d in points if 1 <= t - first < 4)
    late = statistics.median(1000 * d for t, d in points if t > last - 5)
    cut = statistics.quantiles([1000 * d for t, d in points if t - first >= 2], n=20)
    middle = statistics.median(1000 * d for t, d in points if t - first >= 2)
    if stall:
        end = first + STALL_AT + stall
        back = min((t + d for t, d in points if t + d > end and 1000 * d < 1.5 * early),
                   default=None)
        print(f'  {label}: ' + (f'caught up {back - end:.1f} s after the pause' if back else
                                'never caught up after the pause'))
    print(f'  {label}: median {middle:.0f} ms, 5-95% {cut[0]:.0f} to {cut[-1]:.0f}, first '
          f'{ms[0]:.0f}, at 1-4 s {early:.0f}, last 5 s {late:.0f}, '
          f'{count - len(points)} of {count} missing', flush=True)
    return middle


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seconds', type=int, default=60)
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--warm', type=float, default=1,
                        help='seconds between starting a player and its first media')
    parser.add_argument('--fps', type=int, default=30)
    parser.add_argument('--stall', type=float, default=0,
                        help=f'pause each player this many seconds, {STALL_AT} s in')
    parser.add_argument('--encoder', default='libx264', choices=['libx264', 'h264_videotoolbox'])
    parser.add_argument('--only', choices=['video', 'sound'])
    parser.add_argument('--pictures', action='store_true',
                        help='measure decoded pictures with PICTURE_ARGS, as --direct plays them')
    parser.add_argument('--video-args', help='try these instead of ARGS')
    parser.add_argument('--sound-args', help='try these instead of SOUND_ARGS')
    options = parser.parse_args()
    shown = options.video_args.split() if options.video_args else player_args(
        'PICTURE_ARGS' if options.pictures else 'ARGS')
    if options.pictures:
        shown = ['-video_size', f'{Pictures.WIDTH}x{Pictures.HEIGHT}', *shown]
    heard = options.sound_args.split() if options.sound_args else player_args('SOUND_ARGS')
    units = []
    if options.pictures and options.only != 'sound':
        units = Pictures(options.seconds * options.fps)
    elif options.only != 'sound':
        units = h264(options.seconds, options.fps, options.encoder)
    chunks = pcm(options.seconds) if options.only != 'video' else []
    pairs = []
    for run in range(options.runs):
        print(f'run {run + 1}')
        pair = []
        for name, measure, args, media in (('video', video, shown, units),
                                           ('sound', sound, heard, chunks)):
            if media:
                with tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR')) as folder:
                    result = measure(args, media, options, Path(folder))
                pair.append(report(name, result, options.stall))
        pairs.append(pair)
    if not options.only:
        gaps = [s - v for v, s in pairs]
        print(f'sound minus video: {", ".join(f"{g:+.0f}" for g in gaps)} ms, median '
              f'{statistics.median(gaps):+.0f}')
    print('Display, audio device and Bluetooth latency are not included.')


if __name__ == '__main__':
    main()
