# Waves mini-player

Open index.html in Edge. Press play to simulate playback and use the microphone
to expand or collapse synced lyrics. Skip twice to try a track without lyrics.
The preview uses original generated covers and sample text. It produces no audio.
Open the gear in Now Playing to choose Album art (default), Light, Dark,
System or Glass. System follows the device color preference. Glass blurs
the cover behind the player. Higher density darkens the tint without fading
the controls. The native window remains opaque. Preferences persist when
local storage is available and otherwise last for the current session.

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
