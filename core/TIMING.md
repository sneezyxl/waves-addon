# Local timing experiment

Start the track paused at zero. Open Appearance, choose Record timing benchmark,
then play through with Karaoke visible. The meter runs only during the benchmark.
Switching tracks or pressing the button again stops recording. Hiding the host
can discard the session. Capture is limited to Spotify process loopback.

The JSON in %APPDATA%\Waves includes song metadata, lyric text, line revisions,
planned offsets, observed DOM fill changes and 10 ms feature frames. Version 2
frames are [songMs, midDb, bassDb, positiveFluxDb, twelveBandLevelsDb].
The IIR bands use mel-spaced edges. There is no PCM in the file. Treat the
metadata, lyrics and spectral information as private. A DOM update does not
prove a compositor paint, and audio peaks do not identify phonemes.

An uninterrupted full run with strictly ordered line times produces a candidate
plan for later plays. The 12 most recent plans are stored in timing-cache-v2.json
in the same directory. Exit Waves and delete that file to reset estimates.
No lyrics or audio features are needed in the cache. The key includes recording
metadata and ordered lyric text. Timing conflicts disable reuse. Supplied
word times take priority on matching lines. Without a known end, the live
estimate uses recent milliseconds per word. With final boundaries, internal
word estimates can move up to 90 ms toward energy rises with a bass penalty.
This heuristic cannot verify sung words or sustained notes.

Run from core/rust with Node 18 or later:

    node src/timing.test.js
    node src/timing.test.js "path/to/timing-benchmark-....json"

The optional recording stays local. Compare recorded starts with simulated
60 Hz opportunities, then verify an actual second play. Check schedules for
source "cached". Score vocal errors separately against hand-labelled timings
for the same recording. Compare median and p95 absolute onset error and missed
words across fast rap, sustained vocals, percussion-heavy and quiet passages.
Do not treat simulated coverage as measured vocal accuracy.
