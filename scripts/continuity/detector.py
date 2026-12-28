"""Judges playback only from what came out: pictures and sound that name their media time.

A player's own position, state and command replies are recorded but never count as
progress. All times are seconds on one wall clock.
"""
from bisect import bisect_left
import statistics
import time

FROZEN = 2  # Longest tolerated gap in either output while playing
SETTLE = 3
NEAR = 1
APART = 1  # Between the first picture and the first sound at a target
SYNC = .15
AFTER = 5
TAIL = .25  # What played before a request may still come out for so long.
STEP = .02  # Sound readings of one frozen window differ by less than this.


class Failure(Exception):
    pass


def fail(reason, **detail):
    shown = ', '.join(f'{k} {v:.2f}' if isinstance(v, float) else f'{k} {v}'
                      for k, v in detail.items())
    raise Failure(f'{reason} ({shown})')


def sleep_meter(wall=time.time, awake=time.monotonic):
    """Returns a function that tells for how many seconds the computer has slept since.
    Everything stops then, which looks like a freeze but says nothing about the player.
    macOS and Linux stop the second clock during sleep. Windows may not."""
    begun = wall() - awake()
    return lambda: wall() - awake() - begun


class Trace:
    """`video` and `audio` hold (wall time, clip, media seconds) in order of output.
    Unreadable pictures and silence are left out, so they count as no progress."""

    def __init__(self):
        self.video, self.audio = [], []

    def add(self, kind, t, clip, media):
        """In order of output. A player can stamp two pictures alike, or the later one
        slightly earlier, which must not make the first look stale."""
        points = getattr(self, kind)
        points.append((max(t, points[-1][0] + 1e-5) if points else t, clip, media))

    def window(self, kind, start, end):
        points = getattr(self, kind)
        return points[bisect_left(points, start, key=lambda p: p[0]):
                      bisect_left(points, end, key=lambda p: p[0])]


def progress(points, clip):
    """The points that show later media than every one before them."""
    best, moved = None, []
    for t, name, media in points:
        if name == clip and (best is None or media > best + STEP):
            best = media
            moved.append((t, media))
    return moved


def longest_gap(moved, start, end):
    """(length, wall time and media time of the last progress before it)"""
    edges = [(start, None), *moved, (end, None)]
    return max(((b[0] - a[0], a[0], a[1]) for a, b in zip(edges, edges[1:])),
               key=lambda gap: gap[0])


def check_moving(trace, clip, start, end):
    """Both outputs advance from `start` to `end`, neither freezing nor crawling."""
    result, last = {}, {}
    moved = {kind: progress(trace.window(kind, start, end), clip) for kind in ('video', 'audio')}
    for kind, points in moved.items():
        gap, at, _ = longest_gap(points, start, end)
        result[f'{kind}_gap'] = gap
        last[kind] = at
    for kind in moved:
        if result[f'{kind}_gap'] > FROZEN:
            until = last[kind]
            seen = {f'last_{k}': next((m for t, m in reversed(v) if t <= until), 'none')
                    for k, v in moved.items()}
            other = 'audio' if kind == 'video' else 'video'
            still = [m for t, m in moved[other] if until < t < until + result[f'{kind}_gap']]
            fail(f'{kind} stopped advancing' + (f' while {other} advanced' if len(still) > 5 else ''),
                 gap=result[f'{kind}_gap'], **seen)
    for kind, points in moved.items():
        if len(points) < 2:
            fail(f'{kind} never advanced', seconds=end - start, shown=len(points))
        rate = (points[-1][1] - points[0][1]) / (points[-1][0] - points[0][0])
        if rate < .8:
            fail(f'{kind} crawled', rate=rate)
    return result


def offset(trace, clip, start, end):
    """Median and worst smoothed picture time minus sound time, positive if sound is late."""
    sound = [p for p in trace.window('audio', start - .5, end + .5) if p[1] == clip]
    found = []
    for t, name, media in trace.window('video', start, end):
        at = bisect_left(sound, t, key=lambda p: p[0])
        if name == clip and 0 < at < len(sound) and sound[at][0] - sound[at - 1][0] < .25:
            (t0, _, a), (t1, _, b) = sound[at - 1], sound[at]
            found.append(media - a - (b - a) * (t - t0) / ((t1 - t0) or 1))
    if len(found) < 25:
        fail('too few pairs to judge sync', pairs=len(found))
    smooth = [statistics.median(found[i:i + 13]) for i in range(len(found) - 12)]
    return statistics.median(found), max(smooth, key=abs)


