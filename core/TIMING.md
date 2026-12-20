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

## Repeat recovery and vocal timing diagnostics

When a duration correction changes the track ID near the end, the recorder
retains the previous lyric rows and duration through the repeat tick. Use
the offline probe for older V2 recordings that lost their lines on repeat:

    node src/probe.js "path/to/benchmark.json" skate

The probe uses the last line revision, checks every word index against the
last schedule for that line, and reconstructs text with single spaces. It
cannot restore original whitespace or missing provider metadata. It reports
a candidate plan in memory and never modifies the original or installed cache.
All reported times are milliseconds on the song clock. For words beginning
with sk, st or sp, it looks for sustained high-band energy followed by a
mid-band rise. The score is a ranking heuristic, not a probability.
Check unrelated beats too. False positives are expected in a full mix.

The separate align(words, probabilities, hopMs, blank) export accepts one
array of discrete phone labels per word, and one object mapping phone labels
to probabilities per acoustic-model frame. The default blank is underscore.
It returns CTC best-path word spans relative to the input clip, or null if
there is no legal path. Repeated phones need a blank between them. Spans
describe model emissions and need manual validation for sung durations.
Tests use synthetic emissions. Waves does not include an acoustic model.
Never substitute the twelve benchmark levels for phone probabilities.
Neither probe affects live highlighting.

## Tap-along reference

While a benchmark records, tap any key (or click the lyrics) the moment each
word starts in your ears. Each tap is saved as `[songMs, lineIndex]` in `taps`.
Clicks don't seek during a recording. Taps carry human reaction time (often
150-250 ms, fairly steady per person), so compare the spread of
(highlight start - tap) rather than its raw median, or subtract the median
tap delay measured on an easy, steady line first.
