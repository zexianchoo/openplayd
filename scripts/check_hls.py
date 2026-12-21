"""Generate an owned clip, remux it to VOD, and compare independent decodes."""
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
BIN = ROOT / 'target' / 'debug' / ('openplayd.exe' if os.name == 'nt' else 'openplayd')


def run(*args, data=None):
    return subprocess.run(args, input=data, stdout=subprocess.PIPE,
                          check=True, timeout=30).stdout


def ffmpeg(*args, data=None):
    return run('ffmpeg', '-nostdin', '-v', 'error', '-xerror', *args, data=data)


def main(folder):
    source = folder / 'original.ts'
    playlist = folder / 'clip.m3u8'
    ffmpeg('-f', 'lavfi', '-i', 'testsrc2=size=160x96:rate=24:duration=3',
           '-f', 'lavfi', '-i', 'sine=frequency=659:sample_rate=48000:duration=3',
           '-c:v', 'libx264', '-g', '24', '-sc_threshold', '0', '-c:a', 'aac',
           '-f', 'mpegts', source)
    ffmpeg('-i', source, '-c', 'copy', '-f', 'hls', '-hls_time', '1',
           '-hls_playlist_type', 'vod', playlist)
    segments = sorted(folder.glob('clip*.ts'))
    output = run(BIN, '--hls', playlist)
    if len(segments) != 3 or output != b''.join(p.read_bytes() for p in segments):
        raise SystemExit('unexpected segment order, count or bytes')
    print(f'{len(segments)} segments, {len(output)} ordered TS bytes')
    for label, options in [('YUV420p', ['-an', '-fps_mode', 'passthrough',
                                         '-pix_fmt', 'yuv420p', '-f', 'rawvideo']),
                           ('PCM', ['-vn', '-f', 's16le'])]:
        expected = ffmpeg('-f', 'mpegts', '-i', source, *options, 'pipe:1')
        actual = ffmpeg('-f', 'mpegts', '-i', 'pipe:0', *options, 'pipe:1', data=output)
        if not expected or actual != expected:
            raise SystemExit(f'{label} decode differs ({len(expected)} vs {len(actual)} bytes)')
        print(f'{label}: {len(actual)} decoded bytes matched')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR')) as temp:
        main(Path(temp))
