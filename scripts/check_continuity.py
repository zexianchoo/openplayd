"""Play generated moving clips from a loopback origin, seek, starve and break them, and
judge the pictures and sound that come out. See docs in openspec/changes/
implement-direct-airplay-playback/harness.md. No window, sound, LAN or public network.

--self-test needs only Python 3.10 or later. The rest needs FFmpeg with libx264, and
--player chrome needs Google Chrome and Playwright. Chrome is a reference that checks
this harness. Only --player receiver can say anything about openplayd.
"""
import argparse
from collections import Counter
import contextlib
import http.client
import io
import os
from pathlib import Path
import socket
import struct
import sys
import tempfile
import threading
import time

from continuity import detector, fixtures
from continuity.detector import (AFTER, FROZEN, SETTLE, Failure, check_paused, check_settled,
                                 fail, progress)
from continuity.fixtures import PLANT, PLANT_SECONDS, PLANTS, SECONDS
from continuity.origin import Fault, Origin

ROOT = Path(__file__).resolve().parents[1]
RECOVER = 5
TERMINAL = 15
STOPPED = 2
TRIES = 5  # For a case during which the computer slept
LINGER = 'hh' if os.name == 'nt' else 'ii'  # Closing at once sends a reset.


class Case:
    """One player on one origin. Collects what each check measured."""

    def __init__(self, player, origin, form):
        self.player, self.origin, self.form, self.measured = player, origin, form, []
        self.note = ''

    def path(self, name):
        return f'{name}.mp4' if self.form == 'mp4' else f'{name}/master.m3u8'

    def open(self, clip='a', plant=None, cut=''):
        """`cut` names a variant with other HLS segments."""
        self.clip = clip
        self.length = PLANT_SECONDS if plant else SECONDS[clip]
        self.origin.seconds = self.length
        return self.player.open(self.path(f'clip-{clip}' + (f'-{plant}' if plant else '') + cut))

    def rate(self, cut=''):
        """Bytes per second of clip a in this format."""
        folder = self.origin.folder
        files = [folder / 'clip-a.mp4'] if self.form == 'mp4' else (folder / f'clip-a{cut}').glob('*.ts')
        return sum(file.stat().st_size for file in files) / SECONDS['a']

    def settled(self, target, asked, seconds=AFTER + 1.5, within=SETTLE):
        """Plays on for `seconds`, then checks everything since `asked`."""
        end = self.player.wait(asked + seconds - time.time()) - .4
        result = check_settled(self.player.trace, self.clip, target, asked, end, self.length, within)
        self.measured.append(result)
        return result

    def seek(self, target, seconds=AFTER + 1.5, within=SETTLE):
        return self.settled(target, self.player.seek(target), seconds, within)

    def until(self, wanted, limit):
        """Seconds until the player reports one of these states."""
        start = time.time()
        while time.time() < start + limit:
            self.player.wait(.1)
            if self.player.status() in wanted:
                return time.time() - start
        fail(f'no {"/".join(wanted)} state', after=limit, state=self.player.status())

    def reached(self, asked):
        """Proves that the fault hit a request made for the seek at `asked`."""
        if not any(entry['fault'] for entry in self.origin.log if entry['t'] >= asked):
            fail('the fault never reached this seek, so nothing was tested')

    def starving(self, asked, target):
        """Also proves that it held the target back until now."""
        self.reached(asked)
        if detector.first_at(self.player.trace, 'video', self.clip, target, asked, time.time()):
            fail('the target showed despite the fault, so nothing was tested', target=target)

    def recovered(self, target, asked, seconds=AFTER):
        """The input became healthy again at `asked`."""
        self.settled(target, asked, seconds + RECOVER, RECOVER)

    def finish(self):
        """Stop is quick, and nothing comes out after it."""
        asked = self.player.stop()
        if (took := time.time() - asked) > STOPPED:
            fail('slow stop', seconds=took)
        end = self.player.wait(1)
        for kind in ('video', 'audio'):
            if late := self.player.trace.window(kind, asked + .5, end):
                fail(f'{kind} after stop', count=len(late))
        if outputs := self.player.open_outputs():
            fail('outputs still open after stop', count=outputs)
        if (left := self.player.left_over()) and max(left) > 0:
            fail('workers left after stop', threads=left[0], processes=left[1])


