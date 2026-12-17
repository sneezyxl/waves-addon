# WoW Spotify Overlay — Master Architecture & Collaboration Spec

## 1. Project Goal
Build a lightweight, native-feeling, anti-cheat-safe desktop overlay for World of Warcraft (Borderless Windowed mode) featuring:
- Zero-auth Spotify track detection & playback controls
- Smooth 60fps synced lyrics
- Optional AI DJ voice commentary with per-process audio ducking
- Fast, instant-on setup (no Spotify Developer App, no OAuth flow, no rate limits)

## 2. Why Not a Pure WoW Addon / Spotify Web API?
- WoW's Lua environment is sandboxed (no real-time network, OS, or external app access).
- Spotify Web API requires developer dashboard registration, OAuth setup, and user allowlists—causing long setup friction.
- **Solution:** Tether a borderless transparent desktop overlay directly to Windows' native `GlobalSystemMediaTransportControlsSessionManager` (SMTC) API.

## 3. Core Architecture
- **Playback & Metadata (`Windows.Media.Control` / SMTC):** Local, zero-latency track metadata, album art stream, timeline position (interpolated with a local high-res timer between OS ticks), and transport controls (`TryTogglePlayPauseAsync`, `TryChangePlaybackPositionAsync`, next/prev).
- **Synced Lyrics Engine (`LRCLIB`):** Keyless REST queries to `lrclib.net/api/get` using SMTC title, artist, album, and duration. Parse `.lrc` timestamps and sync against interpolated SMTC timeline.
- **AI DJ & Audio Ducking (Phase 3):** Trigger LLM + TTS commentary on track changes or global hotkey. Use Windows Core Audio (`IAudioSessionManager2`) to duck **only** Spotify's process volume while speaking, then restore smoothly.
- **Anti-Cheat Safe Windowing:** Borderless topmost transparent window using Win32 flags (`WS_EX_TRANSPARENT`, `WS_EX_LAYERED`, `WS_EX_NOACTIVATE`) toggled via global hotkey/modifier key. Zero DirectX/Vulkan DLL injection.

## 4. Technology choices
- **Core Backend (`core/`):** Rust (`windows-rs`, Tao and Wry)
- **Overlay UI (`ui/`):** HTML, CSS and JavaScript embedded in WebView2
- **Planned lyrics source:** LRCLIB REST API (free, no key required)
- **Planned audio ducking:** Windows Core Audio (WASAPI / `IAudioSessionManager2`)

## 5. Ownership & Zero-Overlap Collaboration Model
- **`core/` — Backend Owner:** You (SMTC listener, LRCLIB client, WASAPI ducking, Win32 click-through windowing, IPC host)
- **`ui/` — Frontend Owner:** Friend (Transparent mini-player, synced lyrics view, settings, AI DJ visual indicator)
- **`docs/CONTRACT.md` — Shared Source of Truth:** Locked JSON IPC schema. Neither AI may edit this without a PR approved by both humans.
- **`AGENTS.md` — Shared AI Guardrails:** Enforces directory boundaries, build checks, and mock-first parallel work.
- **`.github/CODEOWNERS`:** Enforces PR review when touching the other owner's directory.

## 6. Phased Roadmap
- **Phase 1 (MVP — Instant-On Mini-Player):**
  - `core/`: SMTC listener + album art + timeline interpolation + transport controls + click-through topmost window + global toggle hotkey.
  - `ui/`: Frameless transparent mini-player, album art, progress bar, controls, opacity & position persistence.
- **Phase 2 (Synced Lyrics):**
  - `core/`: `lrclib.net/api/get` client, local cache, `.lrc` parser.
  - `ui/`: Smooth-scrolling synced lyric display with fallback for tracks without synced lyrics.
- **Phase 3 (AI DJ & Audio Ducking):**
  - `core/`: `IAudioSessionManager2` Spotify-only volume ducking + LLM/TTS commentary trigger.
  - `ui/`: Subtle speaking indicator/waveform + mute/skip commentary button.
- **Phase 4 (Polish & Optional Hybrid Controls):**
  - Auto-hide/fade when idle or when WoW isn't focused.
  - Optional Spicetify WebSocket/pipe hook or media-key fallback for queue/playlist browsing.

## 7. GitHub Workflow
- Protect `main`: PRs required, no direct pushes.
- Branch naming: `core/<feature>` and `ui/<feature>` (e.g., `core/smtc-listener`, `ui/mini-player-shell`).
- Sync daily by rebasing/merging `main` into feature branches.
