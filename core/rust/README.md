# Waves for Windows

Extract the ZIP and open Waves.exe on Windows 10 (19041+) or 11 x64 with the Microsoft Edge WebView2 Runtime. The build is unsigned. Play a song in Spotify Desktop. Waves waits for one Spotify session with a title and timeline. No Waves account, GitHub account or developer keys are needed.

Drag the header or waiting screen. Open the gear menu and select Quit Waves, or press Alt+F4 when focused. The waiting screen has its own Quit Waves button. The player is borderless and always on top. Shortcuts are global. Waves reports conflicts instead of overriding other apps.

In the wide banner, click the speaker to open volume below the controls. Double-click the cover to switch between the banner and full controls. Triple-click it for an artwork-only tile. Double-click the tile to restore full controls at the previous width. You can still drag the cover to move Waves.

| Hold Ctrl+Alt and press | Action |
| --- | --- |
| W | Toggle click-through. Unlock before dragging or closing. |
| H | Hide and unload the player, or restore it |
| Space | Play or pause |
| Left / Right | Previous / next |
| Down / Up | Seek back / forward ten seconds |

## Using the overlay

- Drag the progress bar to seek. Shuffle and repeat light up when Spotify reports support through Windows media controls. A dimmed button means the session did not expose that operation.
- The speaker opens a slider that moves Spotify Desktop's own volume, so changes show up in Spotify and Waves alike.
- The microphone opens lyrics. When Spotify Desktop is open and not minimized, Waves shows Spotify's own lyrics in the Waves lyrics design. It opens Spotify's lyrics page once (Spotify takes focus for a split second, then Waves hands it back) and follows the line Spotify highlights. Spotify stays in charge: closing lyrics in Spotify closes them in Waves, and Waves never reopens them on its own. Spotify shares no timings, so the highlight follows Spotify's a fraction of a second behind, and lines from before Waves joined a song are estimated. When Spotify is closed, minimized or has no lyrics, choose **Load synced lyrics** to send the title, artist, album and duration to LRCLIB over HTTPS instead. The microphone never records sound.
- The plus button searches inside the Spotify Desktop app you are signed in to, without a separate login. Pick a result to play it, or use Open, Liked Songs and Playlists to continue in Spotify. Finish saves, playlist edits and browsing there.
- In the gear menu, choose Glass and adjust density and opacity. Adaptive art tints the background from the current album cover. Appearance depends on desktop composition. Waves never captures your screen.

The preview does not include an AI DJ or Discord integration.

## Memory

The renderer holds the current cover. Waves accepts up to 2 MiB of PNG/JPEG data per cover, skips unchanged covers and retries missing art after 15 seconds. Pausing keeps the card visible and suppresses identical ticks. Manual hide releases the renderer and stops periodic media reads. Media shortcuts still work. After a connected session disappears for ten seconds the renderer unloads if the restore shortcut is available. Waves checks every three seconds for a new track and restores the card unless manually hidden.

## Adaptive window

Waves fits the Windows work area of the monitor it is on, at that monitor's own scaling, and keeps its preferred size for when a bigger screen has room. This also holds while it glides to an app's spot on another monitor or is dragged onto a smaller one. Docked edges stay fixed when a panel expands. Floating, Waves keeps its distance from the nearest screen edges, so lyrics open toward the open side of the screen and closing them puts it back exactly where it was. Docking and panel resizing use soft springs that settle gently, and a quick flick toward a corner or edge docks there. Reduced motion (Windows animations off, or Smooth transitions unchecked) turns all of it off.

Volume, search and appearance temporarily borrow space from lyrics. Done or Escape returns from appearance to the previous panel. Closing the microphone explicitly keeps lyrics off. Restoring an open pane never grants permission to contact LRCLIB.

After 10 seconds with no pointer over Waves, no keyboard focus and no open panel or lyrics, Waves shrinks into its docked corner or edge as the artwork with a thin progress line. Resting the pointer on it, pressing a key or a new song brings the controls back. The banner never goes idle. On the artwork tile (triple-click the artwork), hold for a moment and swipe up to play or pause, right to skip or left to go back; scroll for volume. With click-through on, the tile still answers when the pointer is on it. After 12 seconds paused, the unattended player dims to 68% of its normal opacity. Hover, keyboard focus, playback or opening a panel brings it back. Reduced motion disables dimming. Trusted app spots remember panel height as well as position, width and lyric visibility. Track changes during a move do not teach a new position. Waves trusts a spot for an app after about an album (12 songs) there; songs skipped in under 30 seconds don't count, a small nudge keeps the count, and moving it elsewhere and back picks up where it left off.