# Healthy network

def journey(case):
    """At least 60 seconds with every kind of seek, then another clip.

    Chrome refills an HLS buffer 6.5 s after a seek. A seek within the next few milliseconds
    can end its playback with an error of its own ("Loaded ranges conflict with media time",
    7 of 100 times in Chrome 159 on Linux). So the next seek comes after 6 s."""
    case.settled(0, case.open())
    case.seek(60, 6)  # Forward
    case.seek(38, 6)  # Backward, then through the part with a motionless background
    for target, seconds in ((70, 6), (30, 4), (90, 4), (50, 6)):  # Four within 14 seconds
        case.seek(target, seconds)
    for target in (12, 80, 25, 95, 45, 66, 33):  # Scrubbing
        case.player.seek(target)
        case.player.wait(.1)
    case.seek(75)
    paused(case)
    case.seek(117, 5)
    ended(case)
    case.settled(0, case.open('b'))
    case.seek(40)


def paused(case):
    asked = case.player.pause()
    case.player.wait(.5)
    case.player.seek(15)
    case.player.wait(.3)
    last = case.player.seek(100)
    end = case.player.wait(3)
    check_paused(case.player.trace, case.clip, last + 1, end, 100)
    if case.player.status() != 'paused':
        fail('a paused seek changed the state', state=case.player.status())
    case.settled(100, case.player.play())
    return asked


def ended(case):
    """The clip plays out completely, and its end is not a freeze."""
    case.until(('ended',), 5)
    last = progress(case.player.trace.window('video', time.time() - 10, time.time()), case.clip)
    if not last or last[-1][1] < case.length - .3:
        fail('ended early', last=last[-1:] or 'nothing')


# Controls for the detector

def healthy(case):
    asked = case.open()
    case.player.wait(1)
    if (working := case.player.left_over()) and min(working) < 1:
        fail('no workers seen during playback, so counting them after a stop proves nothing',
             threads=working[0], processes=working[1])
    case.settled(0, asked, PLANT_SECONDS - 4)


def pause_control(case):
    case.settled(0, case.open())
    at = progress(case.player.trace.video, 'a')[-1][1]
    asked = case.player.pause()
    end = case.player.wait(FROZEN + 2)
    check_paused(case.player.trace, 'a', asked + .5, end, at)
    now = progress(case.player.trace.video, 'a')[-1][1]
    case.settled(now, case.player.play())


def planted(plant, reason, after_seek=False):
    def run(case):
        asked = case.open(plant=plant)
        try:
            if after_seek:
                case.settled(0, asked)
                case.seek(PLANT[0] + .5, 6)
            else:
                case.settled(0, asked, PLANT[1] + 2)
        except Failure as failure:
            if not str(failure).startswith(reason):
                fail(f'wrong finding: {failure}')
            case.note = str(failure)
        else:
            fail('MISSED a planted fault')
    return run


# Impaired network. Each seek goes to a part that no player has buffered yet.

def starved(fault, clears=None, target=60):
    """`clears` is how long the fault lasts, or None if it ends by itself."""
    def run(case):
        case.settled(0, case.open())
        case.origin.set(fault())
        asked = case.player.seek(target)
        if clears:
            case.player.wait(clears)
            case.starving(asked, target)
            case.recovered(target, case.origin.set())
        else:
            wait = fault().value if fault().kind == 'delay' else 0
            end = case.player.wait(AFTER + RECOVER + wait)
            case.reached(asked)
            case.settled(target, asked, end - asked, RECOVER + wait)
    return run


