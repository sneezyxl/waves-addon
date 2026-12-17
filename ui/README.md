# Waves mini-player

Open index.html in Edge. Press play to simulate playback and use the microphone
to expand or collapse synced lyrics. Skip twice to try a track without lyrics.
The preview uses original generated covers and sample text. It produces no audio.
Click the speaker to show the volume slider. Unmute restores the previous
level. Volume is simulated until the IPC contract supports reading and
setting Spotify volume.

No build or package installation is required. Run these checks from ui/ with
Node 22+ and Edge installed (set EDGE to override the executable path).

    node --check player.js
    node --check preview.js
    node test.cjs

For integration, replace preview.js with a host adapter. Pass a command sender
to makePlayer and forward track_updated, timeline_tick and lyrics_updated
objects to the returned function. The host needs room for the expanded panel.
Pixel sampling requires same-origin or readable artwork. Restricted images use
the fallback blue background.

## For both UI and core owners

Shuffle and repeat are preview-only. The shared contract lacks commands and
reported state for these modes. Agree on those through the shared review
process before enabling them for live playback.
