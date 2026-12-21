## Context

Openplayd accepts one clear track per local publication. A browser relay and a native AirPlay session have different senders and acceptance criteria.

## Decisions

Use a fresh headless Chrome context (Playwright) and the [official Big Buck Bunny player](https://www.youtube.com/watch?v=aqz-KE-bpKQ), Blender Foundation 2008, 4K version Janus B. Kristensen 2013. Use normal browser playback only and the [media element stream](https://developer.chrome.com/blog/capture-stream) for a few seconds. No account, network interception, protected input, user profile, camera, screen or microphone. Abort on an ad, restricted source or failed playback. Avoid archiving test media. Convert the short sample to clear PCM and H.264 with FFmpeg, then compare receiver output with that exact input, not another play of the remote film. Check actual movement and non-silence. Exercise pause, resume and seek in the browser separately from RTSP control.

## Risks / Trade-offs

Availability, browser support, network policies and UI changes can block this test. An unavailable test is never a pass. No simultaneous A/V sync or native Apple discovery, negotiation or playback is proven by separate local publications. No remote URL is supplied to the daemon.

## Migration Plan

Keep the browser trial explicitly opt-in. Test a native sender separately on an authorized lab network only. Track release gates under #8.
