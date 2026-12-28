# M10 11.2 stereo ramp

`ramp.alac` is one compressed, headerless ALAC access unit made here with
FFmpeg 8.0 from 352 synthetic stereo frames. No recording or container.
SHA-256 `1e2ddbd0088cb80e75c6fdd0c14e3768ffbdd41b399d811e86b5d705de5fb24b`.
Rebuild in this directory (encoding may vary with FFmpeg version):

```python
import pathlib, struct, subprocess
pcm = b''.join(struct.pack('<hh', i*151-30000, 31000-i*173) for i in range(352))
encoded = subprocess.check_output(
    'ffmpeg -hide_banner -loglevel error -f s16le -ar 44100 -ac 2 -i pipe:0 -c:a alac -f data -map 0:a pipe:1'.split(), input=pcm)
pathlib.Path('ramp.alac').write_bytes(encoded)
```

The oracle is the input formula, not another decode. Reordering, loss and
control transitions use deterministic packet numbers in the tests.
