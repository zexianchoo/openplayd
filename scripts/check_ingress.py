"""Local-only FFmpeg publisher -> openplayd -> byte/decoded-frame comparisons."""
import hashlib
import os
from pathlib import Path
import subprocess as sp
import re
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target/debug' / ('openplayd.exe' if os.name == 'nt' else 'openplayd')
FFMPEG = ['ffmpeg', '-v', 'error', '-nostdin']


def ff(*args, data=None):
    return sp.run([*FFMPEG, *args], input=data, stdout=sp.PIPE,
                  timeout=15, check=True).stdout


def publish(mode, source, fmt):
    # Read concurrently to avoid filling a pipe. Do not persist the sample.
    with ThreadPoolExecutor(1) as pool, sp.Popen(
            [BIN, '--receive', mode, '0'], stdout=sp.PIPE, stderr=sp.PIPE) as receiver:
        try:
            line = pool.submit(receiver.stderr.readline, 128).result(timeout=5)
            match = re.fullmatch(rb'openplayd: RTSP on 127\.0\.0\.1:([0-9]{1,5})\n', line)
            if not match:
                raise RuntimeError('receiver unavailable')
            port = int(match[1])
            output = pool.submit(receiver.stdout.read, 8_000_000)
            ff(*fmt, '-i', 'pipe:0', '-c', 'copy', '-f', 'rtsp', '-rtsp_transport', 'tcp',
               f'rtsp://127.0.0.1:{port}/stream', data=source)
            if receiver.wait(timeout=5) != 0:
                raise RuntimeError('receiver failed')
            return output.result(timeout=5)
        finally:
            if receiver.poll() is None:
                receiver.kill()


def verify(mode, expected, actual):
    if not expected or actual != expected:
        raise RuntimeError(f'{mode}: expected {len(expected)}, got {len(actual)} bytes')
    print(mode, len(actual), 'bytes matched', hashlib.sha256(actual).hexdigest())


if __name__ == '__main__':
    audio = ff('-f', 'lavfi', '-i', 'sine=f=523:r=44100:d=1', '-ac', '2', '-f', 's16be', '-')
    verify('l16', audio, publish('l16', audio, ['-f', 's16be', '-ar', '44100', '-ac', '2']))
    clip = ff('-f', 'lavfi', '-i', 'testsrc2=size=320x180:rate=10:duration=1',
              '-c:v', 'libx264', '-preset', 'ultrafast', '-tune', 'zerolatency',
              '-f', 'h264', '-')
    received = publish('h264', clip, ['-f', 'h264'])
    decode = ['-f', 'h264', '-i', 'pipe:0', '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-']
    verify('h264', ff(*decode, data=clip), ff(*decode, data=received))
