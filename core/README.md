# Waves for Windows

## First launch

On Windows 10 (build 19041+) or 11 x64, extract the entire Waves Windows ZIP and open **Waves.exe**. No SDK, terminal, Spotify developer account or Discord connection is needed. The build is unsigned. The player uses the Microsoft Edge WebView2 Runtime and offers a Microsoft download link if it is missing.

1. Start Waves and Spotify Desktop in either order. Play a song with a timeline. Waves connects automatically and waits if Spotify closes. A second launch leaves the existing window running.
2. Drag the artwork, song title or waiting screen to position the player. Use play/pause, previous, next and the seek bar. Spotify may reject unavailable commands.
3. Press **Ctrl+Alt+W** to toggle click-through. Unlock before moving or closing. If another application owns the shortcut, Waves stays interactive. Hover over the player and click × in the top-right corner, or use Alt+F4 when focused.

Only the local player is embedded. Library, categories, shuffle, repeat, volume and lyrics stay in the frontend preview until supported. The host samples SMTC once per second and after commands. It ignores other players, ambiguous sessions and unavailable timelines. Artwork uses bounded JPEG or PNG data with fallback colors. There is no in-game injection.

## Development

Use PowerShell 7, .NET 10 SDK, the WebView2 Runtime and a complete checkout containing the sibling ui/ and docs/ folders. Run from core/.

```powershell
pwsh -File ./ci.ps1
dotnet run
dotnet publish Waves.Core.csproj -c Release -r win-x64 --self-contained true -p:Portable=true -o ./bin/portable
```

CI compares JSON to [the contract](../docs/CONTRACT.md), checks the playback clock, command parser and artwork, then launches a synthetic WebView2 session. The smoke test exercises the real player bridge and reconnect path without commanding Spotify. The host embeds the existing UI assets at build time. Rebuild after frontend changes.

Diagnostic arguments for dotnet run are `-- --demo` for synthetic JSON, `-- --console` for live JSON lines on stdin/stdout and `-- --overlay` for the original diagnostic strip. Type quit to end either live diagnostic. For example, paste this line into console mode to control playback.

```json
{"type":"player_toggle_play","payload":{}}
```

## Interactive acceptance

Test Spotify closed at launch, a late start, a concurrent browser video, rapid skips, pause and seek, a second Waves launch, Spotify restart and a conflicting hotkey. Check focus and click-through over borderless WoW at 100%, 150% and 200% scaling. The test runner cannot establish those live behaviors. Identical title, artist and album values can still mask consecutive identical recordings.