def throttled(case, share=.4, lasts=10, cut=''):
    """Too slow for playback for a while, so it stops and starts. Never a failure, because
    data keeps arriving."""
    case.settled(0, case.open(cut=cut))
    case.origin.set(Fault('throttle', value=case.rate(cut) * share))
    asked = case.player.seek(60)
    while time.time() < asked + lasts:
        case.player.wait(.2)
        if case.player.status() == 'failed':
            case.reached(asked)
            fail('gave up although data kept arriving', after=time.time() - asked)
    case.reached(asked)
    healed = case.origin.set()
    # Long enough for several segments, so waiting all the time is a failure too.
    if lasts > 30 and not progress(case.player.trace.window('video', asked, healed), 'a'):
        fail('no picture although data kept arriving', after=healed - asked)
    end = case.player.wait(AFTER + RECOVER)
    moved = progress(case.player.trace.window('video', asked, end), 'a')
    gaps = [b[0] - a[0] for a, b in zip([(asked, 0), *moved], moved) if b[0] - a[0] > .3]
    if not gaps:
        fail('no rebuffering, so nothing was tested')
    back = progress(case.player.trace.window('video', healed, end), 'a')
    if not back:
        fail('no picture after the input recovered')
    case.note = f'{len(gaps)} rebuffers, {sum(gaps):.1f} s in total, longest {max(gaps):.1f} s'
    # Playing again within the limit, from where it had got to.
    first = next((p for p in back if p[0] > healed + .3), back[0])
    begin = healed + RECOVER
    case.measured.append(detector.check_moving(case.player.trace, 'a', begin, end - .4))
    if first[1] < 59 or first[1] > 60 + healed - asked + 1:
        fail('resumed elsewhere', media=first[1])


def slow(case):
    """Longer than any time limit of the player."""
    throttled(case, .7, 35)


def slow_long_segments(case):
    """One segment alone takes 8.6 seconds to arrive."""
    throttled(case, .7, 35, '-6s')


def run_dry(case):
    """The input goes silent during playback, without a seek, until nothing is left. Twice."""
    case.settled(0, case.open())
    waits, backs = [], []
    for _ in range(2):
        silent = case.origin.set(Fault('stall'))
        while True:
            case.player.wait(.2)
            now = time.time()
            stopped, media = progress(case.player.trace.video, case.clip)[-1]
            if now - stopped > 1.5:
                break
            if now - silent > 40:
                fail('the buffer never ran dry, so nothing was tested')
        heard = progress(case.player.trace.audio, case.clip)[-1][0]
        if heard > stopped + 1:
            fail('sound went on without pictures', seconds=heard - stopped)
        healed = case.origin.set()
        case.recovered(media, healed)
        back = next(t for t, _ in progress(case.player.trace.video, case.clip) if t > healed)
        waits.append(back - stopped)
        backs.append(back - healed)
    case.note = (f'{len(waits)} rebuffers, longest {max(waits):.1f} s, '
                 f'pictures at most {max(backs):.1f} s after the input recovered')


def seek_while_starved(case):
    case.settled(0, case.open())
    case.origin.set(Fault('stall'))
    first = case.player.seek(60)
    case.player.wait(2)
    case.starving(first, 60)
    case.player.seek(90)
    case.player.wait(1)
    case.starving(first, 90)  # A player may hold this request back until the first one ends.
    case.recovered(90, case.origin.set())


def pause_while_starved(case):
    """The last request wins, so recovery must not start playback."""
    case.settled(0, case.open())
    case.origin.set(Fault('stall'))
    asked = case.player.seek(60)
    case.player.wait(1)
    case.player.pause()
    case.starving(asked, 60)
    healed = case.origin.set()
    end = case.player.wait(RECOVER + 2)
    check_paused(case.player.trace, 'a', healed, end, 60)
    case.settled(60, case.player.play())


def stop_while_starved(case):
    case.settled(0, case.open())
    case.origin.set(Fault('stall'))
    asked = case.player.seek(60)
    case.player.wait(1.5)
    case.starving(asked, 60)
    case.finish()
    case.origin.set()
    case.settled(0, case.open())  # Reconnect


