# Waves for Windows

Extract the ZIP and open Waves.exe on Windows 10 (19041+) or 11 x64 with the Microsoft Edge WebView2 Runtime. The build is unsigned. Play a song in Spotify Desktop. Waves waits for one Spotify session with a title and timeline. No login to Waves, developer keys or game injection.

Drag the header or waiting screen. Open the gear menu and select Quit Waves, or press Alt+F4 when focused. The waiting screen has its own Quit Waves button. The player is borderless and always on top. Shortcuts are global. Waves reports conflicts instead of overriding other apps.

| Hold Ctrl+Alt and press | Action |
| --- | --- |
| W | Toggle click-through. Unlock before dragging or closing. |
| H | Hide and unload the player, or restore it |
| Space | Play or pause |
| Left / Right | Previous / next |
| Down / Up | Seek back / forward ten seconds |

Use the slider for absolute seek. Spotify can reject controls. This build does not implement queue browsing, library changes, shuffle, repeat, volume, lyrics, DJ or Discord.

## Memory

The renderer holds the current cover. Waves accepts up to 2 MiB of PNG/JPEG data per cover, skips unchanged covers and retries missing art after 15 seconds. Pausing keeps the card visible and suppresses identical ticks. Manual hide releases the renderer and stops periodic media reads. Media shortcuts still work. After a connected session disappears for ten seconds the renderer unloads if the restore shortcut is available. Waves checks every three seconds for a new track and restores the card unless manually hidden.
