"""Generated clips whose every frame and every sound window name their own media time.

The bottom quarter of each picture holds 16 black or white blocks: a frame number, a
clip bit, an odd parity bit and one block that is always white, so blank output of any
colour is never read as a frame. The sound is a tone that rises steadily, so its pitch gives the media
time. Both survive H.264 and AAC, scaling and any player.
"""
from array import array
import math
from pathlib import Path
import subprocess

FPS = 25
BITS = 16
RATE = 44_100
SWEEP = 60  # Hz per second of media
WINDOW = RATE // 25
SECONDS = {'a': 120, 'b': 60}
START_HZ = {'a': 500, 'b': 8200}  # Never overlap: a ends at 7700, b at 11800.
# The number keeps counting over a motionless background here. Not a freeze.
STILL = (40, 50)
# Faults inside the media, so any player reproduces them on a healthy network.
PLANT = (8, 16)
PLANTS = ('repeat', 'gap', 'silence')
PLANT_SECONDS = 24


def parity(number):
    return bin(number).count('1') & 1


def marker(clip, frame):
    number = frame | (clip == 'b') << 15 | 1 << 14
    return number | (1 - parity(number)) << 13


def read_marker(number):
    """Clip and media time, or None if this is not one of our frames."""
    if number is None or not number >> 14 & 1 or not parity(number):
        return None
    return 'b' if number >> 15 else 'a', (number & 0x1fff) / FPS


def read_tone(samples):
    """Clip and media time at the middle of these samples, or None for anything else."""
    crossings = [i - samples[i] / (samples[i] - samples[i - 1])
                 for i in range(1, len(samples)) if samples[i - 1] < 0 <= samples[i]]
    if len(crossings) < 10 or max(samples) < 1000:
        return None
    pitch = (len(crossings) - 1) * RATE / (crossings[-1] - crossings[0])
    # A jump or a splice inside the window spreads the periods.
    middle = crossings[len(crossings) // 2]
    first = (len(crossings) // 2) * RATE / (middle - crossings[0])
    if abs(first - pitch) > 40:
        return None
    for clip, base in START_HZ.items():
        seconds = (pitch - base) / SWEEP
        if -.1 <= seconds <= SECONDS[clip] + .5:
            return clip, max(0, seconds)
    return None


def read_sound(pcm):
    """Yields (seconds into this mono s16 PCM, reading) for each 40 ms window."""
    samples = array('h', pcm)
    for at in range(0, len(samples) - WINDOW + 1, WINDOW):
        yield (at + WINDOW / 2) / RATE, read_tone(samples[at:at + WINDOW])


def ffmpeg(*args, data=None):
    return subprocess.run(['ffmpeg', '-v', 'error', '-nostdin', '-y', *map(str, args)],
                          input=data, stdout=subprocess.PIPE, check=True, timeout=120).stdout


def build(folder, clip, plant=None, seconds=None):
    """Writes NAME.mp4 and NAME/master.m3u8, for clip a also NAME-6s/ with longer segments."""
    name = f'clip-{clip}' + (f'-{plant}' if plant else '')
    seconds = seconds or (PLANT_SECONDS if plant else SECONDS[clip])
    count = seconds * FPS
    rows = b''.join(bytes(255 * (marker(clip, n) >> bit & 1) for bit in range(BITS))
                    for n in range(count))
    held = "select='not(between(t,{},{}))'".format
    picture = {'repeat': f'{held(*PLANT)},fps={FPS}', 'gap': held(*PLANT)}.get(plant, 'null')
    base = START_HZ[clip]
    tone = f'0.4*sin(2*PI*({base}*t+{SWEEP / 2}*t*t))'
    sound = f"volume=0:enable='between(t,{PLANT[0]},{PLANT[1]})'" if plant == 'silence' else 'anull'
    mp4 = Path(folder) / f'{name}.mp4'
    ffmpeg('-f', 'rawvideo', '-pix_fmt', 'gray', '-s', f'{BITS}x1', '-r', FPS, '-i', 'pipe:0',
           '-f', 'lavfi', '-i', f'testsrc2=s=320x180:r={FPS}:d={seconds}',
           '-f', 'lavfi', '-i', f'aevalsrc={tone}:s={RATE}:d={seconds}', '-filter_complex',
           f'[0]scale=320:44:flags=neighbor[n];[1]{held(*STILL)},fps={FPS}[m];'
           f'[m][n]overlay=0:136:shortest=1,{picture},format=yuv420p[v];[2]{sound}[s]',
           '-map', '[v]', '-map', '[s]', '-fps_mode', 'passthrough', '-c:v', 'libx264',
           '-threads', 2, '-preset', 'veryfast', '-bf', 0, '-g', FPS, '-sc_threshold', 0,
           '-c:a', 'aac', '-b:a', '128k', '-movflags', '+faststart', mp4, data=rows)
    # The MP4's average rate, which is close to every segment's.
    bandwidth = mp4.stat().st_size * 8 // seconds * 3 // 2
    for cut, length in (('', 2), ('-6s', 6))[:2 if clip == 'a' and not plant else 1]:
        hls = Path(folder) / (name + cut)
        hls.mkdir()
        ffmpeg('-i', mp4, '-c', 'copy', '-f', 'hls', '-hls_time', length,
               '-hls_playlist_type', 'vod',
               '-hls_segment_filename', hls / 's%03d.ts', hls / 'media.m3u8')
        (hls / 'master.m3u8').write_text(
            '#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-STREAM-INF:BANDWIDTH='
            f'{bandwidth},RESOLUTION=320x180,CODECS="avc1.64000d,mp4a.40.2"\nmedia.m3u8\n')
    return name


def tone(clip, second, count):
    """`count` samples of a clip's sound, from `second` on."""
    base = START_HZ[clip]
    return array('h', (int(9000 * math.sin(2 * math.pi * (base * t + SWEEP / 2 * t * t)))
                       for t in (second + i / RATE for i in range(count)))).tobytes()


def check_codec():
    """The sound reading must be exact enough to judge 150 ms."""
    for clip in START_HZ:
        for second in (0, 7.31, SECONDS[clip] - 1):
            found = read_tone(array('h', tone(clip, second, WINDOW)))
            assert found and found[0] == clip and abs(found[1] - second - .02) < .02, (clip, found)
        assert all(read_marker(marker(clip, n)) == (clip, n / FPS) for n in range(3000))
    assert read_tone(array('h', bytes(2 * WINDOW))) is None
    assert read_marker(0) is None and read_marker(0xffff) is None
