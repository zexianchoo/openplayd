"""Manual only: seek, scrub, starve and change clips in the real YouTube player while it
plays, and judge the pictures and sound that come out of headless Chrome.

Most seeks stay within the first half minute. YouTube serves that much to an anonymous
headless browser and may refuse the rest. A refusal is reported, never worked around.

This is YouTube's own player, not AirPlay. openplayd is not involved, so no result here
counts for it. The films are Blender Foundation shorts, watched anonymously. Nothing is
saved, shown or heard, and no media address is read or printed.
"""
from array import array
import base64
import os
import sys
import time

from playwright.sync_api import Error, sync_playwright

from continuity.chrome import TAP
from continuity.detector import FROZEN, Failure, Trace, fail, longest_gap, progress, sleep_meter

FILMS = {'aqz-KE-bpKQ': 'Big Buck Bunny', 'eRsGyueVLvQ': 'Sintel'}
VIDEO = '#movie_player video.html5-main-video'
RATE = 44_100
SETTLE = 10  # A public network, unlike the 3 seconds allowed on loopback.
PLAY = 8
LOUD = 30  # Peak of 32767
MOVES = 4  # Sintel opens with 2.9 s of one unchanging picture, which looks like a freeze.


class Refused(Exception):
    """YouTube did not serve this part. Neither a pass nor a failure of playback."""


class Player:
    def __init__(self, page):
        self.page, self.trace, self.pixels, self.events, self.state = page, Trace(), None, [], {}
        self.film = None

    def start(self, film):
        self.page.goto(f'https://www.youtube.com/watch?v={film}', wait_until='domcontentloaded')
        self.page.wait_for_selector(VIDEO, state='attached')
        self.page.wait_for_function('film => document.title.includes(film)', arg=FILMS[film])
        if self.page.evaluate(TAP, {'selector': VIDEO, 'columns': 32, 'rows': 18, 'top': 0,
                                    'part': 1, 'rate': RATE}) != 'running':
            fail('no silent audio context')
        self.film = film
        return self.do('v.play().catch(() => {});')

    def do(self, script, value=None):
        now = time.time()
        self.page.evaluate('([value]) => { const v = tap.v; ' + script + ' }', [value])
        return now

    def wait(self, seconds):
        end = time.time() + seconds
        while time.time() < end:
            time.sleep(max(0, min(.2, end - time.time())))
            taken = self.page.evaluate('tap.take()')
            for t, media, pixels in taken['video']:
                # A picture identical to the one before it is not progress.
                if pixels != self.pixels:
                    self.trace.add('video', t, self.film, media)
                self.pixels = pixels
            for t, pcm in taken['pcm']:
                samples = array('h', base64.b64decode(pcm))
                if max(samples) > LOUD:
                    self.trace.add('audio', t + len(samples) / 2 / RATE, None, None)
            self.events += taken['events']
            self.state = taken['state']
            blocked = self.page.evaluate("""() => tap.v.mediaKeys ? 'protected media' :
                document.querySelector('.ad-showing') ? 'an advertisement' : ''""")
            if blocked or self.state['error']:
                fail(blocked or 'player error')
        return time.time()

    def notice(self):
        """The player's own error text, which holds no address."""
        return self.page.evaluate("""() => [...document.querySelectorAll('.ytp-error')]
            .map(e => e.innerText.split('\\n')[0].slice(0, 80)).join(' ').trim()""")

    def judge(self, target, asked, played=PLAY, within=SETTLE):
        """New pictures from the target on, and sound, for `played` seconds after arrival."""
        while time.time() < asked + within:
            self.wait(.2)
            shown = [p for p in self.trace.window('video', asked, time.time())
                     if p[1] == self.film and target - 1 <= p[2] <= target + time.time() - asked + 1]
            if len(shown) > 1:
                break
        else:
            fail('no moving picture at the target in time', target=target, within=within,
                 state=str({k: self.state[k] for k in ('position', 'paused', 'seeking', 'ready')}),
                 youtube_says=self.notice() or 'nothing')
        first = shown[0]
        end = self.wait(first[0] + played - time.time()) - .5
        moved = progress(self.trace.window('video', first[0], end), self.film)
        gap, _, media = longest_gap(moved, first[0], end)
        heard = [(p[0], 0) for p in self.trace.window('audio', first[0], end)]
        silence, *_ = longest_gap(heard, first[0], end)
        if gap > FROZEN:
            fail('picture stopped changing' + (' while sound continued' if silence < FROZEN else ''),
                 gap=gap, last_video=media if media is not None else 'none')
        if silence > played * .75:
            fail('no sound', silence=silence)
        if moved[-1][1] > target + end - asked + 1:
            fail('jumped ahead', media=moved[-1][1])
        waits = sum(1 for t, name, _ in self.events if name == 'waiting' and t > first[0])
        return (f'first new picture after {first[0] - asked:.2f} s, longest picture gap '
                f'{gap:.2f} s, longest quiet {silence:.2f} s, later rebuffers {waits}')


