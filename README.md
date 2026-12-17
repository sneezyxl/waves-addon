# Waves

Control Spotify Desktop while playing World of Warcraft in borderless windowed mode. Waves is a floating Windows player with album art, playback controls, a seek bar and appearance settings. Spotify handles the audio. Waves uses Windows media controls and needs no separate Spotify login or developer key.

## Try the Windows preview

[Download the tested Windows x64 ZIP](https://github.com/sneezyxl/waves-addon/actions/runs/50031481402/artifacts/17105545776) · [Build details](https://github.com/sneezyxl/waves-addon/actions/runs/50031481402)

This unsigned preview requires Windows 10 build 19041 or later, or Windows 11, with the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Sign in to GitHub to download the build. Actions downloads expire after 30 days. For newer builds, open a successful [Waves Windows run on main](https://github.com/sneezyxl/waves-addon/actions/workflows/windows.yml?query=branch%3Amain) and select **Waves-Rust-Windows-x64** under **Artifacts**.

1. Extract the ZIP and open **Waves.exe**. No installer or PowerShell commands are required.
2. Play a song in Spotify Desktop. Waves connects when it finds one Spotify session with a usable timeline.
3. Drag the song header to reposition the player. Open the gear to change appearance or quit Waves.

| Shortcut | Action |
| --- | --- |
| Ctrl + Alt + W | Toggle click-through. Unlock to move or close the player. |
| Ctrl + Alt + H | Hide or restore the player. Hiding frees the renderer. |
| Ctrl + Alt + Space | Play or pause |
| Ctrl + Alt + Left / Right | Previous or next track |
| Ctrl + Alt + Down / Up | Seek back or forward 10 seconds |

Spotify may disable individual controls. Synced lyrics, DJ commentary and Discord integration are outside this preview.

## Development

The [Rust backend](core/README.md) hosts the [player UI](ui/) in WebView2. Rebuild after changing embedded UI assets. From the repository root on Windows, run the backend and frontend checks with PowerShell 7 and Node.js.

```powershell
pwsh -File ./core/ci.ps1
node ./ui/test.cjs
```

Read the [ownership rules](AGENTS.md), [architecture](docs/ARCHITECTURE.md) and [JSON contract](docs/CONTRACT.md) before opening a pull request.
