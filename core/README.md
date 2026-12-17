# Waves backend · Windows probe

@sneezyxl owns the native host, SMTC, timing and transport. This first milestone runs independently of the browser preview. No Spotify credentials, Discord, WoW or audio capture are required.

## Build and test

Use Windows 10 build 19041 or newer, the .NET 10 SDK and PowerShell 7. Run from core/. The first build restores the Windows targeting references.

```powershell
pwsh -File ./ci.ps1
dotnet run -- --demo
dotnet run -- --overlay
```

CI checks the playback clock, command parser and emitted JSON against [the contract](../docs/CONTRACT.md) without a live player. Demo prints one synthetic track and tick, then exits. For console-only live mode run `dotnet run` without arguments.

## Live acceptance

1. Play a song in Spotify Desktop. Expect track_updated before timeline_tick in stdout. Diagnostics go to stderr. The optional top-right strip should stay click-through without taking focus. Ctrl+Alt+W toggles its visibility. Type quit in the console or use Ctrl+C to exit.
2. Start a browser video. The target must remain Spotify. Paste one line at a time into the console to test actual playback commands. Use a song longer than 30 seconds for the seek.

```jsonl
{"type":"player_toggle_play","payload":{}}
{"type":"player_seek","payload":{"positionMs":30000}}
{"type":"player_next","payload":{}}
{"type":"player_prev","payload":{}}
```

3. Close Spotify while the browser plays. The strip should hide and commands should do nothing. Reopen Spotify and play a track. Expect a fresh ID.
4. Verify focus and click-through over borderless WoW at 100%, 150% and 200% scaling. Record observations before accepting window compatibility.

## Limits

The probe samples SMTC once a second and after commands. It requires one recognized Spotify session with a title and positive duration. An unchanged timestamp advances locally while playing. Identical consecutive title, artist and album values cannot yet distinguish separate recordings. Artwork is null. The contract has no disconnect message, so the probe hides the strip and stops ticks. Stdin and stdout are local test transports. The WebView bridge, artwork, lyrics, interactive window mode, audio ducking and DJ remain future work. No UI files are modified.
