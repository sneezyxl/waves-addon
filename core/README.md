# Waves backend

The Windows player is built in Rust. See [the player guide](rust/README.md) for shortcuts, setup and memory behavior. The backend owns SMTC, the native window, global shortcuts and the WebView2 host. Frontend assets are embedded from the sibling ui folder during compilation. The [IPC contract](../docs/CONTRACT.md) defines the JSON boundary. For a map of how every part of core fits together, with links to each file, read [How core works](ARCHITECTURE.md).

## Development

Use Windows x64, PowerShell 7, stable Rust MSVC, Visual Studio C++ build tools, Windows SDK and the WebView2 Runtime. Run from core in a complete checkout.

```powershell
pwsh -File ./ci.ps1
cargo run --locked --manifest-path rust/Cargo.toml
cargo build --release --locked --manifest-path rust/Cargo.toml
```

CI tests Spotify selection, timeline bounds, command parsing and outgoing events against the shared contract. It drives playback, lyrics, volume, account handoffs and theme panels with synthetic data at normal and simulated 125% scaling. The Windows smoke test records private committed memory for Waves and its WebView2 descendants over four hide/restore cycles. The smoke mode does not control Spotify or register shortcuts.

## Desktop checks

Verify Spotify starting late, browser playback alongside Spotify, rapid skips, pause, absolute and relative seek, restart, multiple launches, shortcut conflicts, drag and click-through over borderless desktop applications at 100%, 150% and 200% scaling. Identical metadata and duration can mask a new recording. Spotify may reject unavailable operations.

## Check memory during playback

Open Task Manager with Ctrl+Shift+Esc. In Processes expand Waves to see its WebView2 children. In Details, right-click a column header and enable Commit size and Handles. Compare the same visible and hidden states after warm-up. Cycle Ctrl+Alt+H, change tracks and reopen lyrics. Watch for a sustained rise in the hidden baseline after waiting for renderer shutdown. A one-time increase or the system-wide WebView2 total cannot diagnose a leak.

## Performance checks

The core CI log reports synthetic timings under `WAVES PERF`. For optimized local measurements run `cargo test --release --locked --manifest-path rust/Cargo.toml -- --show-output --test-threads=1` from core. Compare the same build profile on the same machine. The lyric test times Rust highlight updates on 256 lines. The playlist test measures decoding a near-limit cached song and checks the 128-song, 8 MiB encoded payload budget across 512 insertions. No cache survives exit. Timings exclude Spotify reads, network and rendering. Treat them as trends because shared runner load varies.

During the Windows smoke test, hidden2 is the warmed baseline. CI flags a metric if both samples exceed baseline by more than 4 MiB of host private memory, 16 MiB across the process tree, or 32 host handles. These are initial regression thresholds. A short smoke test can miss slow leaks, so repeat the playback checks above for longer sessions.

## Check lyric status

With Waves visible and lyrics open, press **Ctrl+Alt+F9**. The existing notification shows the latest Spotify state and, when used, the LRCLIB result and worker time in milliseconds. The shortcut makes no requests. Reports stay in memory and contain no song names, lyrics or URLs.

- **Spotify no timing** means the page had lines but no usable highlight after the grace period. A stationary highlight is valid.
- **LRCLIB off** means lookups have not been enabled. **Exact match**, **search match** and **cache hit** identify the successful source.
- **Recording mismatch** means search returned candidates but none passed the recording checks. **Plain lyrics only** means text was found without usable sync. **No lyrics found** describes this lookup only.
- **Connection failed**, **rate limited**, **HTTP** and **response limit reached** indicate request problems. **Invalid response or timing** indicates unreadable data.

The shortcut is global while Waves runs. If Windows reports a shortcut conflict, the other controls still work.

## Waves Dev for Windows

For Jose and Augie: every successful main build also lands on the public
[Waves Dev prerelease](https://github.com/sneezyxl/waves-addon/releases/tag/dev).
Download **Waves-Dev.exe** from there once and open it. Nothing else to install,
no PowerShell, GitHub CLI or sign-in.

After that, Waves checks that page at launch and every three hours. When a newer
main build is out, it downloads it next to Waves-Dev.exe, checks its SHA-256 against
the build's `build.json`, and shows **Update ready · abc1234** with **Restart** and
**Later**. Nothing changes until you pick Restart. Restart starts the new build and
closes this one only once the new player is up. If it doesn't start within 45 seconds,
the old file goes back, Waves reopens and that build is skipped until a newer one.
Playback is never touched, and window size, dock and app spots carry over as on any
reopen.

Settings shows the build you're on, **Get new builds automatically**, **Check now**
and **Go back a build**, which needs a second press within 4 seconds, then restarts on
the previous build and skips the one you left until a newer one is out. Updates are on by default only for a file named `Waves-Dev*.exe`. The
numbered public releases stay off unless you turn the switch on. Local builds never
update. Files next to the player: `Waves-Dev.update.exe` (downloaded, waiting) and
`Waves-Dev.previous.exe` (one build back). Choices live in `%APPDATA%\Waves\update.json`.

This trusts GitHub and this repository's main workflow. It is a developer channel
for unsigned code, not a public auto-updater.