def steps(player, network):
    """Yields (name, action). Each action returns what it measured."""
    # What the progress bar uses. The player ignores a bare currentTime outside its buffer.
    seek = "document.querySelector('#movie_player').seekTo(value, true);"

    def pause():
        asked = player.do('v.pause();')
        end = player.wait(3)
        moved = progress(player.trace.window('video', asked + .5, end), player.film)
        if len(moved) > 1:
            fail('advanced while paused', pictures=len(moved))
        at = player.state['position']
        return 'still for 2.5 s, then ' + player.judge(at, player.do('v.play().catch(() => {});'))

    def scrub():
        for target in (24, 3, 17, 8, 21, 5, 19):
            player.do(seek, target)
            player.wait(.1)
        return player.judge(12, player.do(seek, 12))

    def four():
        measured = [player.judge(t, player.do(seek, t), 3) for t in (20, 6, 23)]
        return ' / '.join([*measured, player.judge(9, player.do(seek, 9))])

    def following():
        player.film = 'eRsGyueVLvQ'
        asked = time.time()
        player.page.evaluate("id => document.querySelector('#movie_player').loadVideoById(id)",
                             player.film)
        result = f'from {MOVES} s in, ' + player.judge(MOVES, asked, within=SETTLE + MOVES)
        playing = player.page.evaluate(
            "document.querySelector('#movie_player').getVideoData().video_id")
        if playing != player.film:
            fail('another clip plays')
        return result + ' / ' + player.judge(18, player.do(seek, 18))

    def far():
        try:
            return player.judge(300, player.do(seek, 300), within=20)
        except Failure as failure:
            if said := player.notice():
                raise Refused(f'YouTube says "{said}"') from failure
            raise

    def outage():
        """Plays until the buffer runs dry, then lets the player recover by itself."""
        network(True)
        try:
            limit = time.time() + 90
            while player.state['ready'] > 2:
                if time.time() > limit:
                    fail('the buffer never ran dry')
                player.wait(.5)
            dry = player.wait(3)
            at = player.state['position']
            if len(player.trace.window('video', dry - 2, dry)) > 1:
                fail('pictures went on without data')
        finally:
            network(False)
        return f'ran dry at {at:.1f} s, then ' + player.judge(at, time.time(), within=20)

    def start():
        """The page plays by itself while it loads, so the film may already be under way."""
        asked = player.start('aqz-KE-bpKQ')
        at = player.page.evaluate('tap.v.currentTime')
        if at > 10:
            fail('did not start near the beginning', media=at)
        return f'under way at {at:.2f} s, ' + player.judge(at, asked, within=20)

    yield 'start', start
    yield 'pause and resume', pause
    yield 'seek forward', lambda: player.judge(22, player.do(seek, 22))
    yield 'seek backward', lambda: player.judge(4, player.do(seek, 4))
    yield 'four seeks', four
    yield 'scrub', scrub
    yield 'next film, then seek', following
    yield 'run dry offline, then recover', outage
    yield 'seek far beyond the buffer', far  # Last, because a refusal ends the session.


def main():
    if os.getenv('CI'):
        raise SystemExit('manual network check only')
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(
            channel='chrome', headless=True, args=['--autoplay-policy=no-user-gesture-required'])
        page = browser.new_page(viewport={'width': 960, 'height': 720})
        page.set_default_timeout(20_000)
        session = page.context.new_cdp_session(page)
        session.send('Network.enable')

        def network(offline):
            session.send('Network.emulateNetworkConditions', {
                'offline': offline, 'latency': 0, 'downloadThroughput': -1, 'uploadThroughput': -1})
        print(f'Chrome {browser.version}, public YouTube player, anonymous', flush=True)
        slept = sleep_meter()
        for name, action in steps(Player(page), network):
            try:
                result = action()
                if slept() > 1:
                    fail('the computer slept', seconds=slept())
                print(f'PASS {name}: {result}', flush=True)
            except Refused as refusal:
                print(f'BLOCKED {name}: {refusal}. Not tested, the steps before it passed.')
                print("This is YouTube's own web player only. It never reaches openplayd.")
                sys.exit(2)
            except (Failure, Error) as error:
                # A browser error can contain addresses.
                reason = error if isinstance(error, Failure) else type(error).__name__
                print(f'INVALID {name}: the computer slept for {slept():.0f} s' if slept() > 1
                      else f'FAIL {name}: {reason}', flush=True)
                print('Stopped at the first failure. The later steps were not run.')
                sys.exit(1)
    print("PASS in YouTube's own web player only. BLOCKED for openplayd: this route never "
          'reaches a receiver, and AirPlay needs an Apple sender.')


if __name__ == '__main__':
    main()
