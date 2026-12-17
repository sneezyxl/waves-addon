# Waves

A floating Spotify player for Windows. Keep your music in reach while you work, play or browse. Waves uses Spotify Desktop for audio and stays above your other windows.

## [Download Waves for Windows x64](https://github.com/sneezyxl/waves-addon/releases/download/v0.1.0-alpha.1/Waves-Windows-x64.zip)

[Preview release and checksum](https://github.com/sneezyxl/waves-addon/releases/tag/v0.1.0-alpha.1) · [All releases](https://github.com/sneezyxl/waves-addon/releases)

1. Extract the ZIP and open **Waves.exe**. No installer, terminal or GitHub account required.
2. Play a song in Spotify Desktop. Waves connects to one Spotify session with a usable timeline.
3. Drag the header to move Waves. Use the gear to change appearance or quit.

This unsigned preview supports Windows 10 (build 19041+) and Windows 11 with the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows may display a publisher warning.

## What you can do

- **Listen** — play, pause, skip or seek. Shuffle and repeat are available when Spotify exposes them to Windows. The speaker controls Spotify's Windows mixer session on the default audio output.
- **Follow synced lyrics** — open the microphone and choose **Load synced lyrics**. While the panel is open, Waves sends track details to LRCLIB. Some songs have no timed lyrics. No audio is recorded.
- **Search and save** — use the plus button to open Spotify for search, browsing, Liked Songs or playlists. Complete account changes in Spotify.
- **Change the look** — choose an album palette, tint the background with Adaptive art or adjust Glass density and opacity. Waves does not capture your screen.

| Shortcut | Action |
| --- | --- |
| Ctrl + Alt + W | Toggle click-through. Unlock to move or close the player. |
| Ctrl + Alt + H | Hide or restore the player. Hiding frees the renderer. |
| Ctrl + Alt + Space | Play or pause |
| Ctrl + Alt + Left / Right | Previous or next track |
| Ctrl + Alt + Down / Up | Seek back or forward 10 seconds |

See the [player guide](core/rust/README.md) for limitations and memory behavior.

## Development

The [Rust backend](core/README.md) hosts the [player UI](ui/) in WebView2. Rebuild after changing embedded UI assets. From the repository root on Windows, run the backend and frontend checks with PowerShell 7 and Node.js.

```powershell
pwsh -File ./core/ci.ps1
node ./ui/test.cjs
```

Read the [ownership rules](AGENTS.md), [architecture](docs/ARCHITECTURE.md) and [JSON contract](docs/CONTRACT.md) before opening a pull request.