def first_at(trace, kind, clip, target, start, end):
    for t, name, media in trace.window(kind, start, end):
        if name == clip and abs(media - target) <= NEAR:
            return t, media
    return None


def shown_since(trace, asked, end):
    """The pictures from `asked` on, without the last ones of what already played. Those may
    still come out for a moment, and only count as such if they continue it in step."""
    shown = trace.window('video', asked, end)
    for t0, playing, media in trace.window('video', asked - TAIL, asked)[-1:]:
        while shown and shown[0][0] < asked + TAIL and shown[0][1] == playing \
                and abs(shown[0][2] - media - (shown[0][0] - t0)) < .1:
            shown = shown[1:]
    return shown


def check_settled(trace, clip, target, asked, end, length, within=SETTLE):
    """The last request (seek, resume or start) at `asked` reached `target` and played on
    until `end` or the end of the clip. Returns what was measured."""
    first = first_at(trace, 'video', clip, target, asked, asked + within)
    heard = first_at(trace, 'audio', clip, target, asked, asked + within)
    if not first or not heard:
        seen = [p[1:] for p in shown_since(trace, asked, asked + within)][-1:]
        fail(f'no {"sound" if first else "picture"} at the target in time', target=target,
             within=within, last_seen=seen or 'nothing')
    if abs(heard[0] - first[0]) > APART:
        fail('sound and picture did not start together', sound_later=heard[0] - first[0])
    begin = max(first[0], heard[0])
    # Leave out the last moments of a clip, where one track can end before the other.
    end = min(end, begin + length - target - NEAR - .5)
    result = {'latency': first[0] - asked, 'sound_latency': heard[0] - asked}
    if end - begin < .5:
        return result
    result |= check_moving(trace, clip, begin, end)
    # Older samples may still arrive before the target does, but never after it.
    for kind in ('video', 'audio'):
        for t, name, media in trace.window(kind, first[0] if kind == 'video' else heard[0], end):
            if name != clip or not target - NEAR <= media <= target + t - asked + NEAR:
                fail(f'stale {kind} after the target', clip=name, media=media, target=target,
                     seconds_later=t - first[0])
    # Not judged in the first half second, which holds the start of both outputs.
    if end - begin > 2:
        result['offset'], result['worst_offset'] = offset(trace, clip, begin + .5, end)
        if abs(result['worst_offset']) > SYNC:
            fail('sound and picture apart', median=result['offset'], worst=result['worst_offset'])
    return result


def check_paused(trace, clip, start, end, target=None):
    """Nothing moves in any direction, and a paused seek shows its target. A picture from
    before the target may still show until the target does."""
    if target is not None:
        shown = [p for p in trace.video if p[0] < end][-1:]
        if not shown or shown[0][1] != clip or abs(shown[0][2] - target) > NEAR:
            fail('the paused picture is not the target', target=target, shown=shown or 'nothing')
        if first := first_at(trace, 'video', clip, target, start, end):
            start = first[0]
    for kind in ('video', 'audio'):
        points = trace.window(kind, start, end)
        if other := [p for p in points if p[1] != clip]:
            fail(f'{kind} of another clip while paused', clip=other[0][1], media=other[0][2])
        media = [p[2] for p in points]
        if media and max(media) - min(media) > .25:
            fail(f'{kind} moved while paused', first=media[0], last=media[-1])