def trickle_back(case):
    """One reply for the target only trickles. Coming back later must ask again."""
    case.settled(0, case.open())
    case.origin.set(Fault('trickle', value=2000, count=1))
    asked = case.player.seek(60)
    case.player.wait(1)
    case.starving(asked, 60)
    case.seek(20)
    case.settled(60, case.player.seek(60), AFTER + RECOVER, RECOVER)


def trickle_seeks(case):
    """Many seeks while every reply trickles must not use up what recovery needs."""
    case.settled(0, case.open())
    case.origin.set(Fault('trickle', value=100))
    first = time.time()
    for turn in range(20):
        case.player.seek(40 + 3 * turn % 50)
        case.player.wait(.1)
    case.reached(first)
    healed = case.origin.set()
    case.player.seek(70)
    case.recovered(70, healed)


def failed_replacement(case):
    """A transition fails and the viewer goes back and seeks, as in the reported freeze."""
    case.settled(0, case.open())
    case.origin.set(Fault('missing', r'^clip-b'))
    asked = case.open('b')
    case.note = f'failure reported after {case.until(("failed",), TERMINAL):.1f} s'
    case.reached(asked)
    if late := case.player.trace.window('video', asked + 1, time.time()):
        fail('the old clip kept playing', count=len(late))
    case.origin.set()
    case.settled(0, case.open())
    for target in (60, 30, 90, 45):
        case.seek(target, 4.5)


def dead(case):
    """No byte ever again must end in an explicit failure, not in a frozen picture."""
    case.settled(0, case.open())
    case.origin.set(Fault('stall'))
    asked = case.player.seek(60)
    case.player.wait(1)
    case.starving(asked, 60)
    case.until(('failed',), TERMINAL)
    case.note = f'failed after {time.time() - asked:.1f} s'


FREEZE = 'video stopped advancing while audio advanced'
CASES = {
    'control-healthy': healthy,
    'control-pause': pause_control,
    'plant-repeat': planted('repeat', FREEZE),
    'plant-gap': planted('gap', FREEZE),
    'plant-seek': planted('repeat', FREEZE, after_seek=True),
    'plant-silence': planted('silence', 'audio stopped advancing while video advanced'),
    'journey': journey,
    'delay': starved(lambda: Fault('delay', value=2, count=1)),
    'drop': starved(lambda: Fault('drop', value=30_000, count=1)),
    'missing-once': starved(lambda: Fault('missing', count=1)),
    'stall-4s': starved(lambda: Fault('stall'), clears=4),
    'throttle': throttled,
    'slow': slow,
    'slow-6s-segments': slow_long_segments,
    'run-dry': run_dry,
    'seek-while-starved': seek_while_starved,
    'pause-while-starved': pause_while_starved,
    'stop-while-starved': stop_while_starved,
    'trickle-back': trickle_back,
    'trickle-seeks': trickle_seeks,
    'failed-replacement': failed_replacement,
    'dead-origin': dead,
}
ONLY = {'slow-6s-segments': 'hls'}  # No meaning in the other format


def check_speaker():
    """Sound that arrives 0.1 s late once is late from then on. Early sound has to wait."""
    from continuity.receiver import Speaker
    piece = fixtures.RATE // 25

    def heard(arrivals):
        speaker = Speaker()
        return [point for n, t in enumerate(arrivals)
                for point in speaker.hear(t, fixtures.tone('a', n / 25, piece))]
    for arrivals, late in (([n / 25 for n in range(50)], 0),
                           ([n / 25 + .1 * (n >= 25) for n in range(50)], .1),
                           ([n / 25 - .1 * (n >= 25) for n in range(50)], 0)):
        points = heard([100 + t for t in arrivals])
        assert len(points) > 45, len(points)
        found = [t - 100 - media for t, _, media in points]
        assert all(abs(f) < .03 for f in found[:20]), found
        assert all(abs(f - late) < .03 for f in found[-20:]), (late, found)


