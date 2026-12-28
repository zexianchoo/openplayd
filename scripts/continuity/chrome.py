"""Reference player: a <video> element in headless Chrome. It is not the receiver.

It fetches, buffers, decodes, seeks and recovers for real, so it shows that the origin,
the fixtures and the detector work together. Its results never count for openplayd.
Nothing is shown or heard: no window, and an audio context without an output device.
"""
import base64
import time

from .detector import Trace
from .fixtures import BITS, RATE, read_marker, read_sound

PAGE = b'<!doctype html><title>continuity</title><video muted playsinline preload=auto></video>'

# Runs in the page. Keeps [wall time, media time, gray pixels] of a part of each picture
# shown, and [wall time of the first sample, mono s16 sound].
TAP = r"""({selector, columns, rows, top, part, rate}) => {
    const v = document.querySelector(selector);
    const tap = window.tap = {video: [], pcm: [], events: [], v};
    // Not performance.timeOrigin, which can be tens of milliseconds off the wall clock.
    const origin = Date.now() - performance.now();
    const canvas = new OffscreenCanvas(columns, rows);
    const pen = canvas.getContext('2d', {willReadFrequently: true});
    const frame = (now, meta) => {
        pen.drawImage(v, 0, meta.height * top, meta.width, meta.height * part, 0, 0, columns, rows);
        const data = pen.getImageData(0, 0, columns, rows).data;
        const green = Array.from({length: columns * rows}, (_, i) => data[4 * i + 1]);
        tap.video.push([(origin + meta.expectedDisplayTime) / 1000, meta.mediaTime, green]);
        v.requestVideoFrameCallback(frame);
    };
    v.requestVideoFrameCallback(frame);
    for (const name of ['waiting', 'playing', 'pause', 'seeking', 'seeked', 'ended', 'error', 'stalled'])
        v.addEventListener(name, () => tap.events.push([Date.now() / 1000, name, v.currentTime]));
    // An audio context with no device still pulls sound at the normal speed.
    const context = tap.context = new AudioContext({sampleRate: rate, sinkId: {type: 'none'}});
    const node = context.createScriptProcessor(2048, 2, 1);
    context.createMediaElementSource(v).connect(node);
    node.connect(context.destination);
    v.muted = false;
    let ahead = -Infinity;
    node.onaudioprocess = e => {
        // The smallest delay seen between the two clocks is the one without jitter.
        ahead = Math.max(ahead, context.currentTime - performance.now() / 1000);
        const data = e.inputBuffer.getChannelData(0);
        const pcm = new Int16Array(data.length);
        for (let i = 0; i < data.length; i++) pcm[i] = Math.max(-1, Math.min(1, data[i])) * 32767;
        const start = e.playbackTime - 2 * data.length / rate;
        tap.pcm.push([origin / 1000 + start - ahead, pcm]);
    };
    tap.take = () => {
        const taken = {video: tap.video.splice(0), events: tap.events.splice(0),
            pcm: tap.pcm.splice(0).map(([t, pcm]) =>
                [t, new Uint8Array(pcm.buffer).toBase64()]),
            state: {position: v.currentTime, duration: v.duration || 0, paused: v.paused,
                    ended: v.ended, seeking: v.seeking, ready: v.readyState,
                    error: v.error && v.error.code, context: context.state}};
        return taken;
    };
    return context.resume().then(() => context.state);
}"""


class Chrome:
    name = 'chrome (reference, not the receiver)'
    # (format, case): its exact failure, after the case has proven that the fault was reached.
    # Any other outcome counts as wrong. The receiver has no such excuse.
    limits = {(form, name): failure for form in ('mp4', 'hls') for name, failure in {
        # It asks once, reports an error on the 404 within milliseconds and never asks again.
        'missing-once': 'no picture at the target in time (target 60, within 5, last_seen nothing)',
        # It waits for a silent server without a limit of its own.
        'dead-origin': 'no failed state (after 15, state buffering)',
        # After a reply that trickles, it does not get to a healthy part in time.
        'trickle-back': 'no picture at the target in time (target 20, within 3, last_seen nothing)',
    }.items()} | {
        # Only in HLS. It recovers in MP4.
        ('hls', 'trickle-seeks'):
            'no picture at the target in time (target 70, within 5, last_seen nothing)'}

    def __init__(self, playwright, origin):
        self.origin, self.trace, self.events, self.state = origin, Trace(), [], {}
        origin.pages['player.html'] = PAGE
        self.browser = playwright.chromium.launch(
            channel='chrome', headless=True, args=['--autoplay-policy=no-user-gesture-required'])
        self.version = f'Chrome {self.browser.version}'
        self.page = self.browser.new_page()
        self.page.goto(f'{origin.url}/player.html')
        if self.page.evaluate(TAP, {'selector': 'video', 'columns': BITS, 'rows': 1, 'top': .8,
                                    'part': .15, 'rate': RATE}) != 'running':
            raise RuntimeError('no silent audio context')

    def _do(self, script, value=None):
        now = time.time()
        self.page.evaluate('([value]) => { const v = tap.v; ' + script + ' }', [value])
        return now

    def open(self, path):
        return self._do('v.src = value; v.play().catch(() => {});', f'{self.origin.url}/{path}')

    def play(self):
        return self._do('v.play().catch(() => {});')

    def pause(self):
        return self._do('v.pause();')

    def seek(self, seconds):
        return self._do('v.currentTime = value;', seconds)

    def stop(self):
        return self._do("v.pause(); v.removeAttribute('src'); v.load();")

    def open_outputs(self):
        return 0  # The page always owns them.

    def left_over(self):
        return None  # The browser's own business.

    def status(self):
        state = self.state
        return ('failed' if state['error'] else 'ended' if state['ended'] else
                'paused' if state['paused'] else 'buffering' if state['ready'] < 3 else 'playing')

    def poll(self):
        taken = self.page.evaluate('tap.take()')
        for t, _, blocks in taken['video']:
            if found := read_marker(sum((block > 127) << bit for bit, block in enumerate(blocks))):
                self.trace.add('video', t, *found)
        for t, pcm in taken['pcm']:
            for at, found in read_sound(base64.b64decode(pcm)):
                if found:
                    self.trace.add('audio', t + at, *found)
        self.events += taken['events']
        self.state = taken['state']
        return self.state

    def wait(self, seconds):
        end = time.time() + seconds
        while (left := end - time.time()) > 0:
            time.sleep(min(.2, left))
            self.poll()
        return time.time()

    def close(self):
        self.browser.close()