def self_test():
    clocks = [100., 5.]
    slept = sleep_meter(lambda: clocks[0], lambda: clocks[1])
    clocks[:] = 130., 35.
    assert slept() == 0
    clocks[:] = 200., 45.
    assert slept() == 60 and abs(sleep_meter()()) < .1
    """Made-up traces with one defect each. No player or media."""
    def trace(video=lambda t: t, audio=lambda t: t, seconds=20, clip='a'):
        made = Trace()
        for i in range(seconds * 25):
            t = i / 25
            for kind, media in (('video', video(t)), ('audio', audio(t))):
                if media is not None:
                    made.add(kind, 100 + t, clip, media)
        return made

    def held(t):
        return min(t, 8) if t < 12 else t

    def judge(made, target=0.):
        return check_settled(made, 'a', target, 100, 119, 120)

    def fails(reason, action):
        try:
            action()
        except Failure as failure:
            assert str(failure).startswith(reason), failure
            return str(failure)
        raise AssertionError(f'missed: {reason}')

    healthy = judge(trace())
    assert healthy['video_gap'] < .1 and abs(healthy['offset']) < .001, healthy
    judge(trace(held_short := lambda t: min(t, 8) if t < 9.5 else t, held_short))
    report = fails('video stopped advancing while audio advanced', lambda: judge(trace(held)))
    assert 'last_video 8.00' in report and 'last_audio 8.00' in report, report
    fails('video stopped advancing while audio advanced',
          lambda: judge(trace(lambda t: None if 8 < t < 12 else t)))
    fails('video stopped advancing', lambda: judge(trace(held, held)))
    fails('audio stopped advancing while video advanced', lambda: judge(trace(audio=held)))
    fails('audio stopped advancing',
          lambda: judge(trace(audio=lambda t: None if 8 < t < 12 else t)))
    fails('sound and picture apart', lambda: judge(trace(audio=lambda t: t - .2)))
    fails('video crawled', lambda: judge(trace(lambda t: t * .5)))
    fails('no picture at the target in time', lambda: judge(trace(), 30.))
    fails('no sound at the target in time',
          lambda: judge(trace(lambda t: 30 + t), 30.))
    fails('stale video after the target',
          lambda: judge(trace(lambda t: 4. if 1 < t < 1.1 else 30 + t, lambda t: 30 + t), 30.))
    fails('video never advanced', lambda: check_settled(
        trace(lambda t: 0.), 'a', 0, 100, 101.5, 120))
    fails('sound and picture did not start together',
          lambda: judge(trace(audio=lambda t: t if t > 1.5 else None), 1.))
    fails('no sound at the target in time',
          lambda: judge(trace(lambda t: max(0, t - 3.4), lambda t: t - 3.4 if t > 3.4 else None)))
    quiet = lambda t: None
    # The old picture and the one at the target carry the same time. Not stale.
    alike = Trace()
    alike.add('video', 100., 'a', 6.5)
    for i in range(500):
        for kind in ('video', 'audio'):
            alike.add(kind, 100 + i / 25, 'a', 30 + i / 25)
    judge(alike, 30.)

    def missed(*late, clip='a'):
        """Plays until a seek to 60 at 100, then shows only these (seconds after it, media)."""
        made = Trace()
        for i in range(25):
            made.add('video', 99 + i / 25, 'a', 5.5 + i / 25)
        for t, media in late:
            made.add('video', 100 + t, clip, media)
        return fails('no picture at the target in time', lambda: judge(made, 60.))
    # The last pictures from before the seek can come out just after it. Nothing else can.
    assert 'last_seen nothing' in missed()
    assert 'last_seen nothing' in missed((.01, 6.5), (.05, 6.54))
    assert "last_seen [('a', 7.5)]" in missed((.01, 6.5), (1., 7.5))  # Plays on
    assert "last_seen [('a', 6.5)]" in missed((1., 6.5))  # Comes back later
    assert "last_seen [('a', 30.0)]" in missed((.01, 30.))  # Another place
    assert "last_seen [('b', 6.5)]" in missed((.01, 6.5), clip='b')
    check_paused(trace(lambda t: 8., quiet), 'a', 101, 119, 8)
    check_paused(trace(lambda t: 60. if t < 2 else 8., quiet), 'a', 101, 119, 8)
    fails('video moved while paused', lambda: check_paused(trace(), 'a', 101, 119))
    fails('video moved while paused', lambda: check_paused(trace(lambda t: 90 - t), 'a', 101, 119))
    fails('video of another clip', lambda: check_paused(trace(clip='b'), 'a', 101, 119))
    fails('the paused picture is not the target',
          lambda: check_paused(trace(lambda t: 8., lambda t: None), 'a', 101, 119, 50))