def self_test():
    fixtures.check_codec()
    detector.self_test()
    check_speaker()
    with tempfile.TemporaryDirectory() as folder:
        Path(folder, 'x.mp4').write_bytes(data := os.urandom(100_000))
        origin = Origin(folder, pace=0)

        def get(span=None, timeout=5):
            link = http.client.HTTPConnection('127.0.0.1', origin.server.server_port, timeout=timeout)
            link.request('GET', '/x.mp4', headers={'Range': span} if span else {})
            reply = link.getresponse()
            return reply.status, reply.read()
        try:
            assert get() == (200, data)
            assert get('bytes=5-9') == (206, data[5:10])
            assert get('bytes=99990-') == (206, data[-10:]) == get('bytes=-10')
            assert get('bytes=100000-')[0] == 416
            origin.set(Fault('missing', count=2))
            assert [get()[0] for _ in range(3)] == [404, 404, 200]
            origin.set(Fault('drop', value=20_000, count=1))
            try:
                get()
                raise AssertionError('not dropped')
            except (http.client.IncompleteRead, ConnectionError):
                pass
            assert get() == (200, data)
            start = origin.set(Fault('delay', value=.3, count=1))
            assert get() == (200, data) and time.time() - start >= .3
            origin.set(Fault('stall'))
            try:
                get(timeout=.3)
                raise AssertionError('not stalled')
            except TimeoutError:
                pass
            # Two silences in one transfer both count.
            link = http.client.HTTPConnection('127.0.0.1', origin.server.server_port, timeout=.3)
            origin.set(Fault('throttle', value=100_000))
            link.request('GET', '/x.mp4')
            slow = link.getresponse()
            # Headers can arrive before the origin enters its send loop. Stall
            # a transfer in progress, not a reply with zero body bytes sent.
            assert slow.read(1) == data[:1]
            for _ in range(2):
                origin.set(Fault('stall'))
                time.sleep(.3)
                assert origin.log[-1]['fault'] == 'stall'
                sent = origin.log[-1]['sent']
                time.sleep(.2)
                assert 0 < origin.log[-1]['sent'] == sent < len(data)
                origin.set(Fault('throttle', value=100_000))
                time.sleep(.2)
                assert origin.log[-1]['sent'] > sent
            slow.close()
            link.close()
            start = origin.set(Fault('throttle', value=200_000))
            assert get() == (200, data) and time.time() - start > .4
            # Two transfers share the slow line.
            start = origin.set(Fault('throttle', value=400_000))
            both = [threading.Thread(target=get) for _ in range(2)]
            for one in both:
                one.start()
            for one in both:
                one.join()
            assert time.time() - start > .4
            # One reply trickles while the next is healthy, also after the fault is gone.
            origin.set(Fault('trickle', value=1000, count=1))
            link = http.client.HTTPConnection('127.0.0.1', origin.server.server_port, timeout=.1)
            link.request('GET', '/x.mp4')
            slow = link.getresponse()
            assert slow.read(1000) == data[:1000] and get() == (200, data)
            origin.set()
            try:
                slow.read(3)
                raise AssertionError('not trickling')
            except TimeoutError:
                pass
            # A client that vanishes between two requests is no error worth a traceback.
            origin.set()
            with contextlib.redirect_stderr(io.StringIO()) as errors:
                for _ in range(5):
                    link = socket.create_connection(('127.0.0.1', origin.server.server_port))
                    link.sendall(b'GET /x.mp4 HTTP/1.1\r\nHost: x\r\nRange: bytes=0-9\r\n\r\n')
                    link.recv(1)
                    link.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack(LINGER, 1, 0))
                    link.close()
                time.sleep(.3)
            assert not errors.getvalue(), errors.getvalue()
        finally:
            origin.close()
    print('PASS self-test: markers, detector and origin. No player was used')


def attempt(case, name):
    """Returns the outcome. Anything but a Failure is a defect in the harness itself."""
    try:
        CASES[name](case)
        case.finish()
    except Failure as failure:
        return f'FAIL {failure}'
    return 'PASS'


