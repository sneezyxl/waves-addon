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

## Offline Genius fragment experiment

Run `cargo run --locked --manifest-path rust/Cargo.toml --example fragment_audit -- reference.json annotations.json` from core. Supply additional file pairs to compare more recordings. The example reads local files, emits one JSON report per pair to stdout and never calls a service or runs in Waves. Use authorized inputs, keep them outside the repository and supply all pages of referents for one recording together.

The reference accepts `{"lines":[{"text":"Open the gate","startMs":1200}]}` or a numeric `start` in seconds. Annotations accept `{"response":{"referents":[{"id":1,"fragment":"Open"},{"id":2,"fragment":"the gate"}]}}` or a top-level `referents` array. Matching ignores case, punctuation and line breaks. Line numbers count nonempty tokenized lines. The tool rejects mixed song IDs when provided. Verify the recording yourself when identifiers are absent.

A line counts toward `covered` only when every word position belongs to at least one uniquely placed fragment. `joined` counts covered lines requiring multiple fragments. `optimistic` also credits every possible repeat location, which can overstate coverage. `absentWords` counts reference word positions whose normalized word never appears in any fragment, even outside a matching span. `backwards` counts reversals in unique placement order. `matchedLines` uses only reference timestamps, never estimated times. This measures agreement with an existing text and cannot establish accuracy or reconstruct missing words independently.

### Initial comparison

An independent JavaScript pass over the [46 paired annotation and alignment files](https://github.com/ThisTemba/hamilton-motifs/tree/6a98bd3a6288beef2f1f115002efd4e81d2e6d95/data) found 1,715 of 3,436 lines fully covered, including 74 requiring multiple fragments. Crediting every possible repeat raised coverage to 2,315 lines. No track reached complete coverage. On 44 tracks at least one reference word never appeared in the fragments. The reference and fragments share a Genius text source. The alignment times are external estimates. This single cast recording tests placement, not catalog coverage, live API behavior or rights to redistribute lyrics. No third-party lyrics or credentials are bundled.
