# Waves backend

The Windows player is built in Rust. See [the player guide](rust/README.md) for shortcuts, setup and memory behavior. The backend owns SMTC, the native window, global shortcuts and the WebView2 host. Frontend assets are embedded from the sibling ui folder during compilation. The [IPC contract](../docs/CONTRACT.md) defines the JSON boundary.

## Development

Use Windows x64, PowerShell 7, stable Rust MSVC, Visual Studio C++ build tools, Windows SDK and the WebView2 Runtime. Run from core in a complete checkout.

```powershell
pwsh -File ./ci.ps1
cargo run --locked --manifest-path rust/Cargo.toml
cargo build --release --locked --manifest-path rust/Cargo.toml
```

CI tests Spotify selection, timeline bounds, command parsing and outgoing events against the shared contract. It launches the embedded player with synthetic data, checks the play button response and samples private committed memory for the process tree before, during and after renderer teardown. The smoke mode does not control Spotify or register shortcuts.

## Desktop checks

Verify Spotify starting late, browser playback alongside Spotify, rapid skips, pause, absolute and relative seek, restart, multiple launches, shortcut conflicts, drag and click-through over borderless WoW at 100%, 150% and 200% scaling. Identical metadata and duration can mask a new recording. Spotify may reject unavailable operations.