def report(player, case, form, name, took, outcome):
    """Prints one result. Returns the heading to count it under."""
    known = player.limits.get((form, name))
    count = 'passed' if not known and outcome == 'PASS' else 'wrong'
    if known and outcome == f'FAIL {known}':
        outcome, count = f'KNOWN LIMIT of the reference: {outcome[5:]}', 'known limits of the reference'
    elif known:
        outcome += ' but a known limit was expected'
    worst = {key: max((abs(m[key]) for m in case.measured if key in m), default=None)
             for key in ('latency', 'video_gap', 'audio_gap', 'worst_offset')}
    shown = ', '.join(f'{k} {1000 * v:.0f}' for k, v in worst.items() if v is not None)
    load, cores = os.getloadavg()[0], os.cpu_count()
    print(f'{form:4} {name:20} {took:4.0f} s  {outcome}'
          + (f'\n     found: {case.note}' if case.note else '')
          + (f'\n     worst ms: {shown}' if shown else '')
          + (f'\n     BUSY MACHINE: load {load:.0f} on {cores} cores, timing is not reliable'
             if load > cores else ''), flush=True)
    return count


def run(options, folder, start_player):
    for clip in SECONDS:
        fixtures.build(folder, clip)
    for plant in PLANTS:
        fixtures.build(folder, 'a', plant)
    counts, named = Counter(), False
    for form, name in [(f, n) for _ in range(options.runs)
                       for f in options.formats for n in options.cases
                       if ONLY.get(n, f) == f]:
        for _ in range(TRIES):
            slept, start = detector.sleep_meter(), time.time()
            origin = Origin(folder)
            player = start_player(origin)
            if not named:
                print(f'{player.name}, {player.version}', flush=True)
                named = True
            case = Case(player, origin, form)
            try:
                outcome = attempt(case, name)
            finally:
                took = time.time() - start
                player.close()
                origin.close()
            if slept() < 1:
                counts[report(player, case, form, name, took, outcome)] += 1
                break
            print(f'{form:4} {name:20} {took:4.0f} s  INVALID, the computer slept for '
                  f'{slept():.0f} s', flush=True)
        else:
            counts['wrong'] += 1
            print(f'{form:4} {name:20}         NO RESULT after {TRIES} tries', flush=True)
    print(', '.join(f'{number} {count}' for count, number in counts.items()))
    return counts['wrong']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--self-test', action='store_true')
    parser.add_argument('--player', choices=['chrome', 'receiver'], default='receiver')
    parser.add_argument('--formats', nargs='+', choices=['mp4', 'hls'], default=['mp4', 'hls'])
    parser.add_argument('--cases', nargs='+', choices=CASES, default=list(CASES))
    parser.add_argument('--runs', type=int, default=1)
    options = parser.parse_args()
    if options.self_test:
        return self_test()
    if not any(ONLY.get(n, f) == f for f in options.formats for n in options.cases):
        parser.error('none of these cases exists in this format')
    if options.player == 'receiver' and not (ROOT / 'tests/continuity.rs').exists():
        print('BLOCKED: this tree has no direct playback receiver to test')
        sys.exit(2)
    with tempfile.TemporaryDirectory(dir=os.getenv('JCODE_SCRATCH_DIR')) as folder:
        if options.player == 'receiver':
            from continuity.receiver import Receiver, build
            program = build()
            wrong = run(options, folder, lambda origin: Receiver(program, origin))
            print('Simulated sender on loopback. This is no evidence for an Apple device.')
        else:
            from playwright.sync_api import sync_playwright
            from continuity.chrome import Chrome
            with sync_playwright() as playwright:
                wrong = run(options, folder, lambda origin: Chrome(playwright, origin))
            print('Reference player only. This is no evidence for openplayd, AirPlay or a device.')
    sys.exit(1 if wrong else 0)


if __name__ == '__main__':
    main()
