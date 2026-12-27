# web-audio: can a browser play a song? (ADR-0019, M6b piece 1)

A small playground that measures the machine it's opened on: 16 tracks read
from the browser's own file store, a compressor on each, two instruments and a
limiter. Thrown away after ADR-0019; the numbers stay.

    ./build.sh                               # out/, under 1 MB, nothing else in it
    python3 test/serve.py 8091 # then http://localhost:8091
    cargo test --release                     # the engine, with no browser near it

| File | What it holds |
|---|---|
| `src/engine.rs` | The mix. Allocates nothing while it plays |
| `src/clock.rs` | Finds time the device lost, from a clock of whole milliseconds |
| `src/loopback.rs` | Times a chirp from the speaker to the microphone |
| `src/song.rs` | Eight bars to play, from patterns written by hand |
| `src/ffi.rs` | What the page calls: numbers only, no glue |
| `page/sound.js` | The audio thread, with the engine inside it |
| `page/disk.js` | The storage worker: makes the song, reads it 3 s ahead |
| `page/page.js` | The playground, the tests and the report |
| `page/sw.js` | Adds the two headers shared memory needs, only for that way |
| `test/drive.mjs` | Runs the page in a real Chrome from outside. Not published |

A phone needs HTTPS for sound and microphone; localhost counts on this PC only.
Nothing is sent anywhere: the report is text you copy yourself.
