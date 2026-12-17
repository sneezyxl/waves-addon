# Waves for Windows

Extract the ZIP and open Waves.exe on Windows 10 (19041+) or 11 x64 with the Microsoft Edge WebView2 Runtime. The build is unsigned. Play a song in Spotify Desktop. Waves waits for one Spotify session with a title and timeline. No Waves account, GitHub account or developer keys are needed.

Drag the header or waiting screen. Open the gear menu and select Quit Waves, or press Alt+F4 when focused. The waiting screen has its own Quit Waves button. The player is borderless and always on top. Shortcuts are global. Waves reports conflicts instead of overriding other apps.

| Hold Ctrl+Alt and press | Action |
| --- | --- |
| W | Toggle click-through. Unlock before dragging or closing. |
| H | Hide and unload the player, or restore it |
| Space | Play or pause |
| Left / Right | Previous / next |
| Down / Up | Seek back / forward ten seconds |

## Using the overlay

- Drag the progress bar to seek. Shuffle and repeat light up when Spotify reports support through Windows media controls. A dimmed button means the session did not expose that operation.
- The speaker opens the Windows mixer control for Spotify on the default multimedia output. It stays unavailable when no single Spotify audio session can be identified. This does not change the system volume or a remote Spotify Connect device.
- Open the microphone and choose **Load synced lyrics** to send the title, artist, album and duration to LRCLIB over HTTPS. The microphone icon opens a lyrics view and never records sound. While the view stays open, subsequent tracks are looked up automatically. Close it to stop new lookups. One result is cached in memory. Some songs have no timed lyrics.
- The plus button opens a search field prefilled with the song and artist. Search, Liked Songs and Playlists open Spotify Desktop. Finish saves, playlist edits and browsing there. Spotify controls which app links are supported.
- In the gear menu, choose Glass and adjust density and opacity. Adaptive art tints the background from the current album cover. Appearance depends on desktop composition. Waves never captures your screen.

The preview does not include an AI DJ or Discord integration.

## Memory

The renderer holds the current cover. Waves accepts up to 2 MiB of PNG/JPEG data per cover, skips unchanged covers and retries missing art after 15 seconds. Pausing keeps the card visible and suppresses identical ticks. Manual hide releases the renderer and stops periodic media reads. Media shortcuts still work. After a connected session disappears for ten seconds the renderer unloads if the restore shortcut is available. Waves checks every three seconds for a new track and restores the card unless manually hidden.
