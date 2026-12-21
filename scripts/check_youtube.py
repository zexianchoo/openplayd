"""Manual only: public Blender film in anonymous Chrome -> two local RTSP sends."""
import base64
import os
import struct

from playwright.sync_api import Error, sync_playwright

from check_ingress import BIN, ff, publish, verify

# Big Buck Bunny, Blender Foundation. No arbitrary URLs or user profile.
URL = 'https://www.youtube.com/watch?v=aqz-KE-bpKQ&t=36s'
VIDEO = '#movie_player video.html5-main-video'
SAMPLE = r"""async v => {
    const valid = () => !v.mediaKeys && !v.paused && !v.ended && !v.error &&
        !document.querySelector('.ad-showing') && v.duration > 620 && v.duration < 650 &&
        new URL(location.href).searchParams.get('v') === 'aqz-KE-bpKQ';
    if (!valid()) throw Error('not the clear test player');
    const stream = v.captureStream();
    const tracks = stream.getTracks();
    if (stream.getAudioTracks().length !== 1 || stream.getVideoTracks().length !== 1)
        throw Error('missing tracks');
    const recorder = new MediaRecorder(stream, {mimeType:'video/webm;codecs=vp8,opus',
                                                videoBitsPerSecond:1200000});
    const chunks = [];
    const start = v.currentTime;
    let ok = true;
    const observed = setInterval(() => { ok = ok && valid(); }, 100);
    try {
        await new Promise((resolve, reject) => {
            recorder.ondataavailable = e => chunks.push(e.data);
            recorder.onerror = () => reject(Error('media recording failed'));
            recorder.onstop = resolve;
            setTimeout(() => reject(Error('recording timeout')), 6500);
            recorder.start();
            setTimeout(() => recorder.stop(), 3000);
        });
        const elapsed = v.currentTime - start;
        if (!ok || !valid() || elapsed < 2.5 || elapsed > 4) throw Error('source interrupted');
        const blob = new Blob(chunks);
        if (!blob.size || blob.size > 4000000) throw Error('invalid sample size');
        const sample = await new Promise((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(reader.result.split(',')[1]);
            reader.onerror = () => reject(Error('read failed'));
            reader.readAsDataURL(blob);
        });
        return {sample, elapsed};
    } finally {
        clearInterval(observed);
        tracks.forEach(t => t.stop());
        v.pause();
    }
}"""


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def player_sample():
    stage = 'launch Chrome'
    try:
        with sync_playwright() as pw:
            browser = pw.chromium.launch(channel='chrome', headless=True)
            page = browser.new_page(viewport={'width': 960, 'height': 720})
            page.set_default_timeout(20000)
            stage = 'open public watch page'
            page.goto(URL, wait_until='domcontentloaded')
            video = page.locator(VIDEO).first
            stage = 'start muted playback'
            video.evaluate('v => { v.muted = true; v.play().catch(() => {}); }')
            page.wait_for_function("""sel => {
                const v = document.querySelector(sel);
                return v && !v.paused && v.readyState >= 3 && v.currentTime >= 36.5 &&
                    !document.querySelector('.ad-showing') && !v.mediaKeys;
            }""", arg=VIDEO)
            require('Big Buck Bunny' in page.title(), 'unexpected film')
            stage = 'pause, seek and resume'
            paused = video.evaluate('v => {v.pause(); return v.paused && v.currentTime;}')
            require(paused and paused > 36, 'pause not observed')
            video.evaluate('v => {v.currentTime = 65; v.play().catch(() => {});}')
            page.wait_for_function("""sel => {
                const v = document.querySelector(sel);
                return !v.paused && !v.seeking && v.readyState >= 3 &&
                    v.currentTime > 65.5 && v.currentTime < 70;
            }""", arg=VIDEO)
            stage = 'observe clear audio and video'
            result = video.evaluate(SAMPLE)
            print(f"Chrome {browser.version}: paused at {paused:.2f}s, sought to 65s, "
                  f"resumed for {result['elapsed']:.2f}s", flush=True)
            return base64.b64decode(result['sample'], validate=True)
    except Error as error:
        # Never print browser URLs, cookies, page content or stream data.
        raise SystemExit(f'YouTube playback unavailable at {stage} ({type(error).__name__})') from None


def main():
    require(not os.getenv('CI'), 'manual network check only')
    require(BIN.is_file(), 'run cargo build --locked first')
    sample = player_sample()
    inputs = ['-protocol_whitelist', 'pipe', '-f', 'webm', '-i', 'pipe:0', '-t', '2']
    pcm = ff(*inputs, '-vn', '-ar', '44100', '-ac', '2', '-f', 's16be', '-', data=sample)
    require(len(pcm) >= 264600 and len(pcm) % 4 == 0, 'missing audio')
    active = sum(abs(sample) > 32 for sample, in struct.iter_unpack('>h', pcm))
    require(active > len(pcm) // 200, 'silent audio')
    verify('YouTube L16', pcm, publish('l16', pcm, ['-f', 's16be', '-ar', '44100', '-ac', '2']))
    clip = ff(*inputs, '-an', '-vf', 'fps=10,scale=320:180', '-pix_fmt', 'yuv420p',
              '-c:v', 'libx264', '-preset', 'ultrafast', '-tune', 'zerolatency',
              '-f', 'h264', '-', data=sample)
    decode = ['-f', 'h264', '-i', 'pipe:0', '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-']
    expected = ff(*decode, data=clip)
    size = 320 * 180 * 3 // 2
    frames = [expected[i:i+size] for i in range(0, len(expected), size)]
    require(len(frames) >= 15 and len(expected) % size == 0, 'missing frames')
    # Ignore tiny encoder differences when looking for a frozen picture.
    luma = [frame[:320*180:16] for frame in frames]
    moving = sum(sum(abs(x-y) > 8 for x, y in zip(a, b)) > 36
                 for a, b in zip(luma, luma[1:]))
    require(moving >= 5, 'frozen video')
    observed = ff(*decode, data=publish('h264', clip, ['-f', 'h264']))
    verify(f'YouTube H.264 ({len(frames)} frames)', expected, observed)
    print('PASS browser relay only: separate loopback tracks, not native AirPlay')


if __name__ == '__main__':
    main()
