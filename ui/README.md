# Waves mini-player

Open index.html in Edge. Press play to simulate playback and use the microphone
to expand or collapse synced lyrics. Skip twice to try a track without lyrics.
The preview uses original generated covers and sample text. It produces no audio.

Open `index.html#karaoke` in Edge for a silent, auto-playing karaoke demo.
For a standalone copy with Glass as the default, run `node build-karaoke.cjs`
from `ui/` and open `dist/Karaoke.html`.
Switch between Classic and Karaoke above the lyrics and scrub to replay a word.
Tides uses hand-authored sample cues. Afterglow estimates timing from word length
and the interval between lines. Skip again to test missing lyrics. Reduced motion
uses whole-word steps. Hand-authored cues stay in the preview.

The Windows player opens synced lyrics in Karaoke by default. Choose Classic above
the lyrics to return to whole-line highlighting. The player saves this preference
when browser storage is available. Windows estimates word timing from line starts
and word length. The fill can drift from the vocals, especially during pauses or
fast verses. Each new line resets the estimate. No audio or extra service is used.

Open the gear in Now Playing to choose Album art (default), Light, Dark,
System, Glass or the preview-only Adaptive Game. System follows the device
color preference. Glass density darkens the blurred cover. Background opacity
fades the entire Glass or Adaptive Game background independently of the controls.
At 0% only the preview scene is visible behind the controls.

Switch between Forest, Snow, Canyon and Night to test sampled colors. The
preview samples a synthetic canvas, never the screen. Automatic contrast
estimates light or dark text from the scene and tint. Turning it off fixes
text to white. Smooth transitions respect reduced motion. Preferences persist
where browser storage is available, otherwise only for this session.

The native host remains opaque. Lowering Glass opacity there reveals the
host background. Live adaptation needs native transparency, overlay-excluded
scene sampling and an agreed way to send stable color samples to the UI.
The current IPC contract provides none of these. No game capture is active.

Browse All, Music, Podcasts or Audiobooks without stopping playback. Choose
Now Playing to return or select a tile to play that sample. Browsing uses
local fixtures because the IPC contract does not expose a Spotify catalog.

Use the magnifying glass to search all samples by title, artist or album.
Select a result or press Enter for the first match. Escape returns to the
previous view. The last five distinct selections appear when the field is
empty and persist if browser storage is available. The desktop host hides
the preview categories. Live search and playback by ID need core support.

Click the speaker to show the volume slider. Unmute restores the previous
level. Volume is simulated until the IPC contract supports reading and
setting Spotify volume.

Use the plus button to expand Liked Songs and sample playlists below the
controls. Cancel or collapse to discard edits. Done applies
the changes. Click the checkmark to edit them. These selections use local
browser storage when available. The IPC contract has no library commands,
playlist data or stable Spotify library identifiers. Both owners will need
to agree on integration before this can update a real account.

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
